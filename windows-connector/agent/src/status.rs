//! 화면에 보여줄 상태 / State shown in the UI.
use serde::Serialize;
use toss_proto::msg::Metrics;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    /// 페어링한 기기 없음 / No paired hub.
    Unpaired,
    Connecting,
    Connected,
    /// 끊김(재연결 대기) / Disconnected, waiting to retry.
    Disconnected,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub state: LinkState,
    pub hub_deck_schema: Option<u32>,
    pub update_notice: Option<String>,
    pub hub_name: Option<String>,
    pub hub_addr: Option<String>,
    pub latency_ms: Option<u32>,
    /// TLS 1.3 + 지문 고정으로 연결됨 / Connected over pinned TLS 1.3.
    pub encrypted: bool,
    /// 토스프론트 화면이 켜져 있어 지표를 보내는 중 / Hub is active; metrics are flowing.
    pub active: bool,
    pub last_error: Option<String>,
    pub metrics: Option<Metrics>,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            state: LinkState::Unpaired,
            hub_deck_schema: None,
            update_notice: None,
            hub_name: None,
            hub_addr: None,
            latency_ms: None,
            encrypted: false,
            active: false,
            last_error: None,
            metrics: None,
        }
    }
}

/// 트레이 아이콘 색 / Tray icon tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Connected,
    Idle,
    Error,
}

impl Status {
    pub fn tone(&self) -> Tone {
        match self.state {
            LinkState::Connected => Tone::Connected,
            LinkState::Disconnected if self.last_error.is_some() => Tone::Error,
            _ => Tone::Idle,
        }
    }
}
