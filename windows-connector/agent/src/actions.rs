//! 토스프론트가 보낸 명령 실행 / Executes hub commands.
use anyhow::{anyhow, bail, Context, Result};
use toss_proto::msg::{Action, MediaKey, VolumeStep};

use crate::config::{CommandEntry, HotkeyEntry};

pub fn execute(action: &Action, allowed: &[CommandEntry], hotkeys: &[HotkeyEntry]) -> Result<()> {
    match action {
        Action::MediaKey { key } => platform::media_key(*key),
        Action::Volume { step } => platform::volume(*step),
        Action::SetVolume { level } => crate::volume::set_level(*level),
        Action::SetMute { muted } => crate::volume::set_mute(*muted),
        Action::Run { name } => run(name, allowed),
        Action::Hotkey { name } => {
            let entry = hotkeys.iter().find(|entry| &entry.name == name).context("허용되지 않은 단축키 / hotkey not allowed")?;
            platform::hotkey(entry)
        }
        Action::Sleep => platform::sleep(),
        Action::Lock => platform::lock(),
        Action::Shutdown { minutes } => shutdown(*minutes),
        Action::CancelShutdown => cancel_shutdown(),
    }
}

/// 예약된 종료 시각(밀리초). 커넥터가 예약한 것만 안다.
/// Scheduled shutdown time (epoch ms); only shutdowns scheduled through the connector are known.
static SHUTDOWN_AT: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

pub fn shutdown_at() -> Option<u64> {
    let mut at = SHUTDOWN_AT.lock().unwrap();
    if at.is_some_and(|t| t + 60_000 < toss_proto::wire::now_ms()) {
        *at = None;
    }
    *at
}

fn shutdown(minutes: u16) -> Result<()> {
    if minutes > 24 * 60 {
        bail!("최대 24시간 / at most 24 hours");
    }
    // 이미 예약돼 있으면 먼저 취소(Windows는 중복 예약을 거부) / Cancel any existing schedule first.
    let _ = platform::cancel_shutdown();
    platform::shutdown(minutes as u32 * 60)?;
    *SHUTDOWN_AT.lock().unwrap() = Some(toss_proto::wire::now_ms() + minutes as u64 * 60_000);
    Ok(())
}

fn cancel_shutdown() -> Result<()> {
    let r = platform::cancel_shutdown();
    *SHUTDOWN_AT.lock().unwrap() = None;
    r
}

/// 허용 목록에 있는 이름만 실행. 토스프론트는 프로그램 경로를 보낼 수 없다.
/// Only allow-listed names run; the hub can never send a program path.
fn run(name: &str, allowed: &[CommandEntry]) -> Result<()> {
    let entry = allowed.iter().find(|c| c.name == name).ok_or_else(|| anyhow!("허용되지 않은 명령 / not allowed: {name}"))?;
    std::process::Command::new(&entry.program).args(&entry.args).spawn()?;
    Ok(())
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::Win32::Foundation::BOOLEAN;
    use windows::Win32::System::Power::SetSuspendState;
    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY,
        VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };

    fn input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    }

    fn send(inputs: &[INPUT]) -> Result<()> {
        let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            bail!("키 입력 실패 / SendInput failed");
        }
        Ok(())
    }

    fn tap(vk: VIRTUAL_KEY) -> Result<()> {
        send(&[input(vk, KEYBD_EVENT_FLAGS(0)), input(vk, KEYEVENTF_KEYUP)])
    }

    pub fn hotkey(entry: &HotkeyEntry) -> Result<()> {
        let (keys, inputs) = if let Some(text) = &entry.text {
            if !toss_proto::deck::valid_input_text(text) {
                bail!("잘못된 입력 텍스트");
            }
            let inputs: Vec<_> = text
                .encode_utf16()
                .flat_map(|scan| {
                    [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|flags| INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
                    })
                })
                .collect();
            (Vec::new(), inputs)
        } else {
            let keys = toss_proto::deck::shortcut_keys(&entry.shortcut).context("잘못된 단축키 / invalid hotkey")?;
            let mut inputs: Vec<_> = keys.iter().map(|&k| input(VIRTUAL_KEY(k), KEYBD_EVENT_FLAGS(0))).collect();
            inputs.extend(keys.iter().rev().map(|&k| input(VIRTUAL_KEY(k), KEYEVENTF_KEYUP)));
            (keys, inputs)
        };
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        if keys.iter().copied().chain([0x10, 0x11, 0x12, 0x5B, 0x5C]).any(|k| unsafe { GetAsyncKeyState(i32::from(k)) } < 0) {
            bail!("키보드의 키를 먼저 놓아 주세요 / release held keys first");
        }
        let foreground = crate::foreground::current().context("활성 창 없음 / no foreground window")?;
        if (!entry.program.is_empty() && !foreground.program.eq_ignore_ascii_case(&entry.program))
            || unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize != foreground.window
        {
            bail!("지정한 앱이 활성 창이 아닙니다 / target app is not foreground");
        }
        send(&inputs)
    }

    pub fn media_key(key: MediaKey) -> Result<()> {
        tap(match key {
            MediaKey::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaKey::Next => VK_MEDIA_NEXT_TRACK,
            MediaKey::Previous => VK_MEDIA_PREV_TRACK,
            MediaKey::Stop => VK_MEDIA_STOP,
        })
    }

    pub fn volume(step: VolumeStep) -> Result<()> {
        tap(match step {
            VolumeStep::Up => VK_VOLUME_UP,
            VolumeStep::Down => VK_VOLUME_DOWN,
            VolumeStep::Mute => VK_VOLUME_MUTE,
        })
    }

    pub fn sleep() -> Result<()> {
        let ok = unsafe { SetSuspendState(BOOLEAN(0), BOOLEAN(0), BOOLEAN(0)) };
        if !ok.as_bool() {
            bail!("절전 실패 / suspend failed");
        }
        Ok(())
    }

    pub fn lock() -> Result<()> {
        unsafe { LockWorkStation()? };
        Ok(())
    }

    fn shutdown_exe(args: &[&str]) -> Result<std::process::ExitStatus> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Ok(std::process::Command::new("shutdown").args(args).creation_flags(CREATE_NO_WINDOW).status()?)
    }

    /// Windows 기본 종료 명령(관리자 권한 불필요) / Built-in shutdown.exe; no admin rights needed.
    pub fn shutdown(seconds: u32) -> Result<()> {
        let secs = seconds.to_string();
        let st = shutdown_exe(&["/s", "/t", &secs, "/c", "토스프론트에서 예약한 종료 / Shutdown requested from Tossfront"])?;
        if !st.success() {
            bail!("종료 예약 실패 / shutdown failed ({st})");
        }
        Ok(())
    }

    pub fn cancel_shutdown() -> Result<()> {
        // 예약이 없으면 1116 / exits 1116 when nothing is scheduled
        let st = shutdown_exe(&["/a"])?;
        if !st.success() && st.code() != Some(1116) {
            bail!("종료 취소 실패 / cancel failed ({st})");
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn hotkey(_: &HotkeyEntry) -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn media_key(_: MediaKey) -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn volume(_: VolumeStep) -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn sleep() -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn lock() -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn shutdown(_: u32) -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
    pub fn cancel_shutdown() -> Result<()> {
        bail!("Windows 전용 / Windows only")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_hotkey_is_rejected_before_platform_input() {
        let err = execute(&Action::Hotkey { name: "unknown".into() }, &[], &[]).unwrap_err();
        assert!(err.to_string().contains("hotkey not allowed"));
    }

    #[test]
    fn unknown_command_is_rejected() {
        let err = execute(&Action::Run { name: "rm".into() }, &[], &[]).unwrap_err();
        assert!(err.to_string().contains("not allowed"));
    }
}
