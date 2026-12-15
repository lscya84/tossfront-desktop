//! 덱 편집기 창과 명령 / Deck editor window and commands.
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use toss_agent::{config::MinimapCrop, CommandEntry};
use toss_proto::deck::{DeckLayout, HaEntity, HubReply, HubRequest, KeyAction};
use toss_proto::msg::Action;

use crate::AppState;

#[tauri::command]
pub async fn configure_fps_permission() -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let status = tokio::task::spawn_blocking(|| {
            let system_root = std::env::var_os("SystemRoot").ok_or_else(|| std::io::Error::other("SystemRoot missing"))?;
            let powershell = std::path::PathBuf::from(system_root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
            std::process::Command::new(powershell)
                .args(["-NoProfile", "-NonInteractive", "-Command", include_str!("fps-permission.ps1")])
                .creation_flags(0x0800_0000)
                .status()
        })
        .await
        .map_err(|_| "FPS 권한 설정을 끝내지 못했어요".to_owned())?
        .map_err(|_| "Windows 권한 설정을 열지 못했어요".to_owned())?;
        match status.code() {
            Some(0) => Ok(()),
            Some(2) => Err("Windows 관리자 승인이 취소됐어요".into()),
            _ => Err("FPS 권한을 설정하지 못했어요. PC 관리자에게 확인해 주세요".into()),
        }
    }
    #[cfg(not(windows))]
    Err("FPS 권한 설정은 Windows에서만 지원해요".into())
}

/// 덱 버튼 실행 허용 항목 이름의 접두사 / Prefix of allow-list names owned by deck keys.
const KEY_PREFIX: &str = "k-";

/// 풀 앱 창으로 연다. 이미 열려 있으면 앞으로 / Opens as a full window or brings it to front.
pub fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("editor.html".into()))
        .title("토스 커넥터")
        .inner_size(crate::WIN_W, crate::WIN_H)
        .min_inner_size(960.0, 640.0)
        .drag_and_drop(false)
        .center()
        .build();
    if let Err(e) = built {
        tracing::error!("편집기 창 실패 / editor window failed: {e}");
    }
}

#[derive(Serialize)]
pub struct DeckData {
    layout: DeckLayout,
    images: Vec<String>,
    commands: Vec<CommandEntry>,
    presentmon_path: Option<std::path::PathBuf>,
    minimap_fps: u8,
    minimap_crop: Option<MinimapCrop>,
}

#[tauri::command]
pub async fn deck_processes() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(toss_agent::running_programs).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn deck_load(state: State<'_, AppState>) -> Result<DeckData, String> {
    match state.agent.request(HubRequest::GetDeck).await.map_err(|e| e.to_string())? {
        HubReply::Deck { layout, images } => {
            let cfg = state.agent.config().load();
            Ok(DeckData {
                layout,
                images,
                commands: cfg.commands,
                presentmon_path: cfg.presentmon_path,
                minimap_fps: cfg.minimap_fps,
                minimap_crop: cfg.minimap_crop,
            })
        }
        other => Err(format!("예상 못한 응답 / unexpected: {other:?}")),
    }
}

#[tauri::command]
pub async fn deck_image(state: State<'_, AppState>, sha: String) -> Result<String, String> {
    match state.agent.request(HubRequest::GetImage { sha }).await.map_err(|e| e.to_string())? {
        HubReply::Image { data, .. } => Ok(data),
        other => Err(format!("예상 못한 응답 / unexpected: {other:?}")),
    }
}

#[derive(Deserialize)]
pub struct ImageIn {
    sha: String,
    data: String,
}

#[derive(Deserialize)]
pub struct ProgramIn {
    key: String,
    label: String,
    program: String,
    #[serde(default)]
    args: Vec<String>,
}

/// 없는 이미지 올리기 → 배치 저장 → 실행 허용 목록 맞추기
/// Upload missing images → save layout → sync the allow-list.
#[tauri::command]
pub async fn deck_save(
    state: State<'_, AppState>,
    layout: DeckLayout,
    images: Vec<ImageIn>,
    programs: Vec<ProgramIn>,
    presentmon_path: Option<String>,
    minimap_fps: Option<u8>,
    minimap_crop: Option<MinimapCrop>,
) -> Result<(), String> {
    if minimap_crop.is_some_and(|crop| !crop.valid()) {
        return Err("미니맵 좌표와 크기를 확인해 주세요".into());
    }
    if minimap_fps.is_some_and(|fps| !(1..=60).contains(&fps)) {
        return Err("미니맵 프레임에 1~60 사이 정수를 입력해 주세요".into());
    }
    if state.agent.status().borrow().hub_deck_schema.is_some_and(|schema| layout.version > schema) {
        return Err("2호기 수신기를 업데이트해 주세요".into());
    }
    layout.validate()?;
    let web_commands = layout
        .pages
        .iter()
        .flat_map(|p| &p.keys)
        .filter_map(|k| match &k.action {
            KeyAction::Web { url } => Some((k, url)),
            _ => None,
        })
        .map(|(k, url)| {
            if !k.id.starts_with(KEY_PREFIX) {
                return Err("잘못된 웹 버튼 ID".into());
            }
            let url = web_url(url)?;
            let windows = std::env::var_os("SystemRoot").ok_or("Windows 경로를 확인할 수 없습니다")?;
            Ok(CommandEntry {
                name: k.id.clone(),
                label: Some(k.label.clone()),
                program: std::path::PathBuf::from(windows).join("explorer.exe").to_string_lossy().into_owned(),
                args: vec![url.to_string()],
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    // 설정 화면으로 옮겨서 값이 올 때만 바꾼다 / Moved to settings; only change it when sent.
    let presentmon_path = presentmon_path.as_deref().map(parse_presentmon).transpose()?;
    // PC 실행 버튼은 자기 id만 실행할 수 있다 / A PC run key may only run its own id.
    for k in layout.pages.iter().flat_map(|p| p.keys.iter()) {
        if let KeyAction::Pc { action: Action::Run { name } } = &k.action {
            if name != &k.id || !k.id.starts_with(KEY_PREFIX) {
                return Err("버튼 실행 이름 오류 / bad run target".into());
            }
            if !programs.iter().any(|p| p.key == k.id && !p.program.trim().is_empty()) {
                return Err(format!("'{}' 버튼의 프로그램을 골라 주세요", k.label));
            }
        }
    }
    let have = match state.agent.request(HubRequest::GetDeck).await.map_err(|e| e.to_string())? {
        HubReply::Deck { images, .. } => images,
        _ => Vec::new(),
    };
    let needed = layout.images();
    for img in images.into_iter().filter(|i| needed.contains(&i.sha) && !have.contains(&i.sha)) {
        state.agent.request(HubRequest::PutImage { sha: img.sha, data: img.data }).await.map_err(|e| e.to_string())?;
    }
    state.agent.request(HubRequest::PutDeck { layout: layout.clone() }).await.map_err(|e| e.to_string())?;

    let run_keys: Vec<&str> = layout
        .pages
        .iter()
        .flat_map(|p| p.keys.iter())
        .filter(|k| matches!(k.action, KeyAction::Pc { action: Action::Run { .. } }))
        .map(|k| k.id.as_str())
        .collect();
    state
        .agent
        .config()
        .update(|c| {
            if let Some(path) = presentmon_path {
                c.presentmon_path = path;
            }
            if let Some(fps) = minimap_fps {
                c.minimap_fps = fps;
            }
            c.minimap_crop = minimap_crop;
            c.wow_minimap = layout.pages.iter().any(|p| {
                p.program.as_deref().is_some_and(|exe| exe.eq_ignore_ascii_case("Wow.exe"))
                    && p.keys.iter().any(|k| matches!(k.action, KeyAction::Metric { metric: toss_proto::deck::MetricKind::Minimap }))
            });
            c.profile_programs = layout.pages.iter().filter_map(|page| page.program.clone()).collect();
            c.hotkeys = layout
                .pages
                .iter()
                .flat_map(|page| {
                    page.keys.iter().filter_map(|key| {
                        let (shortcut, text) = match &key.action {
                            KeyAction::Hotkey { shortcut } => (shortcut.clone(), None),
                            KeyAction::TextInput { text } => (String::new(), Some(text.clone())),
                            _ => return None,
                        };
                        Some(toss_agent::config::HotkeyEntry {
                            name: key.id.clone(),
                            program: page.program.clone().unwrap_or_default(),
                            shortcut,
                            text,
                        })
                    })
                })
                .collect();
            c.commands.retain(|e| !e.name.starts_with(KEY_PREFIX));
            c.commands.extend(web_commands);
            for p in programs.iter().filter(|p| run_keys.contains(&p.key.as_str())) {
                c.commands.push(CommandEntry {
                    name: p.key.clone(),
                    label: Some(p.label.clone()),
                    program: p.program.trim().trim_matches('"').to_string(),
                    args: p.args.clone(),
                });
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 빈 값은 사용 안 함, 아니면 절대 경로의 .exe / Empty disables, otherwise an absolute .exe path.
fn parse_presentmon(path: &str) -> Result<Option<std::path::PathBuf>, String> {
    let path = std::path::PathBuf::from(path.trim().trim_matches('"'));
    if path.as_os_str().is_empty() {
        return Ok(None);
    }
    if !path.is_absolute() || !path.is_file() || !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return Err("PresentMon 실행 파일(.exe)의 전체 경로를 지정해 주세요".into());
    }
    Ok(Some(path))
}

/// 설정 화면의 FPS 측정 프로그램 경로 저장 / Save the PresentMon path from settings.
#[tauri::command]
pub fn save_presentmon(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let path = parse_presentmon(&path)?;
    state.agent.config().update(|c| c.presentmon_path = path).map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ha_status(state: State<'_, AppState>) -> Result<HubReply, String> {
    state.agent.request(HubRequest::HaStatus).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ha_config(state: State<'_, AppState>, url: String, token: Option<String>) -> Result<HubReply, String> {
    let token = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    state.agent.request(HubRequest::HaConfig { url, token }).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ha_entities(state: State<'_, AppState>) -> Result<Vec<HaEntity>, String> {
    match state.agent.request(HubRequest::HaEntities).await.map_err(|e| e.to_string())? {
        HubReply::HaEntities { items } => Ok(items),
        other => Err(format!("예상 못한 응답 / unexpected: {other:?}")),
    }
}

/// 실행할 프로그램 고르기 / Pick a program to run.
#[tauri::command]
pub async fn pick_program(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title("실행할 프로그램").add_filter("프로그램", &["exe", "lnk", "bat", "cmd", "url"]).blocking_pick_file()
    })
    .await
    .ok()
    .flatten()
    .map(|p| p.to_string())
}

#[tauri::command]
pub async fn exe_icon(path: String) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let path = std::path::PathBuf::from(path);
        if !path.is_absolute() || !path.is_file() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
            return Err("실행 파일(.exe)을 선택해 주세요".into());
        }
        tauri::async_runtime::spawn_blocking(move || {
            let output = std::process::Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TossIcon {
  [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
  public static extern uint PrivateExtractIconsW(string file, int index, int width, int height, IntPtr[] icons, uint[] ids, uint count, uint flags);
  [DllImport("user32.dll")]
  [return: MarshalAs(UnmanagedType.Bool)]
  public static extern bool DestroyIcon(IntPtr icon);
}
'@
$handles = [IntPtr[]]::new(1)
$ids = [uint32[]]::new(1)
$icon = $null
$ownsIcon = $false
try {
  foreach ($size in @(256,128,64,48,32)) {
    $count = [TossIcon]::PrivateExtractIconsW($env:TOSSFRONT_ICON_PATH, 0, $size, $size, $handles, $ids, 1, 0)
    if ($count -eq 1 -and $handles[0] -ne [IntPtr]::Zero) {
      $icon = [System.Drawing.Icon]::FromHandle($handles[0])
      $ownsIcon = $true
      break
    }
    if ($handles[0] -ne [IntPtr]::Zero) {
      [void][TossIcon]::DestroyIcon($handles[0])
      $handles[0] = [IntPtr]::Zero
    }
  }
  if ($null -eq $icon) { $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($env:TOSSFRONT_ICON_PATH) }
  if ($null -eq $icon) { throw 'No executable icon' }
  $bitmap = $icon.ToBitmap()
  $stream = [System.IO.MemoryStream]::new()
  try {
    $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    [Convert]::ToBase64String($stream.ToArray())
  } finally { $stream.Dispose(); $bitmap.Dispose() }
} finally {
  if ($null -ne $icon) { $icon.Dispose() }
  if ($ownsIcon) { [void][TossIcon]::DestroyIcon($handles[0]) }
}

"#,
                ])
                .env("TOSSFRONT_ICON_PATH", path)
                .creation_flags(0x08000000)
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() || output.stdout.len() > 512 * 1024 {
                return Err("실행 파일에서 아이콘을 가져오지 못했어요".into());
            }
            let value = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
            Ok(value.trim().to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("실행 파일 아이콘 가져오기는 Windows에서 사용할 수 있어요".into())
    }
}

#[tauri::command]
pub fn validate_deck_backup(layout: DeckLayout, state: State<'_, AppState>) -> Result<(), String> {
    layout.validate()?;
    if state.agent.status().borrow().hub_deck_schema.is_some_and(|schema| layout.version > schema) {
        return Err("2호기 수신기를 업데이트해 주세요".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn render_deck_preview(page: toss_proto::deck::DeckPage, state: State<'_, AppState>) -> Result<String, String> {
    match state.agent.request(HubRequest::RenderPreview { page }).await.map_err(|e| e.to_string())? {
        HubReply::Preview { png } => Ok(png),
        _ => Err("2호기가 QML 미리보기를 지원하지 않습니다".into()),
    }
}

#[tauri::command]
pub async fn configure_immich(url: String, api_key: String, album: String, state: State<'_, AppState>) -> Result<(), String> {
    match state.agent.request(HubRequest::ImmichConfig { url, api_key, album }).await.map_err(|e| e.to_string())? {
        HubReply::Ok => Ok(()),
        _ => Err("Immich 설정을 저장하지 못했습니다".into()),
    }
}

fn web_url(value: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(value.trim()).map_err(|_| "웹 주소를 확인해 주세요".to_string())?;
    if !matches!(url.scheme(), "https" | "http") || !url.has_host() || !url.username().is_empty() || url.password().is_some() || value.len() > 2048 {
        return Err("HTTP 또는 HTTPS 웹 주소만 사용할 수 있습니다".into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn fetch_web_icon(address: String, icon_address: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        use std::io::Read;
        let site = web_url(&address)?;
        let icon = match icon_address.filter(|s| !s.trim().is_empty()) {
            Some(s) => web_url(&s)?,
            None => site.join("/favicon.ico").map_err(|e| e.to_string())?,
        };
        let response = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(std::time::Duration::from_secs(6))
            .build()
            .get(icon.as_str())
            .call()
            .map_err(|_| "아이콘을 불러오지 못했습니다. 아이콘 URL을 직접 지정해 주세요".to_string())?;
        let mut bytes = Vec::new();
        response.into_reader().take(1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() > 1024 * 1024 {
            return Err("아이콘 크기가 올바르지 않습니다".into());
        }
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}
