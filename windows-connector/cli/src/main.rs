//! 토스 커넥터 CLI. 트레이 앱과 같은 설정과 키를 쓴다.
//! Toss connector CLI sharing config and keys with the tray app.
use std::io::Write;

use anyhow::{bail, Result};
use toss_agent::{Agent, CommandEntry, PairEvent, Paths};

const HELP: &str = "toss-connector-cli <명령 / command>
  info                         이 PC 지문·연결 정보 / fingerprint and hub
  pair <주소[:포트]>           토스프론트와 페어링 / pair with a hub
  run                          연결 유지, 상태 출력 / stay connected, print status
  unpair                       연결 정보 삭제 / forget the hub
  metrics                      지표 한 번 출력 / print one metric sample
  allow <이름> <프로그램> [인자…] 실행 허용 추가 / allow a program
  disallow <이름>              실행 허용 삭제 / remove an allowed program";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into())).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::default_for_user()?;
    match args.first().map(String::as_str) {
        Some("info") => {
            let agent = Agent::start(paths)?;
            let cfg = agent.config().load();
            println!("PC 이름 / name: {}", cfg.device_name);
            println!("지문 / fingerprint: {}", agent.fingerprint());
            println!("설정 / config: {}", agent.config().path().display());
            match cfg.hub {
                Some(h) => println!("토스프론트 / hub: {} ({}) {}", h.name, h.addr, h.fingerprint),
                None => println!("토스프론트 / hub: 없음 / none"),
            }
            println!("허용 명령 / allowed: {}", cfg.commands.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "));
        }
        Some("pair") => {
            let Some(addr) = args.get(1) else { bail!("주소가 필요해요 / address required") };
            let agent = Agent::start(paths)?;
            let toss_agent::Pairing { mut events, confirm } = agent.pair(addr);
            let mut confirm = Some(confirm);
            while let Some(ev) = events.recv().await {
                match ev {
                    PairEvent::Connecting => println!("연결 중… / connecting…"),
                    PairEvent::Code { code } => {
                        print!("토스프론트 화면의 코드가 {code} 인가요? [y/N] ");
                        std::io::stdout().flush()?;
                        let answer = tokio::task::spawn_blocking(|| {
                            let mut s = String::new();
                            std::io::stdin().read_line(&mut s).map(|_| s)
                        })
                        .await??;
                        let ok = matches!(answer.trim(), "y" | "Y" | "yes");
                        if let Some(c) = confirm.take() {
                            let _ = c.send(ok);
                        }
                    }
                    PairEvent::Waiting => println!("토스프론트에서 승인해 주세요 / approve on the hub"),
                    PairEvent::Done { hub_name } => {
                        println!("연결됨 / paired: {hub_name}");
                        return Ok(());
                    }
                    PairEvent::Failed { message } => bail!("{message}"),
                }
            }
        }
        Some("run") => {
            let agent = Agent::start(paths)?;
            let mut st = agent.status();
            loop {
                tokio::select! {
                    r = st.changed() => {
                        if r.is_err() { break; }
                        let s = st.borrow_and_update().clone();
                        println!("{}", serde_json::to_string(&s)?);
                    }
                    _ = tokio::signal::ctrl_c() => break,
                }
            }
            agent.shutdown();
        }
        Some("unpair") => {
            Agent::start(paths)?.unpair()?;
            println!("삭제함 / removed");
        }
        Some("metrics") => {
            let mut c = toss_agent::metrics::Collector::new(0);
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            println!("{}", serde_json::to_string_pretty(&c.sample())?);
        }
        Some("allow") if args.len() >= 3 => {
            let entry = CommandEntry { name: args[1].clone(), label: None, program: args[2].clone(), args: args[3..].to_vec() };
            let store = toss_agent::ConfigStore::new(paths.config_file());
            store.update(|c| {
                c.commands.retain(|x| x.name != entry.name);
                c.commands.push(entry.clone());
            })?;
            println!("허용함 / allowed: {}", entry.name);
        }
        Some("disallow") if args.len() >= 2 => {
            let store = toss_agent::ConfigStore::new(paths.config_file());
            store.update(|c| c.commands.retain(|x| x.name != args[1]))?;
            println!("삭제함 / removed: {}", args[1]);
        }
        _ => println!("{HELP}"),
    }
    Ok(())
}
