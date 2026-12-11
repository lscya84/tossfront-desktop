//! tossfront-hub: 토스프론트에서 실행하는 수신기와 점검 명령 / Hub daemon and diagnostic commands.
use std::io::Write;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::UnixStream;
use tokio_util::codec::{Framed, LinesCodec};
use tossfront_hub::{local, Hub};

use tossfront_hub::ui;

const HELP: &str = "tossfront-hub <명령 / command>
  serve [--listen 0.0.0.0:47820]   수신기 실행 / run the hub
  pair                             PC 페어링 받기 / accept a new PC
  watch                            알림 출력 / print events
  send <action-json>               명령 보내기 / send a command
                                   예: '{\"kind\":\"media_key\",\"key\":\"play_pause\"}'
  list                             페어링 목록 / list paired PCs
  unpair <지문 앞부분>             페어링 삭제 / remove a PC
  info                             이름·지문·버전 / name, fingerprint, version
  ui-source <hub_ui.py|Main.qml>    내장 화면 출력 / print embedded UI source
  rollback                         직전 수신기·화면·배치로 복구 / restore previous receiver, UI, and layout
  update                           GitHub 새 버전 설치 / install a newer release
                                   예: '{\"kind\":\"set_volume\",\"level\":35}'";

fn config_dir() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("TOSSFRONT_HUB_HOME") {
        return Ok(PathBuf::from(d));
    }
    Ok(dirs::config_dir().context("설정 폴더 없음 / no config dir")?.join("tossfront-hub"))
}

type Io = Framed<UnixStream, LinesCodec>;

async fn open() -> Result<Io> {
    let path = local::default_socket_path();
    let sock = UnixStream::connect(&path).await.with_context(|| format!("수신기가 꺼져 있어요 / hub not running ({})", path.display()))?;
    Ok(Framed::new(sock, LinesCodec::new_with_max_length(toss_proto::MAX_FRAME)))
}

async fn request(io: &mut Io, op: Value, want: &str) -> Result<Value> {
    io.send(op.to_string()).await?;
    while let Some(line) = io.next().await {
        let v: Value = serde_json::from_str(&line?)?;
        let ev = v["event"].as_str().unwrap_or_default();
        if ev == want || ev == "error" {
            return Ok(v);
        }
    }
    bail!("수신기 연결 끊김 / hub closed")
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into())).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => {
            let listen = args.iter().position(|a| a == "--listen").and_then(|i| args.get(i + 1)).map(String::as_str);
            ui::install()?;
            let hub = Hub::start(&config_dir()?, listen).await?;
            tokio::spawn(tossfront_hub::update::watch(hub.clone()));
            let socket = local::default_socket_path();
            tokio::select! {
                r = local::serve(hub, &socket) => r?,
                _ = tokio::signal::ctrl_c() => {}
            }
        }
        Some("pair") => {
            let mut io = open().await?;
            let v = request(&mut io, json!({"op": "pair_open", "seconds": 120}), "pair_open").await?;
            println!("PC의 토스 커넥터에서 '새 기기 연결'을 눌러 주세요 / start pairing on the PC ({})", v["name"]);
            while let Some(line) = io.next().await {
                let v: Value = serde_json::from_str(&line?)?;
                match v["event"].as_str().unwrap_or_default() {
                    "pair_code" => {
                        print!("{} — 코드 {} 가 PC와 같나요? [y/N] ", v["name"].as_str().unwrap_or("PC"), v["code"].as_str().unwrap_or("?"));
                        std::io::stdout().flush()?;
                        let answer = tokio::task::spawn_blocking(|| {
                            let mut s = String::new();
                            std::io::stdin().read_line(&mut s).map(|_| s)
                        })
                        .await??;
                        let ok = matches!(answer.trim(), "y" | "Y" | "yes");
                        io.send(json!({"op": "pair_decide", "accept": ok}).to_string()).await?;
                    }
                    "pair_done" => {
                        println!("페어링 완료 / paired: {}", v["name"]);
                        return Ok(());
                    }
                    "pair_failed" => bail!("{}", v["reason"]),
                    _ => {}
                }
            }
        }
        Some("watch") => {
            let mut io = open().await?;
            while let Some(line) = io.next().await {
                println!("{}", line?);
            }
        }
        Some("send") if args.len() >= 2 => {
            let action: Value = serde_json::from_str(&args[1]).context("action JSON")?;
            let mut io = open().await?;
            let sent = request(&mut io, json!({"op": "command", "action": action}), "sent").await?;
            let Some(id) = sent["id"].as_u64() else { bail!("{}", sent["message"]) };
            while let Some(line) = io.next().await {
                let v: Value = serde_json::from_str(&line?)?;
                if v["event"] == "result" && v["id"].as_u64() == Some(id) {
                    println!("{v}");
                    return Ok(());
                }
            }
        }
        Some("list") => println!("{}", request(&mut open().await?, json!({"op": "list"}), "paired").await?),
        Some("unpair") if args.len() >= 2 => {
            println!("{}", request(&mut open().await?, json!({"op": "unpair", "fingerprint": args[1]}), "unpaired").await?)
        }
        Some("ui-source") => {
            let source = match args.get(1).map(String::as_str) {
                Some("hub_ui.py") => std::borrow::Cow::Owned(ui::adapter_source()),
                Some("Main.qml") => std::borrow::Cow::Borrowed(ui::LAUNCHER),
                _ => bail!("usage: tossfront-hub ui-source <hub_ui.py|Main.qml>"),
            };
            std::io::stdout().lock().write_all(source.as_bytes())?;
        }
        #[cfg(unix)]
        Some("rollback") => {
            let exe = std::env::current_exe()?.with_extension("");
            tossfront_hub::update::rollback(&config_dir()?, &exe)?;
            if args.get(1).map(String::as_str) != Some("--no-restart") {
                let pid = std::fs::read_to_string(dirs::home_dir().context("missing home")?.join(".local/state/tossfront-desktop/supervisor.pid"))?;
                let pid: u32 = pid.trim().parse()?;
                if pid <= 1 || !std::process::Command::new("/bin/kill").args(["-HUP", &pid.to_string()]).status()?.success() {
                    bail!("desktop group restart failed");
                }
            }
        }
        Some("update") => update().await?,
        Some("info") => println!("{}", request(&mut open().await?, json!({"op": "info"}), "info").await?),
        _ => println!("{HELP}"),
    }
    Ok(())
}

async fn update() -> Result<()> {
    use tossfront_hub::update;
    println!("지금 버전 / current: {}", update::CURRENT);
    match open().await {
        // 실행 중인 수신기가 받아서 스스로 재시작 / The running hub installs and restarts itself.
        Ok(mut io) => {
            let v = request(&mut io, json!({"op": "update_check"}), "update").await?;
            if v["event"] == "error" {
                bail!("{}", v["message"]);
            }
            if v["available"] != true {
                println!("이미 최신이에요 / already up to date");
                return Ok(());
            }
            println!("새 버전 / latest: {}", v["latest"]);
            io.send(json!({"op": "update_apply"}).to_string()).await?;
            while let Some(line) = io.next().await {
                let v: Value = serde_json::from_str(&line?)?;
                match v["event"].as_str().unwrap_or_default() {
                    "updating" => println!("설치 중… / installing…"),
                    "update_failed" => bail!("{}", v["reason"]),
                    _ => {}
                }
            }
            println!("수신기가 새 버전으로 다시 시작했어요 / hub restarted");
        }
        // 수신기가 꺼져 있으면 직접 교체 / Hub not running: replace the binary directly.
        Err(_) => {
            let dir = config_dir()?;
            let repo = std::fs::read_to_string(dir.join("hub.json"))
                .ok()
                .and_then(|s| serde_json::from_str::<tossfront_hub::HubConfig>(&s).ok())
                .unwrap_or_default()
                .update_repo;
            let rel = tokio::task::spawn_blocking({
                let dir = dir.clone();
                move || update::check(&repo, &dir)
            })
            .await??;
            let Some(rel) = rel else {
                println!("이미 최신이에요 / already up to date");
                return Ok(());
            };
            println!("{} 설치 중… / installing…", rel.version);
            let exe = tokio::task::spawn_blocking(move || update::install(&rel, &dir)).await??;
            println!("설치 완료 / installed: {}", exe.display());
        }
    }
    Ok(())
}
