//! 커넥터 ↔ 수신기 전 과정 테스트 / End-to-end connector ↔ hub test.
use std::time::Duration;

use base64::Engine;
use sha2::Digest;
use tokio::sync::broadcast;
use tokio::time::timeout;
use toss_agent::{Agent, CommandEntry, HubEntry, LinkState, PairEvent, Pairing, Paths};
use toss_proto::deck::{DeckKey, HubReply, HubRequest, KeyAction, Mask};
use toss_proto::msg::Action;
use toss_proto::tls::Identity;
use tossfront_hub::{Event, Hub};

const WAIT: Duration = Duration::from_secs(15);

async fn next_event<T>(rx: &mut broadcast::Receiver<Event>, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    timeout(WAIT, async {
        loop {
            if let Some(v) = pick(rx.recv().await.expect("hub events")) {
                return v;
            }
        }
    })
    .await
    .expect("event timed out")
}

fn agent(dir: &tempfile::TempDir) -> Agent {
    Agent::start_with(Paths::under(dir.path().to_path_buf()), Identity::generate().unwrap()).unwrap()
}

async fn wait_state(a: &Agent, want: impl Fn(&toss_agent::Status) -> bool) -> toss_agent::Status {
    let mut rx = a.status();
    let s = timeout(WAIT, rx.wait_for(|s| want(s))).await.expect("status timed out").expect("status channel");
    s.clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pair_connect_command_and_reject_strangers() {
    let hub_dir = tempfile::tempdir().unwrap();
    let hub = Hub::start(hub_dir.path(), Some("127.0.0.1:0")).await.unwrap();
    let addr = hub.local_addr().to_string();
    let mut events = hub.subscribe();

    // 1) 페어링 창이 닫혀 있으면 거절 / pairing is refused while the window is closed
    let pc_dir = tempfile::tempdir().unwrap();
    let pc = agent(&pc_dir);
    pc.config()
        .update(|c| {
            c.device_name = "test-pc".into();
            c.commands.push(CommandEntry { name: "ok".into(), label: None, program: "true".into(), args: vec![] });
        })
        .unwrap();
    let Pairing { events: mut early, confirm: _keep } = pc.pair(&addr);
    let failed = timeout(WAIT, async {
        loop {
            if let Some(PairEvent::Failed { message }) = early.recv().await {
                return message;
            }
        }
    })
    .await
    .unwrap();
    assert!(failed.contains("open pairing"), "{failed}");

    // 2) 양쪽 코드가 같고 둘 다 승인하면 저장 / same code on both sides, both approve
    hub.open_pairing(Duration::from_secs(60));
    let Pairing { events: mut pev, confirm } = pc.pair(&addr);
    let pc_code = timeout(WAIT, async {
        loop {
            match pev.recv().await.unwrap() {
                PairEvent::Code { code } => return code,
                PairEvent::Failed { message } => panic!("{message}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    let hub_code = next_event(&mut events, |e| match e {
        Event::PairCode { code, name } => {
            assert_eq!(name, "test-pc");
            Some(code)
        }
        _ => None,
    })
    .await;
    assert_eq!(pc_code, hub_code);
    confirm.send(true).unwrap();
    assert!(hub.decide(true));
    let done = timeout(WAIT, async {
        loop {
            match pev.recv().await.unwrap() {
                PairEvent::Done { hub_name } => return hub_name,
                PairEvent::Failed { message } => panic!("{message}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(done, hub.name());
    assert_eq!(hub.paired().len(), 1);
    assert_eq!(pc.config().load().hub.unwrap().fingerprint, hub.fingerprint());

    // 3) 자동 연결 후 지표 수신 / auto-connect, then metrics arrive
    next_event(&mut events, |e| matches!(e, Event::Connected { ref name, .. } if name == "test-pc").then_some(())).await;
    let metrics = next_event(&mut events, |e| match e {
        Event::Metrics { metrics, .. } => Some(metrics),
        _ => None,
    })
    .await;
    assert!(metrics.ram_total.unwrap_or(0) > 0);
    let st = wait_state(&pc, |s| s.state == LinkState::Connected).await;
    assert!(st.encrypted);

    // 4) 허용된 명령만 실행 / only allow-listed commands run
    let id = hub.send_command(Action::Run { name: "ok".into() }, None).unwrap();
    let ok = next_event(&mut events, |e| match e {
        Event::Result { id: i, ok, .. } if i == id => Some(ok),
        _ => None,
    })
    .await;
    assert!(ok);
    let id = hub.send_command(Action::Run { name: "rm".into() }, None).unwrap();
    let (ok, err) = next_event(&mut events, |e| match e {
        Event::Result { id: i, ok, error, .. } if i == id => Some((ok, error)),
        _ => None,
    })
    .await;
    assert!(!ok);
    assert!(err.unwrap().contains("not allowed"));

    // 4-0) 덱 편집: 이미지 → 배치 저장 → 버튼 누르면 PC 명령
    // Deck editing: image → layout → pressing the key runs the PC command
    let HubReply::Deck { mut layout, .. } = pc.request(HubRequest::GetDeck).await.unwrap() else { panic!("deck") };
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(b"pixels");
    let sha: String = sha2::Sha256::digest(&png).iter().map(|b| format!("{b:02x}")).collect();
    let data = base64::engine::general_purpose::STANDARD.encode(&png);
    assert_eq!(pc.request(HubRequest::PutImage { sha: sha.clone(), data }).await.unwrap(), HubReply::Ok);
    layout.pages[0].keys.push(DeckKey {
        id: "ok".into(),
        slot: 0,
        width: None,
        appearance: None,
        height: None,
        label: "실행".into(),
        show_label: true,
        image: Some(sha.clone()),
        source: None,
        mask: Mask::Rounded,
        bg: None,
        action: KeyAction::Pc { action: Action::Run { name: "ok".into() } },
    });
    assert_eq!(pc.request(HubRequest::PutDeck { layout: layout.clone() }).await.unwrap(), HubReply::Ok);
    next_event(&mut events, |e| matches!(e, Event::DeckChanged).then_some(())).await;
    assert_eq!(hub.deck(), layout);
    assert!(hub.image(&sha).is_some());
    hub.press("deck", "ok").await.unwrap();
    let ok = next_event(&mut events, |e| match e {
        Event::Result { ok, .. } => Some(ok),
        _ => None,
    })
    .await;
    assert!(ok);
    // 없는 이미지를 가리키면 거부 / layouts pointing at missing images are refused
    layout.pages[0].keys[0].image = Some("a".repeat(64));
    assert!(pc.request(HubRequest::PutDeck { layout }).await.is_err());
    // HA 미설정 상태 / HA not configured
    match pc.request(HubRequest::HaStatus).await.unwrap() {
        HubReply::HaStatus { configured, .. } => assert!(!configured),
        other => panic!("{other:?}"),
    }

    // 4-0b) 종료 예약은 Windows 전용: Linux에서는 실패 결과 / Shutdown is Windows-only: fails on Linux
    let id = hub.send_command(Action::Shutdown { minutes: 15 }, None).unwrap();
    let ok = next_event(&mut events, |e| match e {
        Event::Result { id: i, ok, .. } if i == id => Some(ok),
        _ => None,
    })
    .await;
    assert!(!ok);
    assert!(hub.snapshot().iter().any(|e| matches!(e, Event::Power { shutdown_at: None, .. })));

    // 4-1) 볼륨 지정은 Windows 전용: Linux에서는 실패 결과가 돌아온다
    // Absolute volume is Windows-only: on Linux a failed result comes back
    let id = hub.send_command(Action::SetVolume { level: 35 }, None).unwrap();
    let ok = next_event(&mut events, |e| match e {
        Event::Result { id: i, ok, .. } if i == id => Some(ok),
        _ => None,
    })
    .await;
    assert!(!ok);

    // 5) 지표 일시정지 / activity pause reaches the PC
    hub.set_active(false);
    wait_state(&pc, |s| !s.active).await;
    hub.set_active(true);
    wait_state(&pc, |s| s.active).await;

    // 6) 페어링 안 된 PC는 수신기 지문을 알아도 거부 / an unpaired PC is refused even with the right hub pin
    let other_dir = tempfile::tempdir().unwrap();
    let stranger = agent(&other_dir);
    stranger.config().update(|c| c.hub = Some(HubEntry { name: "x".into(), addr: addr.clone(), fingerprint: hub.fingerprint() })).unwrap();
    stranger.reload();
    let st = wait_state(&stranger, |s| s.state == LinkState::Disconnected).await;
    assert!(st.last_error.unwrap().contains("rejected"));

    // 7) 지문이 다른 수신기에는 연결하지 않음 / a hub with a different fingerprint is refused
    let third_dir = tempfile::tempdir().unwrap();
    let third = agent(&third_dir);
    third.config().update(|c| c.hub = Some(HubEntry { name: "x".into(), addr: addr.clone(), fingerprint: "00".repeat(32) })).unwrap();
    third.reload();
    let st = wait_state(&third, |s| s.state == LinkState::Disconnected).await;
    assert!(st.last_error.is_some());
    assert_eq!(hub.connected().len(), 1);

    // 8) 수신기에서 삭제하면 끊김 / unpairing on the hub drops the PC
    let fp = pc.fingerprint();
    assert_eq!(hub.unpair(&fp[..12]).unwrap(), 1);
    let st = wait_state(&pc, |s| s.state == LinkState::Disconnected).await;
    assert!(st.last_error.is_some());
    pc.shutdown();
}
