//! Home Assistant REST 연동 / Home Assistant REST client.
//!
//! 주소는 `<config>/ha.json`, 토큰은 `<config>/ha-token`(0600). 토큰은 PC로 돌려주지 않는다.
//! URL in `ha.json`, token in `ha-token` (0600). The token is never sent back to the PC.
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use toss_proto::deck::HaEntity;

/// 버튼으로 쓸 만한 도메인 / Domains worth putting on a key.
const DOMAINS: &[&str] = &[
    "sensor",
    "weather",
    "light",
    "switch",
    "fan",
    "cover",
    "climate",
    "scene",
    "script",
    "automation",
    "input_boolean",
    "input_button",
    "button",
    "media_player",
    "lock",
    "vacuum",
    "humidifier",
    "siren",
];

#[derive(Debug, Clone, Default)]
pub struct HaConfig {
    pub url: String,
    pub token: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct HaFile {
    url: String,
}

/// 덱 타일에 보여줄 상태 / State shown on a deck tile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TileState {
    pub temperature: Option<f64>,
    pub unit: Option<String>,
    pub state: String,
    pub name: String,
}

impl HaConfig {
    pub fn configured(&self) -> bool {
        !self.url.is_empty() && self.token.is_some()
    }

    pub fn load(dir: &Path) -> Self {
        let url = std::fs::read_to_string(dir.join("ha.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<HaFile>(&s).ok())
            .map(|f| f.url)
            .unwrap_or_default();
        let token = std::fs::read_to_string(dir.join("ha-token")).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        Self { url, token }
    }

    /// token 이 None 이면 기존 토큰 유지 / None keeps the stored token.
    pub fn save(dir: &Path, url: &str, token: Option<&str>) -> Result<Self> {
        let url = url.trim().trim_end_matches('/').to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() > 200 {
            bail!("주소는 http:// 또는 https:// 로 시작해요 / URL must start with http(s)://");
        }
        std::fs::write(dir.join("ha.json"), serde_json::to_vec(&HaFile { url: url.clone() })?)?;
        if let Some(t) = token.map(str::trim).filter(|t| !t.is_empty()) {
            if t.len() > 1000 || t.chars().any(char::is_whitespace) {
                bail!("토큰 형식 오류 / bad token");
            }
            let path = dir.join("ha-token");
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
                f.write_all(t.as_bytes())?;
            }
            #[cfg(not(unix))]
            std::fs::write(&path, t)?;
        }
        Ok(Self::load(dir))
    }

    fn agent() -> ureq::Agent {
        ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(4)).timeout(Duration::from_secs(8)).build()
    }

    fn token(&self) -> Result<&str> {
        if self.url.is_empty() {
            bail!("Home Assistant 주소가 없어요 / HA URL not set");
        }
        self.token.as_deref().ok_or_else(|| anyhow!("Home Assistant 토큰이 없어요 / HA token not set"))
    }

    fn get(&self, path: &str) -> Result<ureq::Response> {
        let token = self.token()?;
        Self::agent().get(&format!("{}{path}", self.url)).set("Authorization", &format!("Bearer {token}")).call().map_err(map_err)
    }

    /// 연결 확인 / Connectivity check.
    pub fn check(&self) -> Result<()> {
        self.get("/api/")?;
        Ok(())
    }

    /// 버튼으로 쓸 수 있는 엔티티 목록 / Entities usable on keys.
    pub fn entities(&self) -> Result<Vec<HaEntity>> {
        let raw: Vec<RawState> = self.get("/api/states")?.into_json()?;
        let mut items: Vec<HaEntity> = raw
            .into_iter()
            .filter_map(|s| {
                let domain = s.entity_id.split('.').next()?.to_string();
                DOMAINS.contains(&domain.as_str()).then(|| HaEntity {
                    name: s.attributes.friendly_name.clone().unwrap_or_else(|| s.entity_id.clone()),
                    entity_id: s.entity_id,
                    domain,
                    state: s.state,
                    unit: s.attributes.unit_of_measurement,
                })
            })
            .collect();
        items.sort_by(|a, b| a.domain.cmp(&b.domain).then(a.name.cmp(&b.name)));
        Ok(items)
    }

    /// 지정 엔티티들의 상태 / States of the given entities.
    pub fn states(&self, wanted: &[String]) -> Result<BTreeMap<String, TileState>> {
        let raw: Vec<RawState> = self.get("/api/states")?.into_json()?;
        Ok(raw
            .into_iter()
            .filter(|s| s.entity_id == "sun.sun" || wanted.binary_search(&s.entity_id).is_ok())
            .map(|s| {
                let name = s.attributes.friendly_name.unwrap_or_else(|| s.entity_id.clone());
                (
                    s.entity_id,
                    TileState {
                        state: s.state,
                        name,
                        unit: s.attributes.unit_of_measurement.or(s.attributes.temperature_unit),
                        temperature: s.attributes.temperature,
                    },
                )
            })
            .collect())
    }

    pub fn call(&self, domain: &str, service: &str, entity_id: &str) -> Result<()> {
        let token = self.token()?;
        Self::agent()
            .post(&format!("{}/api/services/{domain}/{service}", self.url))
            .set("Authorization", &format!("Bearer {token}"))
            .send_json(serde_json::json!({ "entity_id": entity_id }))
            .map_err(map_err)?;
        Ok(())
    }
}

fn map_err(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(401, _) => anyhow!("토큰이 맞지 않아요 / HA rejected the token"),
        ureq::Error::Status(code, _) => anyhow!("Home Assistant 응답 {code} / HA returned {code}"),
        ureq::Error::Transport(t) => anyhow!("Home Assistant에 연결할 수 없어요 / cannot reach HA: {t}"),
    }
}

#[derive(Deserialize)]
struct RawState {
    entity_id: String,
    state: String,
    #[serde(default)]
    attributes: RawAttrs,
}

#[derive(Deserialize, Default)]
struct RawAttrs {
    unit_of_measurement: Option<String>,
    temperature: Option<f64>,
    temperature_unit: Option<String>,
    friendly_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_keeps_token_and_validates_url() {
        let dir = tempfile::tempdir().unwrap();
        assert!(HaConfig::save(dir.path(), "homeassistant.local:8123", Some("t")).is_err());
        let c = HaConfig::save(dir.path(), "http://ha.local:8123/", Some("abc")).unwrap();
        assert_eq!(c.url, "http://ha.local:8123");
        assert!(c.configured());
        let c = HaConfig::save(dir.path(), "http://ha.local:8124", None).unwrap();
        assert_eq!(c.token.as_deref(), Some("abc"));
    }
}
