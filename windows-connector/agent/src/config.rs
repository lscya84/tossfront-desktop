//! 설정 파일과 경로 / Config file and paths.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// 파일 위치 / File locations.
#[derive(Debug, Clone)]
pub struct Paths {
    /// %APPDATA%\TossConnector
    pub config_dir: PathBuf,
    /// %LOCALAPPDATA%\TossConnector\logs
    pub log_dir: PathBuf,
}

impl Paths {
    /// TOSS_CONNECTOR_HOME 이 있으면 그 아래에 모두 둔다(테스트용)
    /// TOSS_CONNECTOR_HOME overrides everything (tests).
    pub fn default_for_user() -> Result<Self> {
        if let Some(home) = std::env::var_os("TOSS_CONNECTOR_HOME") {
            return Ok(Self::under(PathBuf::from(home)));
        }
        let cfg = dirs::config_dir().context("설정 폴더 없음 / no config dir")?;
        let local = dirs::data_local_dir().context("로컬 폴더 없음 / no local data dir")?;
        Ok(Self { config_dir: cfg.join("TossConnector"), log_dir: local.join("TossConnector").join("logs") })
    }

    pub fn under(root: PathBuf) -> Self {
        Self { log_dir: root.join("logs"), config_dir: root }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }
}

/// WoW client-relative origin (percent) and square side (source pixels).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MinimapCrop {
    pub x: f64,
    pub y: f64,
    pub size: usize,
}

impl MinimapCrop {
    pub fn valid(self) -> bool {
        (0.0..100.0).contains(&self.x) && (0.0..100.0).contains(&self.y) && (1..=320).contains(&self.size)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn bounds(self, w: usize, h: usize) -> Option<(usize, usize, usize)> {
        if !self.valid() || self.size > w.min(h) {
            return None;
        }
        let x = ((w as f64 * self.x / 100.0).round() as usize).min(w - self.size);
        let y = ((h as f64 * self.y / 100.0).round() as usize).min(h - self.size);
        Some((x, y, self.size))
    }
}

#[cfg(test)]
#[test]
fn minimap_crop_matches_wqhd_and_stays_inside_client() {
    let crop = MinimapCrop { x: 23.8, y: 77.6, size: 300 };
    assert_eq!(crop.bounds(2560, 1440), Some((609, 1117, 300)));
    assert_eq!(crop.bounds(1920, 1080), Some((457, 780, 300)));
    assert!(!MinimapCrop { x: f64::NAN, ..crop }.valid());
    assert!(!MinimapCrop { size: 321, ..crop }.valid());
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 토스프론트에 보일 이 PC 이름 / This PC's name as shown on the hub.
    pub device_name: String,
    pub hub: Option<HubEntry>,
    /// 지표 전송 주기 / Metric interval.
    pub metrics_ms: u64,
    /// 온도 갱신 주기 / Temperature refresh interval.
    pub temp_ms: u64,
    /// 토스프론트가 실행할 수 있는 프로그램 / Programs the hub may launch.
    pub commands: Vec<CommandEntry>,
    pub hotkeys: Vec<HotkeyEntry>,
    pub profile_programs: Vec<String>,
    pub wow_minimap: bool,
    pub minimap_fps: u8,
    pub minimap_crop: Option<MinimapCrop>,
    pub presentmon_path: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device_name: default_device_name(),
            hub: None,
            metrics_ms: 1000,
            temp_ms: 2000,
            commands: Vec::new(),
            hotkeys: Vec::new(),
            profile_programs: Vec::new(),
            wow_minimap: false,
            minimap_fps: 5,
            minimap_crop: None,
            presentmon_path: None,
        }
    }
}

impl Config {
    /// 너무 짧은 주기는 막는다 / Clamp intervals.
    pub fn normalized(mut self) -> Self {
        self.metrics_ms = self.metrics_ms.clamp(500, 10_000);
        self.temp_ms = self.temp_ms.clamp(1000, 30_000);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HubEntry {
    pub name: String,
    /// host:port
    pub addr: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub name: String,
    /// 화면에 보일 이름(덱 버튼이면 버튼 이름) / Display label (deck key label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotkeyEntry {
    pub name: String,
    pub program: String,
    pub shortcut: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "내 PC".to_string())
}

/// host 만 있으면 기본 포트를 붙인다 / Append the default port when missing.
pub fn normalize_addr(input: &str) -> String {
    let s = input.trim();
    let port = toss_proto::DEFAULT_PORT;
    if s.parse::<std::net::SocketAddr>().is_ok() {
        return s.to_string();
    }
    match s.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(ip)) => return format!("[{ip}]:{port}"),
        Ok(std::net::IpAddr::V4(ip)) => return format!("{ip}:{port}"),
        Err(_) => {}
    }
    if let Some((_, p)) = s.rsplit_once(':') {
        if s.matches(':').count() == 1 && p.parse::<u16>().is_ok() {
            return s.to_string();
        }
    }
    format!("{s}:{port}")
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Config {
        match std::fs::read_to_string(&self.path) {
            Ok(s) => serde_json::from_str::<Config>(&s).unwrap_or_else(|e| {
                tracing::warn!("설정 파일을 읽지 못해 기본값 사용 / bad config, using defaults: {e}");
                Config::default()
            }),
            Err(_) => Config::default(),
        }
        .normalized()
    }

    /// 임시 파일에 쓴 뒤 바꿔치기 / Write to a temp file, then rename.
    pub fn save(&self, cfg: &Config) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn update(&self, f: impl FnOnce(&mut Config)) -> Result<Config> {
        let mut cfg = self.load();
        f(&mut cfg);
        let cfg = cfg.normalized();
        self.save(&cfg)?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addr_gets_default_port() {
        assert_eq!(normalize_addr("192.168.0.5"), "192.168.0.5:47820");
        assert_eq!(normalize_addr("192.168.0.5:9000"), "192.168.0.5:9000");
        assert_eq!(normalize_addr("tossfront.local"), "tossfront.local:47820");
        assert_eq!(normalize_addr("fe80::1"), "[fe80::1]:47820");
    }

    #[test]
    fn save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("config.json"));
        let cfg = store.update(|c| c.metrics_ms = 10).unwrap();
        assert_eq!(cfg.metrics_ms, 500);
        assert_eq!(store.load(), cfg);
    }
}
