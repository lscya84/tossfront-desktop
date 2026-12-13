//! 토스 커넥터 코어. 트레이 앱과 CLI가 함께 쓴다.
//! Toss connector core shared by the tray app and the CLI.
pub mod actions;
pub mod client;
pub mod config;
mod foreground;
#[cfg(windows)]
pub use foreground::running_programs;
mod fps;
pub mod media;
pub mod metrics;
#[cfg(windows)]
mod minimap;
pub mod secret;
pub mod status;
pub mod volume;

use anyhow::Result;
use tokio::sync::{mpsc, oneshot, watch};
use toss_proto::deck::{HubReply, HubRequest};
use toss_proto::tls::Identity;

use client::{Control, Ctx};
pub use client::{PairEvent, VERSION};
pub use config::{CommandEntry, Config, ConfigStore, HubEntry, Paths};
pub use status::{LinkState, Status, Tone};

/// 실행 중인 커넥터 / A running connector.
pub struct Agent {
    ctl: mpsc::UnboundedSender<Control>,
    reqs: mpsc::UnboundedSender<client::ReqItem>,
    status: watch::Receiver<Status>,
    config: ConfigStore,
    identity: Identity,
    paths: Paths,
    /// 시작할 때의 런타임. UI 스레드에서 불려도 여기서 작업을 돌린다.
    /// Runtime captured at start, so calls from UI threads can still spawn work.
    rt: tokio::runtime::Handle,
}

/// 진행 중인 페어링 / Pairing in progress.
pub struct Pairing {
    pub events: mpsc::UnboundedReceiver<PairEvent>,
    /// true = 코드가 같음 / codes match.
    pub confirm: oneshot::Sender<bool>,
}

impl Agent {
    /// tokio 런타임 안에서 호출 / Must be called inside a tokio runtime.
    pub fn start(paths: Paths) -> Result<Self> {
        let store = secret::default_store(&paths.config_dir);
        let identity = secret::load_or_create(store.as_ref())?;
        Self::start_with(paths, identity)
    }

    pub fn start_with(paths: Paths, identity: Identity) -> Result<Self> {
        std::fs::create_dir_all(&paths.config_dir)?;
        let config = ConfigStore::new(paths.config_file());
        let (st_tx, st_rx) = watch::channel(Status::default());
        let (ctl_tx, ctl_rx) = mpsc::unbounded_channel();
        let (req_tx, req_rx) = mpsc::unbounded_channel();
        let rt = tokio::runtime::Handle::current();
        rt.spawn(client::run(Ctx { config: config.clone(), identity: identity.clone() }, ctl_rx, req_rx, st_tx));
        Ok(Self { ctl: ctl_tx, reqs: req_tx, status: st_rx, config, identity, paths, rt })
    }

    pub fn status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }

    pub fn config(&self) -> &ConfigStore {
        &self.config
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn fingerprint(&self) -> String {
        self.identity.fingerprint()
    }

    /// 설정을 다시 읽고 다시 연결 / Re-read config and reconnect.
    pub fn reload(&self) {
        let _ = self.ctl.send(Control::Reload);
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.ctl.send(Control::SetPaused(paused));
    }

    pub fn shutdown(&self) {
        let _ = self.ctl.send(Control::Shutdown);
    }

    pub fn pair(&self, addr: &str) -> Pairing {
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (ok_tx, ok_rx) = oneshot::channel();
        let identity = self.identity.clone();
        let config = self.config.clone();
        let ctl = self.ctl.clone();
        let addr = addr.to_string();
        self.rt.spawn(async move {
            match client::pair(identity, config, addr, &ev_tx, ok_rx).await {
                Ok(hub_name) => {
                    let _ = ctl.send(Control::Reload);
                    let _ = ev_tx.send(PairEvent::Done { hub_name });
                }
                Err(e) => {
                    let _ = ev_tx.send(PairEvent::Failed { message: format!("{e:#}") });
                }
            }
        });
        Pairing { events: ev_rx, confirm: ok_tx }
    }

    /// 토스프론트에 편집 요청. 연결돼 있지 않으면 바로 실패.
    /// Send an editor request to the hub; fails at once when not connected.
    pub async fn request(&self, req: HubRequest) -> Result<HubReply> {
        if self.status.borrow().state != LinkState::Connected {
            anyhow::bail!("토스프론트와 연결되지 않았어요 / not connected");
        }
        let (tx, rx) = oneshot::channel();
        self.reqs.send((req, tx)).map_err(|_| anyhow::anyhow!("커넥터 종료됨 / agent stopped"))?;
        match tokio::time::timeout(std::time::Duration::from_secs(30), rx).await {
            Ok(Ok(HubReply::Error { message })) => anyhow::bail!(message),
            Ok(Ok(r)) => Ok(r),
            Ok(Err(_)) => anyhow::bail!("요청 중 연결이 끊겼어요 / link dropped"),
            Err(_) => anyhow::bail!("응답 시간 초과 / timed out"),
        }
    }

    /// 이 PC에서 연결 정보 삭제 / Forget the hub on this PC.
    pub fn unpair(&self) -> Result<()> {
        self.config.update(|c| c.hub = None)?;
        self.reload();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI 스레드처럼 런타임 밖에서 페어링을 불러도 죽지 않아야 한다
    /// Pairing called from outside the runtime (like a UI thread) must not panic.
    #[test]
    fn pair_from_plain_thread() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let id = Identity::generate().unwrap();
        let agent = rt.block_on(async { Agent::start_with(Paths::under(dir.path().to_path_buf()), id).unwrap() });
        let mut p = std::thread::spawn(move || agent.pair("127.0.0.1:1")).join().unwrap();
        let failed = rt.block_on(async {
            loop {
                match p.events.recv().await {
                    Some(PairEvent::Failed { .. }) => return true,
                    Some(_) => continue,
                    None => return false,
                }
            }
        });
        assert!(failed);
    }
}
