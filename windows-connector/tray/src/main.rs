//! 토스 커넥터 트레이 앱. 콘솔 창 없이 트레이에서만 동작한다.
//! Toss connector tray app; runs from the tray with no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod editor;
mod update;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::oneshot;
use toss_agent::{Agent, CommandEntry, LinkState, PairEvent, Paths, Status, Tone};

const WIN_W: f64 = 280.0;
const WIN_H: f64 = 440.0;

struct AppState {
    agent: Agent,
    paused: AtomicBool,
    pair_confirm: Mutex<Option<oneshot::Sender<bool>>>,
    status_item: MenuItem<Wry>,
    pause_item: MenuItem<Wry>,
    update_item: MenuItem<Wry>,
    /// 찾은 새 버전 / Newer release found, if any.
    update: Mutex<Option<update::Release>>,
    /// 트레이를 눌러 창이 닫힌 직후 다시 열리지 않게 / Avoid reopening right after a tray click closed it.
    last_closed: Mutex<Option<Instant>>,
}

#[derive(Serialize)]
struct View {
    status: Status,
    device_name: String,
    fingerprint: String,
    version: &'static str,
    autostart: bool,
    paused: bool,
    metrics_ms: u64,
    commands: Vec<CommandEntry>,
    /// 새 버전 번호 / Newer version, if any.
    update: Option<String>,
}

#[derive(Deserialize)]
struct SettingsIn {
    device_name: String,
    autostart: bool,
    metrics_ms: u64,
}

#[tauri::command]
fn get_view(app: AppHandle, state: State<'_, AppState>) -> View {
    let cfg = state.agent.config().load();
    let fp = state.agent.fingerprint();
    let status = state.agent.status().borrow().clone();
    View {
        status,
        device_name: cfg.device_name,
        fingerprint: fp.chars().take(8).collect(),
        version: toss_agent::VERSION,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        paused: state.paused.load(Ordering::Relaxed),
        metrics_ms: cfg.metrics_ms,
        commands: cfg.commands,
        update: state.update.lock().unwrap().as_ref().map(|r| r.version.clone()),
    }
}

#[tauri::command]
fn pair_start(app: AppHandle, state: State<'_, AppState>, addr: String) -> Result<(), String> {
    let addr = addr.trim().to_string();
    if addr.is_empty() {
        return Err("주소를 입력해 주세요".into());
    }
    let toss_agent::Pairing { mut events, confirm } = state.agent.pair(&addr);
    if let Some(old) = state.pair_confirm.lock().unwrap().replace(confirm) {
        let _ = old.send(false);
    }
    tauri::async_runtime::spawn(async move {
        while let Some(ev) = events.recv().await {
            let end = matches!(ev, PairEvent::Done { .. } | PairEvent::Failed { .. });
            let _ = app.emit("pair", &ev);
            if end {
                break;
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn pair_confirm(state: State<'_, AppState>, accept: bool) {
    if let Some(c) = state.pair_confirm.lock().unwrap().take() {
        let _ = c.send(accept);
    }
}

#[tauri::command]
fn unpair(state: State<'_, AppState>) -> Result<(), String> {
    state.agent.unpair().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_paused(state: State<'_, AppState>, paused: bool) {
    apply_pause(&state, paused);
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: SettingsIn) -> Result<(), String> {
    let launcher = app.autolaunch();
    let r = if settings.autostart { launcher.enable() } else { launcher.disable() };
    r.map_err(|e| e.to_string())?;
    let name = settings.device_name.trim().to_string();
    state
        .agent
        .config()
        .update(|c| {
            if !name.is_empty() {
                c.device_name = name;
            }
            c.metrics_ms = settings.metrics_ms;
        })
        .map_err(|e| e.to_string())?;
    state.agent.reload();
    Ok(())
}

#[tauri::command]
fn set_commands(state: State<'_, AppState>, commands: Vec<CommandEntry>) -> Result<(), String> {
    let mut clean: Vec<CommandEntry> = Vec::new();
    for c in commands {
        let name = c.name.trim().to_string();
        let program = c.program.trim().trim_matches('"').to_string();
        if name.is_empty() || program.is_empty() || clean.iter().any(|x| x.name == name) {
            continue;
        }
        clean.push(CommandEntry { name, label: c.label, program, args: c.args });
    }
    state.agent.config().update(|c| c.commands = clean).map_err(|e| e.to_string())?;
    state.agent.reload();
    Ok(())
}

/// 지금 확인. 새 버전 번호를 돌려준다 / Check now; returns the newer version, if any.
#[tauri::command]
async fn update_check(app: AppHandle) -> Result<Option<String>, String> {
    check_update(&app, false).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_install(app: AppHandle) -> Result<(), String> {
    install_update(&app).await.map_err(|e| e.to_string())
}

async fn check_update(app: &AppHandle, notify: bool) -> anyhow::Result<Option<String>> {
    let found = tauri::async_runtime::spawn_blocking(update::check).await??;
    let state = app.state::<AppState>();
    let version = found.as_ref().map(|r| r.version.clone());
    let previous = state.update.lock().unwrap().as_ref().map(|r| r.version.clone());
    *state.update.lock().unwrap() = found;
    match &version {
        Some(v) => {
            let _ = state.update_item.set_text(format!("업데이트 설치 ({v})"));
            if notify && previous.as_deref() != Some(v.as_str()) {
                let _ = app.notification().builder().title("토스 커넥터").body(format!("새 버전 {v}이 있어요")).show();
            }
        }
        None => {
            let _ = state.update_item.set_text("업데이트 확인");
        }
    }
    let _ = app.emit("update_available", &version);
    Ok(version)
}

/// 받아서 확인 → 설치 창 실행 → 앱 종료(설치 후 다시 켜짐)
/// Download and verify → start installer → exit (it relaunches after install).
async fn install_update(app: &AppHandle) -> anyhow::Result<()> {
    let rel = { app.state::<AppState>().update.lock().unwrap().clone() };
    let rel = match rel {
        Some(r) => r,
        None => match tauri::async_runtime::spawn_blocking(update::check).await?? {
            Some(r) => r,
            None => anyhow::bail!("이미 최신 버전이에요"),
        },
    };
    let _ = app.emit("update_progress", "downloading");
    let msi = tauri::async_runtime::spawn_blocking(move || update::download(&rel)).await??;
    update::launch_installer(&msi)?;
    tracing::info!("업데이트 설치 시작, 종료 / installer started, exiting");
    app.state::<AppState>().agent.shutdown();
    app.exit(0);
    Ok(())
}

/// 시작 30초 뒤, 이후 6시간마다 확인 / Check 30 s after start, then every 6 h.
fn watch_updates(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            if let Err(e) = check_update(&app, true).await {
                tracing::info!("업데이트 확인 실패 / update check failed: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

#[tauri::command]
async fn close_window(app: AppHandle) {
    close_main(&app);
}

fn apply_pause(state: &AppState, paused: bool) {
    state.paused.store(paused, Ordering::Relaxed);
    state.agent.set_paused(paused);
    let _ = state.pause_item.set_text(if paused { "다시 시작" } else { "잠시 멈춤" });
}

fn close_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        *app.state::<AppState>().last_closed.lock().unwrap() = Some(Instant::now());
        // 숨기지 않고 없애서 메모리를 돌려준다 / Destroy rather than hide to free WebView memory.
        let _ = w.destroy();
    }
}

fn toggle_main(app: &AppHandle, anchor: Option<PhysicalPosition<f64>>) {
    if app.get_webview_window("main").is_some() {
        close_main(app);
        return;
    }
    let recently = app.state::<AppState>().last_closed.lock().unwrap().map(|t| t.elapsed() < Duration::from_millis(300)).unwrap_or(false);
    if recently && anchor.is_some() {
        return;
    }
    open_main(app, anchor);
}

fn open_main(app: &AppHandle, anchor: Option<PhysicalPosition<f64>>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("토스 커넥터")
        .inner_size(WIN_W, WIN_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .build();
    let w = match built {
        Ok(w) => w,
        Err(e) => {
            tracing::error!("창 만들기 실패 / window build failed: {e}");
            return;
        }
    };

    let scale = w.scale_factor().unwrap_or(1.0);
    let (ww, wh, gap) = (WIN_W * scale, WIN_H * scale, 12.0 * scale);
    if let Ok(Some(m)) = w.current_monitor() {
        let (mx, my) = (m.position().x as f64, m.position().y as f64);
        let (mw, mh) = (m.size().width as f64, m.size().height as f64);
        let (mut x, mut y) = match anchor {
            Some(p) => (p.x - ww / 2.0, p.y - wh - gap),
            None => (mx + mw - ww - gap, my + mh - wh - gap * 5.0),
        };
        if let Some(p) = anchor {
            if y < my {
                y = p.y + gap;
            }
        }
        x = x.clamp(mx + gap, mx + mw - ww - gap);
        y = y.clamp(my + gap, my + mh - wh - gap);
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    // 트레이 클릭 직후 포커스가 작업표시줄로 돌아가며 생기는 blur는 무시
    // Ignore the blur Windows sends right after a tray click hands focus back to the taskbar.
    let opened = Instant::now();
    let handle = app.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e {
            if opened.elapsed() > Duration::from_millis(600) {
                close_main(&handle);
            }
        }
    });
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    tracing::info!("상태 창 열림 / window opened");
}

fn tray_image(tone: Tone) -> Image<'static> {
    match tone {
        Tone::Connected => tauri::include_image!("icons/tray-connected.png"),
        Tone::Idle => tauri::include_image!("icons/tray-idle.png"),
        Tone::Error => tauri::include_image!("icons/tray-error.png"),
    }
}

fn status_line(s: &Status) -> String {
    let hub = s.hub_name.clone().unwrap_or_else(|| "토스프론트".into());
    match s.state {
        LinkState::Unpaired => "연결된 기기 없음".into(),
        LinkState::Connecting => format!("{hub} 연결 중"),
        LinkState::Connected => format!("연결됨 · {hub}"),
        LinkState::Disconnected => format!("연결 끊김 · {hub}"),
        LinkState::Paused => "잠시 멈춤".into(),
    }
}

/// 상태가 바뀌면 트레이·창 갱신, 실제 연결/끊김 전환에만 알림
/// Update tray and window on change; notify only on real connect/disconnect transitions.
fn watch_status(app: AppHandle) {
    let mut rx = app.state::<AppState>().agent.status();
    tauri::async_runtime::spawn(async move {
        let mut was_connected = false;
        let mut last_tone: Option<Tone> = None;
        let mut last_line = String::new();
        while rx.changed().await.is_ok() {
            let s = rx.borrow_and_update().clone();
            let state = app.state::<AppState>();
            let line = status_line(&s);
            if line != last_line {
                let _ = state.status_item.set_text(&line);
                if let Some(tray) = app.tray_by_id("main") {
                    let _ = tray.set_tooltip(Some(format!("토스 커넥터 · {line}")));
                }
                last_line = line;
            }
            let tone = s.tone();
            if last_tone != Some(tone) {
                if let Some(tray) = app.tray_by_id("main") {
                    let _ = tray.set_icon(Some(tray_image(tone)));
                }
                last_tone = Some(tone);
            }
            let connected = s.state == LinkState::Connected;
            if connected != was_connected {
                let hub = s.hub_name.clone().unwrap_or_else(|| "토스프론트".into());
                let body = if connected { format!("{hub}에 연결됐어요") } else { format!("{hub}와 연결이 끊겼어요") };
                if s.state != LinkState::Paused {
                    let _ = app.notification().builder().title("토스 커넥터").body(body).show();
                }
                was_connected = connected;
            }
            let _ = app.emit("status", &s);
        }
    });
}

fn init_logging(paths: &Paths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(&paths.log_dir).ok()?;
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("connector")
        .filename_suffix("log")
        .max_log_files(5)
        .build(&paths.log_dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .with_ansi(false)
        .with_writer(writer)
        .init();
    Some(guard)
}

fn main() {
    let paths = Paths::default_for_user().expect("설정 폴더 / config dir");
    let _log_guard = init_logging(&paths);
    // 갑자기 꺼지면 이유를 crash.log 에 남긴다 / Record the reason for any crash in crash.log.
    let crash_file = paths.log_dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let msg = format!("{:?} {info}\n", std::time::SystemTime::now());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&crash_file) {
            let _ = f.write_all(msg.as_bytes());
        }
    }));
    let log_dir = paths.log_dir.clone();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_main(app, None)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--autostart"])))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_view,
            pair_start,
            pair_confirm,
            unpair,
            set_paused,
            save_settings,
            set_commands,
            close_window,
            update_check,
            update_install,
            editor::open_editor,
            editor::deck_load,
            editor::deck_processes,
            editor::deck_image,
            editor::deck_save,
            editor::ha_status,
            editor::ha_config,
            editor::ha_entities,
            editor::pick_program
        ])
        .setup(move |app| {
            let agent = tauri::async_runtime::block_on(async { Agent::start(paths) })?;

            let status_item = MenuItem::with_id(app, "status", "대기 중", false, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "열기", true, None::<&str>)?;
            let pause_item = MenuItem::with_id(app, "pause", "잠시 멈춤", true, None::<&str>)?;
            let logs = MenuItem::with_id(app, "logs", "로그 폴더 열기", true, None::<&str>)?;
            let update_item = MenuItem::with_id(app, "update", "업데이트 확인", true, None::<&str>)?;
            let edit = MenuItem::with_id(app, "edit", "덱 편집", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&status_item, &sep1, &open, &edit, &pause_item, &logs, &update_item, &sep2, &quit])?;

            app.manage(AppState {
                agent,
                paused: AtomicBool::new(false),
                pair_confirm: Mutex::new(None),
                status_item,
                pause_item,
                last_closed: Mutex::new(None),
                update_item,
                update: Mutex::new(None),
            });

            let log_dir = log_dir.clone();
            TrayIconBuilder::with_id("main")
                .icon(tray_image(Tone::Idle))
                .tooltip("토스 커넥터")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "open" => open_main(app, None),
                    "edit" => editor::open(app),
                    "pause" => {
                        let state = app.state::<AppState>();
                        let next = !state.paused.load(Ordering::Relaxed);
                        apply_pause(&state, next);
                    }
                    "update" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let has = app.state::<AppState>().update.lock().unwrap().is_some();
                            let result = if has {
                                install_update(&app).await
                            } else {
                                check_update(&app, false).await.map(|v| {
                                    if v.is_none() {
                                        let _ = app.notification().builder().title("토스 커넥터").body("최신 버전이에요").show();
                                    }
                                })
                            };
                            if let Err(e) = result {
                                let _ = app.notification().builder().title("토스 커넥터").body(format!("업데이트 실패: {e}")).show();
                            }
                        });
                    }
                    "logs" => {
                        let _ = std::process::Command::new("explorer").arg(&log_dir).spawn();
                    }
                    "quit" => {
                        app.state::<AppState>().agent.shutdown();
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, position, .. } = event {
                        toggle_main(tray.app_handle(), Some(position));
                    }
                })
                .build(app)?;

            watch_status(app.handle().clone());
            watch_updates(app.handle().clone());
            // 직접 실행하면 창을 바로 보여준다(로그인 자동 시작 때는 트레이만)
            // Show the window on manual launch; stay in the tray on login autostart.
            if !std::env::args().any(|a| a == "--autostart") {
                open_main(app.handle(), None);
            }
            tracing::info!("토스 커넥터 시작 / started {}", toss_agent::VERSION);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("토스 커넥터 시작 실패 / failed to start");

    app.run(|_app, event| {
        // 창이 없어도 트레이에 남는다 / Keep running in the tray with no windows.
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}
