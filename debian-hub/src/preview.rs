use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::process::{Command, Stdio};
use toss_proto::deck::{DeckLayout, DeckPage, HubReply};

static RENDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn render(page: DeckPage) -> Result<HubReply> {
    let _guard = RENDER.try_lock().map_err(|_| anyhow::anyhow!("미리보기 렌더링 중입니다"))?;
    let manual = page.id.starts_with("page-");
    let home = page.id == "home";
    let layout = DeckLayout { pages: vec![page.clone()], ..DeckLayout::default() };
    layout.validate().map_err(anyhow::Error::msg)?;
    let request = Command::new("curl").args(["-fsS", "--max-time", "2", "-H", "X-Toss-Launcher: hub-ui", "http://127.0.0.1:47821/state"]).output()?;
    if !request.status.success() {
        bail!("2호기의 화면 상태를 읽을 수 없습니다");
    }
    let mut state: Value = serde_json::from_slice(&request.stdout)?;
    state["layout"] = serde_json::to_value(layout)?;
    state["layout_saved"] = json!(true);
    let page_json = if home || manual { "null".to_string() } else { serde_json::to_string(&serde_json::to_string(&page)?)? };
    let select = if home {
        1
    } else if manual {
        2
    } else {
        0
    };
    let state_json = serde_json::to_string(&serde_json::to_string(&state)?)?;
    let injected = format!(
        r#"    Component.onCompleted: {{
        root.hub = JSON.parse({state_json})
        root.hubReady = true
        root.homePage = {select}
        if ({page_json} !== null) root.previewDeckPage = JSON.parse({page_json})
    }}
    Timer {{
        interval: 900; running: true
        onTriggered: root.contentItem.grabToImage(result => {{
            result.saveToFile("preview.png")
            Qt.quit()
        }})
    }}
"#
    );
    let source =
        include_str!("../../Main.qml").replacen("    property bool previewMode: false", &format!("{injected}    property bool previewMode: true"), 1);
    let tmp = tempfile::tempdir()?;
    crate::ui::write_weather_assets(tmp.path())?;
    std::fs::write(tmp.path().join("Main.qml"), source)?;
    let status = Command::new("timeout")
        .args(["6", "/usr/lib/qt6/bin/qmlscene", "Main.qml"])
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("QT_QUICK_BACKEND", "software")
        .env("QV4_FORCE_INTERPRETER", "1")
        .current_dir(tmp.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        bail!("2호기에서 QML 미리보기를 렌더링하지 못했습니다");
    }
    let data = std::fs::read(tmp.path().join("preview.png")).context("QML 미리보기 이미지 없음")?;
    if data.len() > 370 * 1024 {
        bail!("미리보기 이미지가 전송 한도를 넘었습니다");
    }
    Ok(HubReply::Preview { png: STANDARD.encode(data) })
}
