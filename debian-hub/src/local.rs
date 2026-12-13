//! 덱 화면(QML)과 점검 도구가 쓰는 로컬 유닉스 소켓 / Local Unix socket for the deck UI and tools.
//!
//! 한 줄에 JSON 하나. 들어오는 요청은 "op", 나가는 알림은 "event" 필드로 구분한다.
//! One JSON object per line. Requests carry "op", notifications carry "event".
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast::error::RecvError;
use tokio_util::codec::{Framed, LinesCodec};
use toss_proto::msg::Action;

use crate::Hub;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Command {
        action: Action,
        #[serde(default)]
        target: Option<String>,
    },
    PairOpen {
        #[serde(default)]
        seconds: Option<u64>,
    },
    PairDecide {
        accept: bool,
    },
    PairClose,
    Activity {
        active: bool,
    },
    List,
    Unpair {
        fingerprint: String,
    },
    Info,
    /// 덱 배치 / Deck layout.
    GetDeck,
    MoveKey {
        page: String,
        key: String,
        slot: u16,
    },
    /// 덱 버튼 누름 / Deck key pressed.
    Press {
        page: String,
        key: String,
    },
    /// 버튼 이미지(base64) / Key image as base64.
    GetImage {
        sha: String,
    },
    /// 새 버전 확인 / Check GitHub for a newer hub.
    UpdateCheck,
    /// 새 버전 설치 후 재시작 / Install it and restart.
    UpdateApply,
}

pub fn default_socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("tossfront-hub.sock")
}

/// 본인 계정만 접근 가능한 소켓을 연다 / Opens a socket only the owner can use.
pub async fn serve(hub: Hub, path: &Path) -> Result<()> {
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    tracing::info!("로컬 소켓 / local socket: {}", path.display());
    loop {
        let (sock, _) = listener.accept().await?;
        let hub = hub.clone();
        tokio::spawn(async move {
            if let Err(e) = client(hub, sock).await {
                tracing::debug!("로컬 연결 종료 / local client closed: {e:#}");
            }
        });
    }
}

async fn client(hub: Hub, sock: UnixStream) -> Result<()> {
    let mut io = Framed::new(sock, LinesCodec::new_with_max_length(toss_proto::MAX_FRAME));
    let mut events = hub.subscribe();
    // 새로 붙은 화면에 현재 연결 상태를 먼저 알려준다 / Tell new clients who is connected.
    for ev in hub.snapshot() {
        io.send(serde_json::to_string(&ev)?).await?;
    }
    loop {
        tokio::select! {
            line = io.next() => {
                let Some(line) = line else { return Ok(()) };
                let reply = match serde_json::from_str::<Op>(&line?) {
                    Ok(Op::UpdateCheck) => match crate::update::check_hub(&hub).await {
                        Ok(r) => json!({"event": "update", "current": crate::update::CURRENT, "latest": r.as_ref().map(|r| r.version.clone()), "available": r.is_some()}),
                        Err(e) => json!({"event": "error", "message": format!("{e:#}")}),
                    },
                    Ok(Op::UpdateApply) => {
                        let h = hub.clone();
                        tokio::spawn(async move { crate::update::apply_and_report(&h).await });
                        Value::Null
                    }
                    Ok(Op::Press { page, key }) => match hub.press(&page, &key).await {
                        Ok(()) => json!({"event": "pressed", "page": page, "key": key, "ok": true}),
                        Err(e) => json!({"event": "pressed", "page": page, "key": key, "ok": false, "message": format!("{e:#}")}),
                    },
                    Ok(op) => handle(&hub, op),
                    Err(e) => json!({"event": "error", "message": format!("잘못된 요청 / bad request: {e}")}),
                };
                if !reply.is_null() {
                    io.send(reply.to_string()).await?;
                }
            }
            ev = events.recv() => match ev {
                Ok(ev) => io.send(serde_json::to_string(&ev)?).await?,
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return Ok(()),
            }
        }
    }
}

fn handle(hub: &Hub, op: Op) -> Value {
    let err = |e: anyhow::Error| json!({"event": "error", "message": format!("{e:#}")});
    match op {
        Op::Command { action, target } => match hub.send_command(action, target.as_deref()) {
            Ok(id) => json!({"event": "sent", "id": id}),
            Err(e) => err(e),
        },
        Op::PairOpen { seconds } => {
            let secs = seconds.unwrap_or(120).clamp(10, 600);
            hub.open_pairing(Duration::from_secs(secs));
            json!({"event": "pair_open", "seconds": secs, "name": hub.name(), "fingerprint": hub.fingerprint()})
        }
        Op::PairDecide { accept } => json!({"event": "pair_decided", "delivered": hub.decide(accept)}),
        Op::PairClose => {
            hub.close_pairing();
            Value::Null
        }
        Op::Activity { active } => {
            hub.set_active(active);
            Value::Null
        }
        Op::List => json!({"event": "paired", "items": hub.paired(), "connected": hub.connected().into_iter().map(|(fp, _)| fp).collect::<Vec<_>>()}),
        Op::Unpair { fingerprint } => match hub.unpair(&fingerprint) {
            Ok(n) => json!({"event": "unpaired", "removed": n}),
            Err(e) => err(e),
        },
        Op::Info => {
            json!({"event": "info", "name": hub.name(), "fingerprint": hub.fingerprint(), "listen": hub.local_addr().to_string(), "version": crate::update::CURRENT})
        }
        Op::MoveKey { page, key, slot } => match hub.move_key(&page, &key, slot) {
            Ok(()) => json!({"event": "key_moved"}),
            Err(e) => err(e),
        },
        Op::GetDeck => json!({"event": "deck", "layout": hub.deck()}),
        Op::GetImage { sha } => match hub.image(&sha) {
            Some(bytes) => {
                use base64::Engine;
                json!({"event": "image", "sha": sha, "data": base64::engine::general_purpose::STANDARD.encode(bytes)})
            }
            None => json!({"event": "error", "message": "이미지 없음 / no image"}),
        },
        Op::UpdateCheck | Op::UpdateApply | Op::Press { .. } => Value::Null,
    }
}
