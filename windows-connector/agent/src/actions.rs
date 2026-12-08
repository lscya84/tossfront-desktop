//! 토스프론트가 보낸 명령 실행 / Executes hub commands.
use anyhow::{anyhow, bail, Result};
use toss_proto::msg::{Action, MediaKey, VolumeStep};

use crate::config::CommandEntry;

pub fn execute(action: &Action, allowed: &[CommandEntry]) -> Result<()> {
    match action {
        Action::MediaKey { key } => platform::media_key(*key),
        Action::Volume { step } => platform::volume(*step),
        Action::SetVolume { level } => crate::volume::set_level(*level),
        Action::SetMute { muted } => crate::volume::set_mute(*muted),
        Action::Run { name } => run(name, allowed),
        Action::Sleep => platform::sleep(),
        Action::Lock => platform::lock(),
    }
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
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK,
        VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };

    fn tap(vk: VIRTUAL_KEY) -> Result<()> {
        let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        };
        let inputs = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            bail!("키 입력 실패 / SendInput failed");
        }
        Ok(())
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
}

#[cfg(not(windows))]
mod platform {
    use super::*;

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_command_is_rejected() {
        let err = execute(&Action::Run { name: "rm".into() }, &[]).unwrap_err();
        assert!(err.to_string().contains("not allowed"));
    }
}
