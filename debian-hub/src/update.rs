//! GitHub Release로 수신기 스스로 업데이트 / Self-update from GitHub Releases.
//!
//! - 최신 릴리스 태그(vX.Y.Z)가 지금 버전보다 높으면 `tossfront-hub-<arch>` 파일을 받는다.
//! - 같은 릴리스의 `.sha256`과 비교해 맞을 때만 현재 실행 파일을 원자적으로 교체한다.
//! - 비공개 저장소면 `~/.config/tossfront-hub/github-token`(읽기 전용 토큰, 권한 0600)을 쓴다.
//!
//! - Downloads `tossfront-hub-<arch>` when the latest release tag is newer than this build.
//! - Replaces the running binary atomically only when it matches the release's `.sha256`.
//! - Private repos use a read-only token from `~/.config/tossfront-hub/github-token`.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_BINARY: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    binary_url: String,
    sha_url: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    /// API 주소: 비공개 저장소에서도 토큰으로 받을 수 있다 / API URL, works for private repos with a token.
    url: String,
}

pub fn asset_name() -> String {
    format!("tossfront-hub-{}", std::env::consts::ARCH)
}

/// "1.2.3" > "1.2.0" / numeric semver compare
pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    parse(latest) > parse(current)
}

fn token(config_dir: &Path) -> Option<String> {
    std::env::var("TOSSFRONT_HUB_GITHUB_TOKEN")
        .ok()
        .or_else(|| std::fs::read_to_string(config_dir.join("github-token")).ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(120)).build()
}

fn get(url: &str, accept: &str, token: Option<&str>) -> Result<ureq::Response> {
    let mut req = agent().get(url).set("User-Agent", "tossfront-hub").set("Accept", accept).set("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        req = req.set("Authorization", &format!("Bearer {t}"));
    }
    match req.call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(404, _)) => bail!("릴리스를 찾지 못함(비공개 저장소면 토큰 필요) / release not found (private repo needs a token)"),
        Err(ureq::Error::Status(code, _)) => bail!("GitHub 응답 {code} / GitHub returned {code}"),
        Err(e) => Err(anyhow!(e)),
    }
}

/// 새 버전이 있으면 Some / Some when a newer release exists.
pub fn check(repo: &str, config_dir: &Path) -> Result<Option<Release>> {
    let tok = token(config_dir);
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let rel: ApiRelease = get(&url, "application/vnd.github+json", tok.as_deref())?.into_json()?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    let version = rel.tag_name.trim_start_matches('v').to_string();
    if !is_newer(&version, CURRENT) || std::fs::read_to_string(config_dir.join("update.failed")).ok().as_deref() == Some(&version) {
        return Ok(None);
    }
    let name = asset_name();
    let find = |n: &str| rel.assets.iter().find(|a| a.name == n).map(|a| a.url.clone());
    let binary_url = find(&name).ok_or_else(|| anyhow!("릴리스에 {name} 없음 / asset missing"))?;
    let sha_url = find(&format!("{name}.sha256")).ok_or_else(|| anyhow!("릴리스에 {name}.sha256 없음 / checksum missing"))?;
    Ok(Some(Release { version, binary_url, sha_url }))
}

/// 받아서 검증한 뒤 현재 실행 파일을 바꾼다. 바꾼 경로를 돌려준다.
/// Download, verify and swap the running binary. Returns the replaced path.
pub fn install(rel: &Release, config_dir: &Path) -> Result<PathBuf> {
    let tok = token(config_dir);
    let mut sha_text = String::new();
    get(&rel.sha_url, "application/octet-stream", tok.as_deref())?.into_reader().take(4096).read_to_string(&mut sha_text)?;
    let want = sha_text.split_whitespace().next().unwrap_or_default().to_lowercase();
    if want.len() != 64 {
        bail!("체크섬 형식 오류 / bad checksum file");
    }

    let mut bytes = Vec::new();
    get(&rel.binary_url, "application/octet-stream", tok.as_deref())?.into_reader().take(MAX_BINARY + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BINARY {
        bail!("파일이 너무 큼 / binary too large");
    }
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        bail!("체크섬 불일치 / checksum mismatch");
    }

    let exe = std::env::current_exe().context("실행 파일 위치 / current exe")?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let tmp = exe.with_extension("new");
    {
        use std::io::Write;
        #[cfg(unix)]
        use std::os::unix::fs::OpenOptionsExt;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        opts.mode(0o755);
        let mut f = opts.open(&tmp).with_context(|| format!("{} 쓰기 실패 / cannot write", tmp.display()))?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    let supervised = std::env::var_os("TOSSFRONT_DESKTOP_SUPERVISOR").is_some();
    if supervised {
        backup(&exe, config_dir, &rel.version)?;
    }
    if let Err(error) = std::fs::rename(&tmp, &exe) {
        if supervised {
            let _ = std::fs::remove_file(config_dir.join("update.pending"));
        }
        return Err(error).with_context(|| format!("{} 교체 실패 / cannot replace", exe.display()));
    }
    Ok(exe)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("no parent directory")?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

#[cfg(unix)]
fn backup(exe: &Path, dir: &Path, version: &str) -> Result<()> {
    let prior = exe.with_extension("prev");
    let staging = exe.with_extension("prev.new");
    std::fs::copy(exe, &staging)?;
    std::fs::rename(staging, prior)?;
    let layout = dir.join("deck/layout.json");
    if layout.exists() {
        atomic_write(&layout.with_extension(format!("json.{CURRENT}")), &std::fs::read(&layout)?)?;
    }
    atomic_write(&dir.join("update.previous"), CURRENT.as_bytes())?;
    atomic_write(&dir.join("update.pending"), version.as_bytes())?;
    Ok(())
}

#[cfg(not(unix))]
fn backup(_: &Path, _: &Path, _: &str) -> Result<()> {
    bail!("receiver rollback requires Unix")
}

#[cfg(unix)]
pub fn rollback(dir: &Path, exe: &Path) -> Result<()> {
    let previous = std::fs::read_to_string(dir.join("update.previous"))?;
    if previous.is_empty() || !previous.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        bail!("invalid previous version");
    }
    let root = dirs::home_dir().context("missing home")?.join(".local/share/tossfront-hub/ui");
    if !root.join(&previous).join("Main.qml").is_file() || !root.join(&previous).join("hub_ui.py").is_file() {
        bail!("previous screen files are missing");
    }
    let layout = dir.join("deck/layout.json");
    let snapshot = layout.with_extension(format!("json.{previous}"));
    let staging = tempfile::tempdir_in(&root)?;
    std::os::unix::fs::symlink(&previous, staging.path().join("current"))?;
    let binary = exe.with_extension("restore");
    std::fs::copy(exe.with_extension("prev"), &binary)?;
    if let Ok(failed) = std::fs::read_to_string(dir.join("update.pending")) {
        atomic_write(&dir.join("update.failed"), failed.as_bytes())?;
    }
    if snapshot.exists() {
        atomic_write(&layout, &std::fs::read(snapshot)?)?;
    }
    std::fs::rename(staging.path().join("current"), root.join("current"))?;
    std::fs::rename(binary, exe)?;
    if dir.join("update.pending").exists() {
        std::fs::remove_file(dir.join("update.pending"))?;
    }
    Ok(())
}

pub fn status(dir: &Path) -> toss_proto::deck::HubReply {
    let ready = std::fs::read_to_string(dir.join("update.ready")).ok().as_deref() == Some(CURRENT);
    let failed_version = std::fs::read_to_string(dir.join("update.failed")).ok();
    toss_proto::deck::HubReply::UpdateStatus { version: CURRENT.into(), ready, failed_version }
}

/// 같은 인자로 새 실행 파일을 다시 실행(유닉스: 현재 프로세스를 대체)
/// Re-exec the new binary with the same arguments (Unix: replaces this process).
pub fn restart(exe: &Path) -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(exe).args(&args).exec();
        Err(anyhow!("재시작 실패 / re-exec failed: {err}"))
    }
    #[cfg(not(unix))]
    {
        std::process::Command::new(exe).args(&args).spawn()?;
        std::process::exit(0)
    }
}

/// 비동기로 확인 / Async check against the hub's configured repo.
pub async fn check_hub(hub: &crate::Hub) -> Result<Option<Release>> {
    let repo = hub.config().update_repo.clone();
    let dir = hub.config_dir().to_path_buf();
    tokio::task::spawn_blocking(move || check(&repo, &dir)).await?
}

/// 새 버전이 있으면 설치하고 같은 프로세스 자리에서 다시 시작. 이미 최신이면 Ok(false).
/// Install the newer release and re-exec in place; Ok(false) when already current.
pub async fn apply_hub(hub: &crate::Hub) -> Result<bool> {
    apply_expected(hub, None).await
}

pub async fn apply_expected(hub: &crate::Hub, expected: Option<&str>) -> Result<bool> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = LOCK.try_lock().context("update already running")?;
    if hub.config_dir().join("update.pending").exists() {
        bail!("update awaiting screen verification");
    }

    if expected.is_some() && std::env::var_os("TOSSFRONT_DESKTOP_SUPERVISOR").is_none() {
        bail!("2호기 화면 감독 프로세스가 없습니다");
    }
    if expected == Some(CURRENT) {
        return Ok(false);
    }
    let Some(rel) = check_hub(hub).await? else {
        if expected.is_some() {
            bail!("요청한 수신기 릴리스가 없습니다");
        }
        return Ok(false);
    };
    if expected.is_some_and(|version| rel.version != version) {
        bail!("커넥터와 수신기의 업데이트 버전이 다릅니다");
    }
    hub.announce_update(&rel.version);
    hub.emit(crate::Event::Updating { version: rel.version.clone() });
    let dir = hub.config_dir().to_path_buf();
    let r2 = rel.clone();
    let exe = tokio::task::spawn_blocking(move || install(&r2, &dir)).await??;
    tracing::info!("{} 설치 완료, 재시작 / installed, restarting", rel.version);
    tokio::time::sleep(Duration::from_millis(300)).await;
    if let Some(pid) = std::env::var_os("TOSSFRONT_DESKTOP_SUPERVISOR") {
        let pid: u32 = pid.to_str().context("invalid desktop supervisor PID")?.parse()?;
        if pid <= 1 || !std::process::Command::new("/bin/kill").args(["-HUP", &pid.to_string()]).status()?.success() {
            bail!("desktop group restart failed");
        }
    } else {
        restart(&exe)?;
    }
    Ok(true)
}

/// 실패는 덱 화면에 알린다 / Report failures to the deck.
pub async fn apply_and_report(hub: &crate::Hub) {
    let reason = match apply_hub(hub).await {
        Ok(true) => return,
        Ok(false) => "이미 최신 버전 / already up to date".to_string(),
        Err(e) => format!("{e:#}"),
    };
    hub.emit(crate::Event::UpdateFailed { reason });
}

/// 주기적 확인. auto_update면 바로 설치 / Periodic check; installs right away with auto_update.
pub async fn watch(hub: crate::Hub) {
    let hours = hub.config().update_check_hours;
    if hours == 0 {
        return;
    }
    tokio::time::sleep(Duration::from_secs(60)).await;
    loop {
        match check_hub(&hub).await {
            Ok(Some(rel)) => {
                hub.emit(crate::Event::UpdateAvailable { current: CURRENT.into(), latest: rel.version.clone() });
                if hub.config().auto_update && hub.connected().is_empty() {
                    apply_and_report(&hub).await;
                }
            }
            Ok(None) => {}
            Err(e) => tracing::info!("업데이트 확인 실패 / update check failed: {e:#}"),
        }
        tokio::time::sleep(Duration::from_secs(hours * 3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
