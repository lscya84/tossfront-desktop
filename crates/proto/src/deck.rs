//! 덱 배치와 편집 요청 / Deck layout and editor requests.
use serde::{Deserialize, Serialize};

use crate::msg::Action;

pub const MIN_GRID: u8 = 2;
pub const MAX_GRID: u8 = 6;
/// 버튼 이미지 최대 크기 / Max key image size.
pub const MAX_IMAGE: usize = 400 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckLayout {
    #[serde(default = "one")]
    pub version: u32,
    pub pages: Vec<DeckPage>,
}

fn one() -> u32 {
    1
}

impl Default for DeckLayout {
    fn default() -> Self {
        Self {
            version: 4,
            pages: vec![
                DeckPage { id: "deck".into(), name: "스트림덱".into(), program: None, columns: 4, rows: 3, keys: vec![] },
                DeckPage { id: "home".into(), name: "스마트홈".into(), program: None, columns: 3, rows: 3, keys: vec![] },
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckPage {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    pub columns: u8,
    pub rows: u8,
    #[serde(default)]
    pub keys: Vec<DeckKey>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckKey {
    pub id: String,
    pub slot: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<KeyAppearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u8>,
    #[serde(default)]
    pub label: String,
    #[serde(default = "yes")]
    pub show_label: bool,
    /// 마스킹까지 적용한 최종 이미지 sha256 / Final masked image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// 다시 편집용 원본(자르기만) / Cropped source for re-editing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default)]
    pub mask: Mask,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(default)]
    pub action: KeyAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyAppearance {
    pub caption: Caption,
    pub shape: Mask,
    pub border: bool,
    pub transparent: bool,
    pub font: CaptionFont,
    pub size: u8,
    pub bold: bool,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_opacity: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_shape: Option<Mask>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Caption {
    Inside,
    Below,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionFont {
    Pretendard,
    Sans,
    Mono,
    NotoSansKr,
    NotoSerifKr,
    NotoMonoKr,
    Jua,
    Gaegu,
    Dongle,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mask {
    None,
    #[default]
    Rounded,
    Circle,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KeyAction {
    #[default]
    None,
    Pc {
        action: Action,
    },
    Hotkey {
        shortcut: String,
    },
    Web {
        url: String,
    },
    TextInput {
        text: String,
    },
    Photo,
    Immich {
        album: String,
    },
    Sensor {
        entity_id: String,
    },
    Weather {
        entity_id: String,
    },
    Metric {
        metric: MetricKind,
    },
    Ha {
        domain: String,
        service: String,
        entity_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricKind {
    Cpu,
    Gpu,
    Ram,
    Fps,
    Minimap,
    System,
    Clock,
    Calendar,
    Date,
}

/// A process image basename, not a path.
pub fn valid_program(s: &str) -> bool {
    s.len() <= 120
        && s.len() > 4
        && s.to_ascii_lowercase().ends_with(".exe")
        && !s.contains(['/', '\\', ':'])
        && !s.chars().any(char::is_control)
        && s.trim() == s
}

/// One chord only; no sequences, macros, or Windows system key.
pub fn shortcut_keys(s: &str) -> Option<Vec<u16>> {
    let mut parts = s.split('+').peekable();
    let mut keys = Vec::with_capacity(4);
    while let Some(part) = parts.next() {
        let part = part.trim().to_ascii_uppercase();
        let vk = if parts.peek().is_some() {
            match part.as_str() {
                "CTRL" => 0x11,
                "SHIFT" => 0x10,
                "ALT" => 0x12,
                _ => return None,
            }
        } else if part.len() == 1 && part.as_bytes()[0].is_ascii_alphanumeric() {
            part.as_bytes()[0] as u16
        } else if let Some(vk) = match part.as_str() {
            "ENTER" => Some(0x0D),
            "TAB" => Some(0x09),
            "ESCAPE" => Some(0x1B),
            "SPACE" => Some(0x20),
            "BACKSPACE" => Some(0x08),
            _ => None,
        } {
            vk
        } else {
            let n: u16 = part.strip_prefix('F')?.parse().ok()?;
            if !(1..=12).contains(&n) {
                return None;
            }
            0x6F + n
        };
        if keys.contains(&vk) || keys.len() >= 4 {
            return None;
        }
        keys.push(vk);
    }
    (!keys.is_empty()).then_some(keys)
}

pub fn valid_input_text(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= 512 && !text.chars().any(char::is_control)
}

impl DeckLayout {
    /// 저장 전 검사 / Validate before saving.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=4).contains(&self.version) {
            return Err("지원하지 않는 배치 형식".into());
        }
        let mut ids = std::collections::HashSet::new();
        let mut pages = std::collections::HashSet::new();
        let mut programs = std::collections::HashSet::new();
        for p in &self.pages {
            let built_in = matches!(p.id.as_str(), "deck" | "home");
            let manual = self.version >= 3 && p.id.strip_prefix("page-").is_some_and(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()));
            if !pages.insert(&p.id) || (p.program.is_none() && !built_in && !manual) || (p.program.is_some() && (built_in || manual)) {
                return Err("덱 프로필 ID 오류 / invalid deck profile ID".into());
            }
            if let Some(program) = &p.program {
                if !valid_program(program) || !programs.insert(program.to_ascii_lowercase()) {
                    return Err("앱 프로필에 중복 없는 .exe 파일 이름을 입력해 주세요".into());
                }
            }
            if !(MIN_GRID..=MAX_GRID).contains(&p.columns) || !(MIN_GRID..=MAX_GRID).contains(&p.rows) {
                return Err(format!("{}: 배열은 2~6 / grid must be 2-6", p.name));
            }
            let cells = p.columns as u16 * p.rows as u16;
            let mut used = std::collections::HashSet::new();
            for k in &p.keys {
                if matches!(k.action, KeyAction::Metric { metric: MetricKind::Minimap })
                    && (self.version < 4 || !p.program.as_deref().is_some_and(|exe| exe.eq_ignore_ascii_case("Wow.exe")))
                {
                    return Err("미니맵은 WOW 앱 프로필에서만 지원합니다".into());
                }
                if k.slot >= cells {
                    return Err(format!("{}: 칸 밖의 버튼 / key outside grid", k.label));
                }
                let width = u16::from(k.width.unwrap_or(1));
                let height = u16::from(k.height.unwrap_or(1));
                let cols = u16::from(p.columns);
                if width == 0 || height == 0 || k.slot % cols + width > cols || k.slot / cols + height > u16::from(p.rows) {
                    return Err("카드가 배열 밖으로 나갑니다".into());
                }
                if self.version < 2
                    && (k.width.is_some()
                        || k.height.is_some()
                        || k.appearance.is_some()
                        || matches!(
                            k.action,
                            KeyAction::Immich { .. }
                                | KeyAction::Web { .. }
                                | KeyAction::TextInput { .. }
                                | KeyAction::Photo
                                | KeyAction::Sensor { .. }
                                | KeyAction::Weather { .. }
                                | KeyAction::Metric { .. }
                        ))
                {
                    return Err("위젯은 배치 형식 2가 필요합니다".into());
                }
                if let Some(style) = &k.appearance {
                    if style.caption_opacity.is_some_and(|v| v > 100)
                        || style
                            .caption_background
                            .as_ref()
                            .is_some_and(|c| !c.strip_prefix('#').is_some_and(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit())))
                    {
                        return Err("캡션 배경 설정이 올바르지 않습니다".into());
                    }
                    if !(12..=36).contains(&style.size)
                        || !style.color.strip_prefix('#').is_some_and(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()))
                    {
                        return Err("캡션 스타일이 올바르지 않습니다".into());
                    }
                }
                if let KeyAction::Immich { album } = &k.action {
                    if !valid_album_id(album) {
                        return Err("Immich 앨범 ID가 올바르지 않습니다".into());
                    }
                }
                if let KeyAction::Sensor { entity_id } | KeyAction::Weather { entity_id } = &k.action {
                    let prefix = if matches!(k.action, KeyAction::Weather { .. }) { "weather." } else { "sensor." };
                    if !entity_id.strip_prefix(prefix).is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                    {
                        return Err("센서 엔티티가 올바르지 않습니다".into());
                    }
                }
                for row in 0..height {
                    for col in 0..width {
                        if !used.insert(k.slot + row * cols + col) {
                            return Err("카드가 겹칩니다".into());
                        }
                    }
                }
                if k.id.is_empty() || k.id.len() > 40 || !ids.insert(k.id.clone()) {
                    return Err("버튼 id 오류 / bad key id".into());
                }
                for sha in k.image.iter().chain(k.source.iter()) {
                    if !is_sha(sha) {
                        return Err("이미지 이름 오류 / bad image name".into());
                    }
                }
                if let KeyAction::TextInput { text } = &k.action {
                    if !valid_input_text(text) {
                        return Err("텍스트는 1~512자, 제어문자 없이 입력해 주세요".into());
                    }
                }
                if let KeyAction::Hotkey { shortcut } = &k.action {
                    if shortcut.len() > 40 || shortcut_keys(shortcut).is_none() {
                        return Err(format!("{}: C 또는 Ctrl+Shift+F1 형식의 단축키를 지정해 주세요", k.label));
                    }
                }
                if let KeyAction::Ha { domain, service, entity_id } = &k.action {
                    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
                    if !ok(domain) || !ok(service) || !ok(entity_id) {
                        return Err("스마트홈 동작 오류 / bad HA action".into());
                    }
                }
            }
        }
        Ok(())
    }

    /// 참조하는 모든 이미지 / Every referenced image.
    pub fn images(&self) -> Vec<String> {
        let mut v: Vec<String> = self.pages.iter().flat_map(|p| p.keys.iter()).flat_map(|k| k.image.iter().chain(k.source.iter()).cloned()).collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn find(&self, page: &str, key: &str) -> Option<&DeckKey> {
        self.pages.iter().find(|p| p.id == page)?.keys.iter().find(|k| k.id == key)
    }

    /// 화면에 보이는 HA 엔티티 / HA entities used by keys.
    pub fn ha_entities(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .pages
            .iter()
            .flat_map(|p| p.keys.iter())
            .filter_map(|k| match &k.action {
                KeyAction::Ha { entity_id, .. } | KeyAction::Sensor { entity_id } | KeyAction::Weather { entity_id } => Some(entity_id.clone()),
                _ => None,
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

pub fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// 커넥터 → 수신기 편집 요청 / Editor requests from the connector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum HubRequest {
    UpdateApply {
        version: String,
    },
    ImmichConfig {
        url: String,
        api_key: String,
        album: String,
    },
    UpdateStatus,
    RenderPreview {
        page: DeckPage,
    },
    GetDeck,
    /// 다시 편집할 때 원본 이미지 받기 / Fetch an image for re-editing.
    GetImage {
        sha: String,
    },
    PutImage {
        sha: String,
        /// base64 PNG
        data: String,
    },
    PutDeck {
        layout: DeckLayout,
    },
    HaStatus,
    HaConfig {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    HaEntities,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum HubReply {
    Ok,
    Preview {
        png: String,
    },
    UpdateStatus {
        version: String,
        ready: bool,
        failed_version: Option<String>,
    },
    Error {
        message: String,
    },
    Deck {
        layout: DeckLayout,
        images: Vec<String>,
    },
    HaStatus {
        url: String,
        configured: bool,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    HaEntities {
        items: Vec<HaEntity>,
    },
    Image {
        sha: String,
        data: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HaEntity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub entity_id: String,
    pub name: String,
    pub domain: String,
    pub state: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_is_valid() {
        DeckLayout::default().validate().unwrap();
    }

    #[test]
    fn validates_foreground_profiles_and_single_chords() {
        assert_eq!(shortcut_keys("Ctrl+Shift+F1"), Some(vec![0x11, 0x10, 0x70]));
        for chord in ["", "Ctrl+Ctrl+C", "Win+R", "C+D", "C, D", "F13"] {
            assert!(shortcut_keys(chord).is_none(), "{chord}");
        }
        let mut layout = DeckLayout::default();
        let mut page = layout.pages[0].clone();
        page.id = "wow".into();
        page.program = Some("Wow.exe".into());
        page.keys.push(serde_json::from_str(r#"{"id":"k-wow","slot":0,"action":{"type":"hotkey","shortcut":"C"}}"#).unwrap());
        layout.pages.push(page.clone());
        assert!(layout.validate().is_ok());
        page.id = "duplicate".into();
        page.program = Some("wow.EXE".into());
        page.keys.clear();
        layout.pages.push(page);
        assert!(layout.validate().is_err());
        layout.pages.pop();
        layout.pages[2].program = Some(r"C:\Game\Wow.exe".into());
        assert!(layout.validate().is_err());
    }

    #[test]
    fn rejects_overlap_and_outside() {
        let mut l = DeckLayout::default();
        let key = |id: &str, slot| DeckKey {
            id: id.into(),
            slot,
            width: None,
            appearance: None,
            height: None,
            label: id.into(),
            show_label: true,
            image: None,
            source: None,
            mask: Mask::Rounded,
            bg: None,
            action: KeyAction::None,
        };
        l.pages[0].keys = vec![key("a", 0), key("b", 0)];
        assert!(l.validate().is_err());
        l.pages[0].keys = vec![key("a", 12)];
        assert!(l.validate().is_err());
        l.pages[0].keys = vec![key("a", 11)];
        assert!(l.validate().is_ok());
    }

    #[test]
    fn key_json_shape() {
        let k: DeckKey = serde_json::from_str(
            r#"{"id":"k1","slot":2,"label":"불","mask":"circle","action":{"type":"ha","domain":"light","service":"toggle","entity_id":"light.study"}}"#,
        )
        .unwrap();
        assert!(k.show_label);
        assert_eq!(k.mask, Mask::Circle);
        assert!(matches!(k.action, KeyAction::Ha { .. }));
    }
}

#[cfg(test)]
#[test]
fn rejects_layout_with_unknown_fields() {
    let mut value = serde_json::to_value(DeckLayout::default()).unwrap();
    value["pages"][0]["future_field"] = serde_json::json!(true);
    assert!(serde_json::from_value::<DeckLayout>(value).unwrap_err().to_string().contains("unknown field"));
}

#[cfg(test)]
#[test]
fn widget_footprint_and_sensor_require_schema_two() {
    let mut layout = DeckLayout::default();
    layout.pages[0].keys = serde_json::from_value(serde_json::json!([
        {"id":"sensor","slot":0,"width":2,"height":2,"action":{"type":"sensor","entity_id":"sensor.room_temperature"}}
    ]))
    .unwrap();
    assert!(layout.validate().is_ok());
    assert_eq!(layout.ha_entities(), ["sensor.room_temperature"]);
    layout.version = 1;
    assert!(layout.validate().is_err());
    layout.version = 2;
    let mut other = layout.pages[0].keys[0].clone();
    other.id = "second".into();
    other.slot = 1;
    layout.pages[0].keys.push(other);
    assert!(layout.validate().is_err());
    layout.pages[0].keys.pop();
    layout.pages[0].keys[0].slot = 3;
    assert!(layout.validate().is_err());
}

pub fn valid_album_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}
