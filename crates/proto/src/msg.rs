//! 주고받는 메시지 / Messages on the wire.
use serde::{Deserialize, Serialize};

use crate::deck::{HubReply, HubRequest};

/// PC 커넥터 → 토스프론트 / Connector → hub.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Up {
    Hello {
        v: u32,
        name: String,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deck_schema: Option<u32>,
    },
    PairRequest {
        v: u32,
        name: String,
    },
    PairConfirm {
        accept: bool,
    },
    Metrics(Metrics),
    Minimap {
        png: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fps: Option<u8>,
    },
    Media(Media),
    /// 덱 편집기 요청 / Deck editor request.
    Request {
        id: u64,
        req: HubRequest,
    },
    /// 예약된 종료 시각(밀리초, 없으면 None) / Scheduled shutdown time in epoch ms.
    Power {
        shutdown_at: Option<u64>,
    },
    /// 현재 볼륨(0~100)과 음소거. 바뀔 때마다 보낸다 / Current volume and mute, sent on change.
    Volume {
        level: u8,
        muted: bool,
    },
    Result {
        id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    Ping {
        t: u64,
    },
    Pong {
        t: u64,
    },
    /// 새 버전의 모르는 메시지는 무시 / Unknown messages from newer versions are ignored.
    #[serde(other)]
    Unknown,
}

/// 토스프론트 → PC 커넥터 / Hub → connector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Down {
    Hello {
        v: u32,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deck_schema: Option<u32>,
    },
    PairAccepted {
        name: String,
    },
    PairRejected {
        reason: String,
    },
    Command {
        id: u64,
        action: Action,
    },
    /// 화면이 꺼지거나 덱이 숨으면 false: 지표 수집을 멈춘다 / false pauses metric collection.
    UpdateNotice {
        version: String,
    },
    Activity {
        active: bool,
    },
    Ping {
        t: u64,
    },
    Pong {
        t: u64,
    },
    Reply {
        id: u64,
        reply: HubReply,
    },
    Bye {
        reason: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    MediaKey {
        key: MediaKey,
    },
    Volume {
        step: VolumeStep,
    },
    /// 슬라이더용: 0~100으로 바로 지정 / For sliders: set 0-100 directly.
    SetVolume {
        level: u8,
    },
    SetMute {
        muted: bool,
    },
    /// 커넥터 설정의 허용 목록에 있는 이름만 실행 / Only names in the connector allow-list run.
    Run {
        name: String,
    },
    Hotkey {
        name: String,
    },
    Sleep,
    Lock,
    /// PC 종료. 0이면 지금, 그 외 n분 뒤(최대 24시간) / Shut down now (0) or in n minutes (max 24 h).
    Shutdown {
        minutes: u16,
    },
    /// 예약한 종료 취소 / Cancel a scheduled shutdown.
    CancelShutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeStep {
    Up,
    Down,
    Mute,
}

/// 값이 없으면 None → 화면에 "—" / None renders as "—".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    pub cpu: Option<f32>,
    pub foreground: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimap_bmp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimap_png: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_profiles: Option<Vec<String>>,
    pub fps: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub ram_used: Option<u64>,
    pub ram_total: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub playing: bool,
    pub title: String,
    pub artist: String,
    /// 곡이 바뀔 때만 채움 / Only set when the track changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<Art>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Art {
    pub mime: String,
    /// base64
    pub data: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_round_trip() {
        let m = Down::Command { id: 7, action: Action::MediaKey { key: MediaKey::PlayPause } };
        let s = serde_json::to_string(&m).unwrap();
        assert_eq!(s, r#"{"type":"command","id":7,"action":{"kind":"media_key","key":"play_pause"}}"#);
        assert_eq!(serde_json::from_str::<Down>(&s).unwrap(), m);
    }

    #[test]
    fn volume_messages() {
        let a = Down::Command { id: 1, action: Action::SetVolume { level: 35 } };
        let s = serde_json::to_string(&a).unwrap();
        assert_eq!(s, r#"{"type":"command","id":1,"action":{"kind":"set_volume","level":35}}"#);
        let v: Up = serde_json::from_str(r#"{"type":"volume","level":35,"muted":false}"#).unwrap();
        assert_eq!(v, Up::Volume { level: 35, muted: false });
    }

    #[test]
    fn shutdown_messages() {
        let a = Down::Command { id: 2, action: Action::Shutdown { minutes: 30 } };
        assert_eq!(serde_json::to_string(&a).unwrap(), r#"{"type":"command","id":2,"action":{"kind":"shutdown","minutes":30}}"#);
        let p: Up = serde_json::from_str(r#"{"type":"power","shutdown_at":null}"#).unwrap();
        assert_eq!(p, Up::Power { shutdown_at: None });
    }

    #[test]
    fn metrics_round_trip() {
        let m = Up::Metrics(Metrics { cpu: Some(23.0), ram_used: Some(1), ..Default::default() });
        let s = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<Up>(&s).unwrap(), m);
    }
}

pub fn version_is_newer(candidate: &str, installed: &str) -> bool {
    fn parts(value: &str) -> Vec<u64> {
        value.trim_start_matches('v').split('.').map(|part| part.parse().unwrap_or(0)).collect()
    }
    parts(candidate) > parts(installed)
}

#[cfg(test)]
#[test]
fn legacy_hello_without_schema_remains_readable() {
    let hub: Down = serde_json::from_str(r#"{"type":"hello","v":1,"name":"old hub"}"#).unwrap();
    assert!(matches!(hub, Down::Hello { version: None, deck_schema: None, .. }));
    let pc: Up = serde_json::from_str(r#"{"type":"hello","v":1,"name":"old pc","version":"0.6.1"}"#).unwrap();
    assert!(matches!(pc, Up::Hello { deck_schema: None, .. }));
}
