//! 토스프론트 쪽 수신기: PC 커넥터 연결을 받고, 덱 화면에는 로컬 소켓으로 전달한다.
//! Hub on the Tossfront: accepts PC connectors and relays to the deck UI over a local socket.
pub mod local;
pub mod update;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::time::{sleep, timeout};
use tokio_rustls::TlsAcceptor;
use toss_proto::msg::{Action, Down, Media, Metrics, Up};
use toss_proto::tls::{self, Identity};
use toss_proto::wire::{self, now_ms};
use toss_proto::PROTOCOL_VERSION;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);

/// 덱 화면으로 보내는 알림 / Events for the deck UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Connected {
        name: String,
        fingerprint: String,
    },
    Disconnected {
        name: String,
        fingerprint: String,
    },
    Metrics {
        fingerprint: String,
        metrics: Metrics,
    },
    Media {
        fingerprint: String,
        media: Media,
    },
    Volume {
        fingerprint: String,
        level: u8,
        muted: bool,
    },
    Result {
        fingerprint: String,
        id: u64,
        ok: bool,
        error: Option<String>,
    },
    /// 덱 화면에 이 코드를 크게 띄우고 승인/거절을 받는다 / Show this code and ask to approve.
    PairCode {
        name: String,
        code: String,
    },
    PairDone {
        name: String,
    },
    PairFailed {
        reason: String,
    },
    /// GitHub에 새 수신기 버전이 있음 / A newer hub release exists on GitHub.
    UpdateAvailable {
        current: String,
        latest: String,
    },
    Updating {
        version: String,
    },
    UpdateFailed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paired {
    pub name: String,
    pub fingerprint: String,
    /// 밀리초 / epoch ms
    pub added: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HubConfig {
    pub name: String,
    pub listen: String,
    /// 업데이트를 받을 GitHub 저장소 / GitHub repo for updates.
    pub update_repo: String,
    /// true면 새 버전을 찾는 즉시 설치 후 재시작 / Install and restart as soon as a release is found.
    pub auto_update: bool,
    /// 0이면 자동 확인 안 함 / 0 disables periodic checks.
    pub update_check_hours: u64,
}

impl Default for HubConfig {
    fn default() -> Self {
        Self {
            name: "토스프론트".into(),
            listen: format!("0.0.0.0:{}", toss_proto::DEFAULT_PORT),
            update_repo: "lscya84/tossfront-desktop".into(),
            auto_update: false,
            update_check_hours: 6,
        }
    }
}

struct PendingPair {
    decide: oneshot::Sender<bool>,
}

#[derive(Default)]
struct LastState {
    media: Option<Event>,
    volume: Option<Event>,
}

struct Shared {
    name: String,
    config: HubConfig,
    last: Mutex<HashMap<String, LastState>>,
    dir: PathBuf,
    identity: Identity,
    paired: Mutex<Vec<Paired>>,
    events: broadcast::Sender<Event>,
    pair_open_until: Mutex<Option<Instant>>,
    pending: Mutex<Option<PendingPair>>,
    connectors: Mutex<HashMap<String, (String, mpsc::UnboundedSender<Down>)>>,
    next_id: AtomicU64,
    active: AtomicBool,
}

/// 실행 중인 수신기 / A running hub.
#[derive(Clone)]
pub struct Hub {
    shared: Arc<Shared>,
    local_addr: SocketAddr,
}

impl Hub {
    /// dir: ~/.config/tossfront-hub (identity.json, paired.json, hub.json)
    pub async fn start(dir: &Path, listen_override: Option<&str>) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let cfg: HubConfig = read_json(&dir.join("hub.json"))?.unwrap_or_default();
        let identity = match read_json::<Identity>(&dir.join("identity.json"))? {
            Some(id) => id,
            None => {
                let id = Identity::generate()?;
                write_private(&dir.join("identity.json"), &serde_json::to_vec(&id)?)?;
                id
            }
        };
        let paired = read_json::<Vec<Paired>>(&dir.join("paired.json"))?.unwrap_or_default();
        let listen = listen_override.map(str::to_string).unwrap_or_else(|| cfg.listen.clone());
        let listen = listen.as_str();
        let listener = TcpListener::bind(listen).await.with_context(|| format!("포트 열기 실패 / bind {listen}"))?;
        let local_addr = listener.local_addr()?;
        let (events, _) = broadcast::channel(256);
        let shared = Arc::new(Shared {
            name: cfg.name.clone(),
            config: cfg,
            last: Mutex::new(HashMap::new()),
            dir: dir.to_path_buf(),
            identity,
            paired: Mutex::new(paired),
            events,
            pair_open_until: Mutex::new(None),
            pending: Mutex::new(None),
            connectors: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            active: AtomicBool::new(true),
        });
        let acceptor = TlsAcceptor::from(tls::server_config(&shared.identity)?);
        let s2 = shared.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((tcp, peer)) => {
                        let s = s2.clone();
                        let acc = acceptor.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle(s, acc, tcp).await {
                                tracing::info!("{peer} 연결 종료 / closed: {e:#}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("accept 실패 / accept failed: {e}");
                        sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        });
        tracing::info!("수신 대기 / listening on {local_addr}, 지문 / fingerprint {}", shared.identity.fingerprint());
        Ok(Self { shared, local_addr })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn name(&self) -> &str {
        &self.shared.name
    }

    pub fn fingerprint(&self) -> String {
        self.shared.identity.fingerprint()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.shared.events.subscribe()
    }

    pub fn paired(&self) -> Vec<Paired> {
        self.shared.paired.lock().unwrap().clone()
    }

    /// 지금 연결된 PC (지문, 이름) / Connected PCs (fingerprint, name).
    pub fn connected(&self) -> Vec<(String, String)> {
        self.shared.connectors.lock().unwrap().iter().map(|(fp, (name, _))| (fp.clone(), name.clone())).collect()
    }

    pub fn config_dir(&self) -> &Path {
        &self.shared.dir
    }

    pub fn config(&self) -> &HubConfig {
        &self.shared.config
    }

    /// 덱 화면에 알림을 보낸다 / Broadcast an event to local clients.
    pub fn emit(&self, ev: Event) {
        let _ = self.shared.events.send(ev);
    }

    /// 새로 붙은 화면에 줄 현재 상태 / Current state for a newly attached client.
    pub fn snapshot(&self) -> Vec<Event> {
        let mut out = Vec::new();
        let connected = self.connected();
        let last = self.shared.last.lock().unwrap();
        for (fp, name) in connected {
            out.push(Event::Connected { name, fingerprint: fp.clone() });
            if let Some(l) = last.get(&fp) {
                out.extend(l.media.iter().cloned());
                out.extend(l.volume.iter().cloned());
            }
        }
        out
    }

    /// 정해진 시간 동안만 새 PC 페어링을 받는다 / Accept new PCs only within this window.
    pub fn open_pairing(&self, dur: Duration) {
        *self.shared.pair_open_until.lock().unwrap() = Some(Instant::now() + dur);
    }

    pub fn close_pairing(&self) {
        *self.shared.pair_open_until.lock().unwrap() = None;
        if let Some(p) = self.shared.pending.lock().unwrap().take() {
            let _ = p.decide.send(false);
        }
    }

    /// 덱 화면에서 코드 확인 결과 / The deck user's decision on the shown code.
    pub fn decide(&self, accept: bool) -> bool {
        match self.shared.pending.lock().unwrap().take() {
            Some(p) => p.decide.send(accept).is_ok(),
            None => false,
        }
    }

    /// 덱 화면이 꺼지면 false: PC가 지표 수집을 멈춘다 / false makes PCs stop collecting metrics.
    pub fn set_active(&self, active: bool) {
        self.shared.active.store(active, Ordering::Relaxed);
        for (_, tx) in self.shared.connectors.lock().unwrap().values() {
            let _ = tx.send(Down::Activity { active });
        }
    }

    /// target 이 없으면 처음 연결된 PC로 / Without a target, the first connected PC.
    pub fn send_command(&self, action: Action, target: Option<&str>) -> Result<u64> {
        let map = self.shared.connectors.lock().unwrap();
        let tx = match target {
            Some(t) => map.iter().find(|(fp, (name, _))| fp.starts_with(t) || name == t).map(|(_, (_, tx))| tx),
            None => map.values().next().map(|(_, tx)| tx),
        }
        .ok_or_else(|| anyhow!("연결된 PC 없음 / no connected PC"))?;
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        tx.send(Down::Command { id, action }).map_err(|_| anyhow!("연결 끊김 / disconnected"))?;
        Ok(id)
    }

    /// 지문 앞부분으로 삭제. 연결 중이면 끊는다 / Remove by fingerprint prefix; drops live sessions.
    pub fn unpair(&self, prefix: &str) -> Result<usize> {
        if prefix.len() < 6 {
            bail!("지문 앞 6자 이상 / give at least 6 characters");
        }
        let removed = {
            let mut list = self.shared.paired.lock().unwrap();
            let before = list.len();
            list.retain(|p| !p.fingerprint.starts_with(prefix));
            save_paired(&self.shared.dir, &list)?;
            before - list.len()
        };
        let mut map = self.shared.connectors.lock().unwrap();
        for (fp, (_, tx)) in map.iter() {
            if fp.starts_with(prefix) {
                let _ = tx.send(Down::Bye { reason: "페어링 삭제 / unpaired".into() });
            }
        }
        map.retain(|fp, _| !fp.starts_with(prefix));
        Ok(removed)
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(serde_json::from_str(&s).with_context(|| format!("{} 읽기 실패 / bad json", path.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(data)?;
    }
    #[cfg(not(unix))]
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn save_paired(dir: &Path, list: &[Paired]) -> Result<()> {
    write_private(&dir.join("paired.json"), &serde_json::to_vec_pretty(list)?)
}

async fn handle(shared: Arc<Shared>, acceptor: TlsAcceptor, tcp: TcpStream) -> Result<()> {
    tcp.set_nodelay(true)?;
    let stream = timeout(HANDSHAKE_TIMEOUT, acceptor.accept(tcp)).await.context("TLS 시간 초과 / TLS timed out")??;
    let peer_fp = tls::peer_fingerprint(stream.get_ref().1).ok_or_else(|| anyhow!("클라이언트 인증서 없음 / no client cert"))?;
    let known = shared.paired.lock().unwrap().iter().find(|p| p.fingerprint == peer_fp).cloned();
    let (mut tx, mut rx) = wire::lines(stream).split();
    let first = timeout(HANDSHAKE_TIMEOUT, wire::recv::<_, Up>(&mut rx)).await.context("첫 메시지 없음 / no first message")??;
    match (first, known) {
        (Some(Up::Hello { name, .. }), Some(p)) => session(shared, tx, rx, peer_fp, if name.is_empty() { p.name } else { name }).await,
        (Some(Up::PairRequest { name, .. }), _) => pairing(shared, tx, rx, peer_fp, name).await,
        _ => {
            let _ = wire::send(&mut tx, &Down::Bye { reason: "페어링되지 않은 기기 / not paired".into() }).await;
            bail!("페어링되지 않은 연결 거부 / rejected unpaired peer {}", &peer_fp[..12])
        }
    }
}

type Tx = futures_util::stream::SplitSink<wire::Lines<tokio_rustls::server::TlsStream<TcpStream>>, String>;
type Rx = futures_util::stream::SplitStream<wire::Lines<tokio_rustls::server::TlsStream<TcpStream>>>;

async fn pairing(shared: Arc<Shared>, mut tx: Tx, mut rx: Rx, peer_fp: String, name: String) -> Result<()> {
    let open = shared.pair_open_until.lock().unwrap().map(|t| Instant::now() < t).unwrap_or(false);
    if !open {
        wire::send(&mut tx, &Down::PairRejected { reason: "토스프론트에서 페어링을 먼저 켜 주세요 / open pairing on the hub first".into() }).await?;
        bail!("페어링 창이 닫혀 있음 / pairing window closed");
    }
    let code = tls::pairing_code(&shared.identity.fingerprint(), &peer_fp);
    let (dec_tx, mut dec_rx) = oneshot::channel();
    if let Some(old) = shared.pending.lock().unwrap().replace(PendingPair { decide: dec_tx }) {
        let _ = old.decide.send(false);
    }
    let _ = shared.events.send(Event::PairCode { name: name.clone(), code });

    let mut hub_ok: Option<bool> = None;
    let mut pc_ok: Option<bool> = None;
    let deadline = sleep(PAIR_TIMEOUT);
    tokio::pin!(deadline);
    let outcome: Result<()> = loop {
        if hub_ok == Some(false) || pc_ok == Some(false) {
            break Err(anyhow!("거절됨 / declined"));
        }
        if hub_ok == Some(true) && pc_ok == Some(true) {
            break Ok(());
        }
        tokio::select! {
            d = &mut dec_rx, if hub_ok.is_none() => hub_ok = Some(d.unwrap_or(false)),
            m = wire::recv::<_, Up>(&mut rx), if pc_ok.is_none() => match m {
                Ok(Some(Up::PairConfirm { accept })) => pc_ok = Some(accept),
                Ok(_) | Err(_) => break Err(anyhow!("PC 연결 끊김 / PC went away")),
            },
            _ = &mut deadline => break Err(anyhow!("시간 초과 / timed out")),
        }
    };
    shared.pending.lock().unwrap().take();

    match outcome {
        Ok(()) => {
            {
                let mut list = shared.paired.lock().unwrap();
                list.retain(|p| p.fingerprint != peer_fp);
                list.push(Paired { name: name.clone(), fingerprint: peer_fp.clone(), added: now_ms() });
                save_paired(&shared.dir, &list)?;
            }
            *shared.pair_open_until.lock().unwrap() = None;
            wire::send(&mut tx, &Down::PairAccepted { name: shared.name.clone() }).await?;
            let _ = shared.events.send(Event::PairDone { name });
            Ok(())
        }
        Err(e) => {
            let _ = wire::send(&mut tx, &Down::PairRejected { reason: e.to_string() }).await;
            let _ = shared.events.send(Event::PairFailed { reason: e.to_string() });
            Err(e)
        }
    }
}

async fn session(shared: Arc<Shared>, mut tx: Tx, mut rx: Rx, fp: String, name: String) -> Result<()> {
    wire::send(&mut tx, &Down::Hello { v: PROTOCOL_VERSION, name: shared.name.clone() }).await?;
    wire::send(&mut tx, &Down::Activity { active: shared.active.load(Ordering::Relaxed) }).await?;
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Down>();
    // 같은 PC가 다시 붙으면 이전 연결을 대체 / A reconnect replaces the previous session.
    shared.connectors.lock().unwrap().insert(fp.clone(), (name.clone(), out_tx.clone()));
    let _ = shared.events.send(Event::Connected { name: name.clone(), fingerprint: fp.clone() });
    tracing::info!("PC 연결 / connected: {name}");

    let result = pump(&shared, &mut tx, &mut rx, &fp, &mut out_rx).await;

    {
        let mut map = shared.connectors.lock().unwrap();
        if map.get(&fp).map(|(_, t)| t.same_channel(&out_tx)).unwrap_or(false) {
            map.remove(&fp);
            shared.last.lock().unwrap().remove(&fp);
        }
    }
    let _ = shared.events.send(Event::Disconnected { name, fingerprint: fp });
    result
}

async fn pump(shared: &Shared, tx: &mut Tx, rx: &mut Rx, fp: &str, out_rx: &mut mpsc::UnboundedReceiver<Down>) -> Result<()> {
    loop {
        tokio::select! {
            m = timeout(IDLE_TIMEOUT, wire::recv::<_, Up>(rx)) => {
                let fingerprint = fp.to_string();
                match m.context("PC 응답 없음 / PC timed out")?? {
                    None => return Ok(()),
                    Some(Up::Metrics(metrics)) => { let _ = shared.events.send(Event::Metrics { fingerprint, metrics }); }
                    Some(Up::Media(media)) => {
                        let ev = Event::Media { fingerprint: fingerprint.clone(), media };
                        shared.last.lock().unwrap().entry(fingerprint).or_default().media = Some(ev.clone());
                        let _ = shared.events.send(ev);
                    }
                    Some(Up::Volume { level, muted }) => {
                        let ev = Event::Volume { fingerprint: fingerprint.clone(), level, muted };
                        shared.last.lock().unwrap().entry(fingerprint).or_default().volume = Some(ev.clone());
                        let _ = shared.events.send(ev);
                    }
                    Some(Up::Result { id, ok, error }) => { let _ = shared.events.send(Event::Result { fingerprint, id, ok, error }); }
                    Some(Up::Ping { t }) => wire::send(tx, &Down::Pong { t }).await?,
                    Some(_) => {}
                }
            }
            Some(d) = out_rx.recv() => {
                let bye = matches!(d, Down::Bye { .. });
                wire::send(tx, &d).await?;
                if bye { return Ok(()); }
            }
        }
    }
}
