//! 토스프론트 ↔ PC 연결 공통 코드 / Shared code for the Tossfront ↔ PC link.
//!
//! - 전송: TCP 위 TLS 1.3, 양쪽 모두 자체 서명 인증서 / TLS 1.3 over TCP, self-signed certs on both ends
//! - 인증: 페어링 때 서로의 인증서 지문을 고정 / Mutual certificate fingerprint pinning set during pairing
//! - 메시지: 줄 단위 JSON / Newline-delimited JSON

pub mod deck;
pub mod msg;
pub mod tls;
pub mod wire;

/// 수신기 기본 포트 / Default hub port.
pub const DEFAULT_PORT: u16 = 47820;
/// 프로토콜 버전 / Protocol version.
pub const PROTOCOL_VERSION: u32 = 1;
/// 한 메시지 최대 크기(앨범 아트 포함) / Max frame size, album art included.
pub const MAX_FRAME: usize = 512 * 1024;
