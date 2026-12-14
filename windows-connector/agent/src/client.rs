//! 토스프론트 연결 유지와 페어링 / Hub connection loop and pairing.
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::Serialize;
use std::collections::HashMap;
use tokio::net::TcpStream;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;
use toss_proto::deck::{HubReply, HubRequest};
use toss_proto::msg::{Down, Media, Up};
use toss_proto::tls::{self, HubPin, Identity};
use toss_proto::wire::{self, now_ms};
use toss_proto::PROTOCOL_VERSION;

use crate::config::{normalize_addr, Config, ConfigStore, HubEntry};
use crate::metrics::Collector;
use crate::status::{LinkState, Status};
use crate::{actions, media};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) struct Ctx {
    pub config: ConfigStore,
    pub identity: Identity,
}

#[derive(Debug)]
pub(crate) enum Control {
    Reload,
    SetPaused(bool),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum PairEvent {
    Connecting,
    /// 양쪽 화면의 코드가 같은지 확인 / Compare this code with the hub screen.
    Code {
        code: String,
    },
    /// 토스프론트에서 승인 대기 / Waiting for approval on the hub.
    Waiting,
    Done {
        hub_name: String,
    },
    Failed {
        message: String,
    },
}

async fn connect(identity: &Identity, addr: &str, pin: HubPin) -> Result<(TlsStream<TcpStream>, String)> {
    let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr)).await.context("연결 시간 초과 / connect timed out")??;
    tcp.set_nodelay(true)?;
    let cfg = tls::client_config(identity, pin)?;
    let stream = timeout(CONNECT_TIMEOUT, TlsConnector::from(cfg).connect(tls::server_name(), tcp))
        .await
        .context("암호화 연결 시간 초과 / TLS timed out")??;
    let fp = tls::peer_fingerprint(stream.get_ref().1).ok_or_else(|| anyhow!("토스프론트 인증서 없음 / no hub certificate"))?;
    Ok((stream, fp))
}

enum Flow {
    Continue,
    Exit,
}

fn apply(c: Option<Control>, paused: &mut bool) -> Flow {
    match c {
        None | Some(Control::Shutdown) => Flow::Exit,
        Some(Control::SetPaused(p)) => {
            *paused = p;
            Flow::Continue
        }
        Some(Control::Reload) => Flow::Continue,
    }
}

/// 연결 유지 루프. 끊기면 1초부터 두 배씩 최대 30초 간격으로 다시 시도한다.
/// Keeps the link up; retries with exponential backoff capped at 30 s.
/// 편집기 요청과 응답 통로 / Editor request with its reply channel.
pub(crate) type ReqItem = (HubRequest, oneshot::Sender<HubReply>);

pub(crate) async fn run(
    ctx: Ctx,
    mut ctl: mpsc::UnboundedReceiver<Control>,
    mut reqs: mpsc::UnboundedReceiver<ReqItem>,
    status: watch::Sender<Status>,
) {
    let mut paused = false;
    let mut backoff = Duration::from_secs(1);
    loop {
        let cfg = ctx.config.load();
        let base = |state: LinkState, hub: Option<&HubEntry>| Status {
            state,
            hub_name: hub.map(|h| h.name.clone()),
            hub_addr: hub.map(|h| h.addr.clone()),
            ..Status::default()
        };
        if paused {
            status.send_replace(base(LinkState::Paused, cfg.hub.as_ref()));
            if let Flow::Exit = apply(ctl.recv().await, &mut paused) {
                return;
            }
            continue;
        }
        let Some(hub) = cfg.hub.clone() else {
            status.send_replace(base(LinkState::Unpaired, None));
            if let Flow::Exit = apply(ctl.recv().await, &mut paused) {
                return;
            }
            continue;
        };

        status.send_modify(|s| {
            let err = s.last_error.take();
            *s = base(LinkState::Connecting, Some(&hub));
            s.last_error = err;
        });
        let mut connected = false;
        let result = tokio::select! {
            r = session(&ctx, &cfg, &hub, &status, &mut connected, &mut reqs) => Some(r),
            c = ctl.recv() => {
                if let Flow::Exit = apply(c, &mut paused) { return; }
                None
            }
        };
        let Some(result) = result else {
            backoff = Duration::from_secs(1);
            continue;
        };
        if connected {
            backoff = Duration::from_secs(1);
        }
        let error = result.err().map(|e| format!("{e:#}"));
        if let Some(e) = &error {
            tracing::warn!("연결 끊김 / link down: {e}");
        }
        status.send_modify(|s| {
            s.state = LinkState::Disconnected;
            s.encrypted = false;
            s.active = false;
            s.latency_ms = None;
            s.last_error = error.clone();
        });

        tokio::select! {
            _ = sleep(backoff) => {}
            c = ctl.recv() => {
                if let Flow::Exit = apply(c, &mut paused) { return; }
                backoff = Duration::from_secs(1);
                continue;
            }
        }
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

async fn session(
    ctx: &Ctx,
    cfg: &Config,
    hub: &HubEntry,
    status: &watch::Sender<Status>,
    connected: &mut bool,
    reqs: &mut mpsc::UnboundedReceiver<ReqItem>,
) -> Result<()> {
    let (stream, _) = connect(&ctx.identity, &hub.addr, HubPin::Exact(hub.fingerprint.clone())).await?;
    let (mut tx, mut rx) = wire::lines(stream).split();
    wire::send(
        &mut tx,
        &Up::Hello {
            v: PROTOCOL_VERSION,
            name: cfg.device_name.clone(),
            version: VERSION.into(),
            deck_schema: Some(toss_proto::deck::DeckLayout::default().version),
        },
    )
    .await?;
    let (hub_name, hub_version, hub_deck_schema) =
        match timeout(HELLO_TIMEOUT, wire::recv::<_, Down>(&mut rx)).await.context("토스프론트 응답 없음 / no hello")?? {
            Some(Down::Hello { name, version, deck_schema, .. }) => (name, version, deck_schema),
            Some(Down::Bye { reason }) => bail!("토스프론트가 거부함 / rejected: {reason}"),
            Some(other) => bail!("예상 못한 응답 / unexpected: {other:?}"),
            None => bail!("연결이 닫힘 / connection closed"),
        };
    *connected = true;
    tracing::info!("연결됨 / connected to {hub_name} ({})", hub.addr);
    status.send_modify(|s| {
        s.state = LinkState::Connected;
        s.hub_name = Some(hub_name.clone());
        s.hub_deck_schema = Some(hub_deck_schema.unwrap_or(1));
        s.update_notice = match hub_version.as_deref() {
            Some(VERSION) => None,
            Some(version) if toss_proto::msg::version_is_newer(version, VERSION) => Some("PC 커넥터 업데이트가 필요해요".into()),
            _ => Some("2호기 수신기를 업데이트해 주세요".into()),
        };
        s.hub_addr = Some(hub.addr.clone());
        s.encrypted = true;
        s.active = true;
        s.last_error = None;
    });

    // NVML 초기화는 비싸므로 화면이 켜져 있을 때만 유지 / Keep NVML only while the hub is active.
    let mut collector: Option<Collector> = None;
    #[cfg(windows)]
    let mut fps = crate::fps::Sampler::default();
    #[cfg(windows)]
    let mut minimap: Option<tokio::task::JoinHandle<(isize, Option<String>)>> = None;
    let fast_minimap = cfg!(windows)
        && hub_version
            .as_deref()
            .and_then(|v| {
                let mut parts = v.trim_start_matches('v').split('.');
                Some((parts.next()?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?))
            })
            .is_some_and(|v| v >= (0, 8, 30));
    #[cfg(windows)]
    let mut minimap_shown = false;
    #[cfg(windows)]
    let mut minimap_period = Duration::from_millis(200);
    let mut minimap_iv = interval(Duration::from_millis(200));
    minimap_iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut metrics_iv = interval(Duration::from_millis(cfg.metrics_ms));
    metrics_iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut media_iv = interval(Duration::from_secs(1));
    media_iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut ping_iv = interval(PING_EVERY);
    // 슬라이더가 PC 볼륨을 따라가도록 자주 확인 / Poll often so the deck slider follows the PC.
    let mut volume_iv = interval(Duration::from_millis(300));
    volume_iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut last_volume: Option<crate::volume::Volume> = None;
    // 처음 연결되면 한 번 알리고, 이후 바뀔 때만 / Report once on connect, then on change.
    let mut last_power: Option<Option<u64>> = None;
    let (res_tx, mut res_rx) = mpsc::unbounded_channel::<Up>();
    let mut active = true;
    let mut last_key = String::new();
    let mut last_media: Option<Media> = None;
    let mut last_seen = Instant::now();
    let mut pending: HashMap<u64, oneshot::Sender<HubReply>> = HashMap::new();
    let mut next_req: u64 = 1;

    loop {
        tokio::select! {
            msg = wire::recv::<_, Down>(&mut rx) => {
                last_seen = Instant::now();
                match msg? {
                    None => return Ok(()),
                    Some(Down::Command { id, action }) => {
                        // 편집기가 바꾼 허용 목록을 바로 반영 / Pick up allow-list edits immediately.
                        let allowed = ctx.config.load();
                        let tx2 = res_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let r = actions::execute(&action, &allowed.commands, &allowed.hotkeys);
                            if let Err(e) = &r {
                                tracing::warn!("명령 실패 / command failed: {e:#}");
                            }
                            let _ = tx2.send(Up::Result { id, ok: r.is_ok(), error: r.err().map(|e| e.to_string()) });
                        });
                    }
                    Some(Down::UpdateNotice { version }) => {
                        status.send_modify(|s| s.update_notice = Some(format!("2호기 업데이트 시작: {version}")));
                    }
                    Some(Down::Activity { active: a }) => {
                        active = a;
                        if a {
                            last_key.clear();
                            last_media = None;
                            last_volume = None;
                        } else {
                            collector = None;
                            #[cfg(windows)]
                            fps.stop();
                        }
                        status.send_modify(|s| s.active = a);
                    }
                    Some(Down::Ping { t }) => wire::send(&mut tx, &Up::Pong { t }).await?,
                    Some(Down::Pong { t }) => {
                        let ms = now_ms().saturating_sub(t).min(u32::MAX as u64) as u32;
                        status.send_modify(|s| s.latency_ms = Some(ms));
                    }
                    Some(Down::Reply { id, reply }) => {
                        if let Some(tx) = pending.remove(&id) {
                            let _ = tx.send(reply);
                        }
                    }
                    Some(Down::Bye { reason }) => bail!("토스프론트가 연결을 끊음 / hub closed: {reason}"),
                    Some(_) => {}
                }
            }
            _ = minimap_iv.tick(), if active && fast_minimap => {
                #[cfg(windows)]
                {
                    let local = ctx.config.load();
                    let fps = local.minimap_fps.clamp(1, 60);
                    let period = Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(fps)));
                    if minimap_period != period {
                        minimap_period = period;
                        minimap_iv = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
                        minimap_iv.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    }
                    let window = local.wow_minimap.then(crate::foreground::current).flatten()
                        .filter(|app| app.program.eq_ignore_ascii_case("Wow.exe")).map(|app| app.window);
                    if window.is_none() && minimap_shown {
                        wire::send(&mut tx, &Up::Minimap { png: None, fps: None }).await?;
                        minimap_shown = false;
                    }
                    if minimap.as_ref().is_some_and(|task| task.is_finished()) {
                        if let Ok((captured, Some(frame))) = minimap.take().unwrap().await {
                            if Some(captured) == window {
                                wire::send(&mut tx, &Up::Minimap { png: Some(frame), fps: Some(fps) }).await?;
                                minimap_shown = true;
                            }
                        }
                    }
                    if let Some(window) = window.filter(|_| minimap.is_none()) {
                        let crop = local.minimap_crop;
                        minimap = Some(tokio::task::spawn_blocking(move || (window, crate::minimap::capture(window, crop))));
                    }
                }
            }
            _ = metrics_iv.tick(), if active => {
                let c = collector.get_or_insert_with(|| Collector::new(cfg.temp_ms));
                let m = c.sample();
                #[cfg(windows)]
                let m = {
                    let mut m = m;
                    let local = ctx.config.load();
                    let foreground = crate::foreground::current();
                    let target = foreground.as_ref()
                        .filter(|app| local.profile_programs.iter().any(|p| p.eq_ignore_ascii_case(&app.program)))
                        .and_then(|app| Some((app.pid, local.presentmon_path?)));
                    m.fps = fps.sample(target).await;
                    if !fast_minimap {
                    let window = foreground.as_ref().filter(|app| local.wow_minimap && app.program.eq_ignore_ascii_case("Wow.exe")).map(|app| app.window);
                    if minimap.as_ref().is_some_and(|task| task.is_finished()) {
                        if let Ok((captured, frame)) = minimap.take().unwrap().await {
                            if Some(captured) == window {
                                m.minimap_png = frame;
                            }
                        }
                    }
                    if let Some(window) = window.filter(|_| minimap.is_none()) {
                        let crop = local.minimap_crop;
                        minimap = Some(tokio::task::spawn_blocking(move || (window, crate::minimap::capture(window, crop))));
                    }
                    }
                    m.foreground = foreground.map(|app| app.program);
                    m.running_profiles = Some(if local.profile_programs.is_empty() {
                        Vec::new()
                    } else {
                        crate::foreground::running_programs()
                            .into_iter()
                            .filter(|exe| local.profile_programs.iter().any(|p| p.eq_ignore_ascii_case(exe)))
                            .collect()
                    });
                    m
                };
                wire::send(&mut tx, &Up::Metrics(m.clone())).await?;
                status.send_modify(|s| s.metrics = Some(m));
            }
            _ = media_iv.tick(), if active => {
                let key = last_key.clone();
                match tokio::task::spawn_blocking(move || media::poll(&key)).await {
                    Ok(Some(p)) => {
                        let plain = Media { art: None, ..p.media.clone() };
                        if p.key != last_key || last_media.as_ref() != Some(&plain) {
                            wire::send(&mut tx, &Up::Media(p.media)).await?;
                            last_key = p.key;
                            last_media = Some(plain);
                        }
                    }
                    Ok(None) if last_media.is_some() => {
                        wire::send(&mut tx, &Up::Media(Media::default())).await?;
                        last_media = None;
                        last_key.clear();
                    }
                    _ => {}
                }
            }
            _ = volume_iv.tick() => {
                let power = crate::actions::shutdown_at();
                if last_power != Some(power) {
                    wire::send(&mut tx, &Up::Power { shutdown_at: power }).await?;
                    last_power = Some(power);
                }
                if !active {
                    continue;
                }
                if let Ok(Ok(v)) = tokio::task::spawn_blocking(crate::volume::get).await {
                    if last_volume != Some(v) {
                        wire::send(&mut tx, &Up::Volume { level: v.level, muted: v.muted }).await?;
                        last_volume = Some(v);
                    }
                }
            }
            _ = ping_iv.tick() => {
                if last_seen.elapsed() > IDLE_TIMEOUT {
                    bail!("토스프론트 응답 없음 / hub timed out");
                }
                wire::send(&mut tx, &Up::Ping { t: now_ms() }).await?;
            }
            Some(up) = res_rx.recv() => wire::send(&mut tx, &up).await?,
            Some((req, reply)) = reqs.recv() => {
                let id = next_req;
                next_req += 1;
                pending.insert(id, reply);
                wire::send(&mut tx, &Up::Request { id, req }).await?;
            }
        }
    }
}

/// 페어링: 양쪽 화면의 6자리 코드를 사람이 비교하고 둘 다 승인해야 저장된다.
/// Pairing: a person compares the 6-digit code on both screens and both sides must approve.
pub(crate) async fn pair(
    identity: Identity,
    config: ConfigStore,
    addr: String,
    events: &mpsc::UnboundedSender<PairEvent>,
    confirm: oneshot::Receiver<bool>,
) -> Result<String> {
    let addr = normalize_addr(&addr);
    let _ = events.send(PairEvent::Connecting);
    let (stream, hub_fp) = connect(&identity, &addr, HubPin::Pairing).await?;
    let code = tls::pairing_code(&hub_fp, &identity.fingerprint());
    let (mut tx, mut rx) = wire::lines(stream).split();
    wire::send(&mut tx, &Up::PairRequest { v: PROTOCOL_VERSION, name: config.load().device_name }).await?;
    let _ = events.send(PairEvent::Code { code });

    let accept = tokio::select! {
        r = confirm => r.unwrap_or(false),
        m = wire::recv::<_, Down>(&mut rx) => match m? {
            Some(Down::PairRejected { reason }) => bail!("토스프론트에서 거절 / rejected on hub: {reason}"),
            None => bail!("연결이 닫힘 / connection closed"),
            Some(other) => bail!("예상 못한 응답 / unexpected: {other:?}"),
        },
        _ = sleep(PAIR_TIMEOUT) => false,
    };
    wire::send(&mut tx, &Up::PairConfirm { accept }).await?;
    if !accept {
        bail!("취소함 / cancelled");
    }
    let _ = events.send(PairEvent::Waiting);
    match timeout(PAIR_TIMEOUT, wire::recv::<_, Down>(&mut rx)).await.context("시간 초과 / timed out")?? {
        Some(Down::PairAccepted { name }) => {
            config.update(|c| c.hub = Some(HubEntry { name: name.clone(), addr: addr.clone(), fingerprint: hub_fp.clone() }))?;
            Ok(name)
        }
        Some(Down::PairRejected { reason }) => bail!("토스프론트에서 거절 / rejected on hub: {reason}"),
        _ => bail!("페어링 실패 / pairing failed"),
    }
}
