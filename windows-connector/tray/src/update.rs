//! GitHub Release로 트레이 앱 업데이트 / Tray app updates from GitHub Releases.
//!
//! 최신 릴리스의 `toss-connector-x64.msi`를 받아 같은 릴리스의 `.sha256`과 맞을 때만
//! msiexec로 설치하고, 설치가 끝나면 앱을 다시 켠다.
//! Downloads `toss-connector-x64.msi`, installs it via msiexec only when it matches the release's
//! `.sha256`, then relaunches the app.
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const REPO: &str = "lscya84/tossfront-desktop";
pub const ASSET: &str = "toss-connector-x64.msi";
const MAX_MSI: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    msi_url: String,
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
    url: String,
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> { v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    parse(latest) > parse(current)
}

fn get(url: &str, accept: &str) -> Result<ureq::Response> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(300)).build();
    match agent.get(url).set("User-Agent", "toss-connector").set("Accept", accept).set("X-GitHub-Api-Version", "2022-11-28").call() {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(code, _)) => bail!("GitHub 응답 {code} / GitHub returned {code}"),
        Err(e) => Err(anyhow!(e)),
    }
}

/// 새 버전이 있으면 Some / Some when newer than this build.
pub fn check() -> Result<Option<Release>> {
    let rel: ApiRelease = get(&format!("https://api.github.com/repos/{REPO}/releases/latest"), "application/vnd.github+json")?.into_json()?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    let version = rel.tag_name.trim_start_matches('v').to_string();
    if !is_newer(&version, toss_agent::VERSION) {
        return Ok(None);
    }
    let find = |n: &str| rel.assets.iter().find(|a| a.name == n).map(|a| a.url.clone());
    let msi_url = find(ASSET).ok_or_else(|| anyhow!("릴리스에 {ASSET} 없음 / asset missing"))?;
    let sha_url = find(&format!("{ASSET}.sha256")).ok_or_else(|| anyhow!("체크섬 없음 / checksum missing"))?;
    Ok(Some(Release { version, msi_url, sha_url }))
}

/// 받아서 확인한 MSI 경로 / Path of the downloaded, verified MSI.
pub fn download(rel: &Release) -> Result<PathBuf> {
    let mut sha_text = String::new();
    get(&rel.sha_url, "application/octet-stream")?.into_reader().take(4096).read_to_string(&mut sha_text)?;
    let want = sha_text.split_whitespace().next().unwrap_or_default().to_lowercase();
    if want.len() != 64 {
        bail!("체크섬 형식 오류 / bad checksum file");
    }
    let mut bytes = Vec::new();
    get(&rel.msi_url, "application/octet-stream")?.into_reader().take(MAX_MSI + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MSI {
        bail!("파일이 너무 큼 / file too large");
    }
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        bail!("체크섬 불일치 / checksum mismatch");
    }
    let path = std::env::temp_dir().join(format!("toss-connector-{}.msi", rel.version));
    std::fs::write(&path, &bytes)?;
    Ok(path)
}

/// 설치 창(진행 막대만)을 띄우고, 끝나면 앱을 다시 켠다. 호출한 쪽은 바로 종료해야 한다.
/// Runs msiexec with a progress bar only, then relaunches the app. The caller must exit right after.
#[cfg(windows)]
pub fn launch_installer(msi: &std::path::Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe()?;
    let script = format!("msiexec /i \"{}\" /passive /norestart && start \"\" \"{}\"", msi.display(), exe.display());
    std::process::Command::new("cmd").raw_arg("/C").raw_arg(format!("\"{script}\"")).creation_flags(CREATE_NO_WINDOW).spawn()?;
    Ok(())
}

#[cfg(not(windows))]
pub fn launch_installer(_msi: &std::path::Path) -> Result<()> {
    bail!("Windows 전용 / Windows only")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
    }
}
