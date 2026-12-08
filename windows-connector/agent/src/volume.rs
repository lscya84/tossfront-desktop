//! 기본 출력 장치 볼륨 / Default output device volume (Windows Core Audio).
use anyhow::Result;

/// (0~100, 음소거) / (0-100, muted)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub level: u8,
    pub muted: bool,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    fn endpoint() -> Result<IAudioEndpointVolume> {
        unsafe {
            // 이미 초기화된 스레드면 무시됨 / No-op on an already initialised thread.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            Ok(dev.Activate(CLSCTX_ALL, None)?)
        }
    }

    pub fn get() -> Result<Volume> {
        let ep = endpoint()?;
        unsafe {
            let level = ep.GetMasterVolumeLevelScalar()?;
            let muted = ep.GetMute()?.as_bool();
            Ok(Volume { level: (level * 100.0).round().clamp(0.0, 100.0) as u8, muted })
        }
    }

    pub fn set_level(level: u8) -> Result<()> {
        let ep = endpoint()?;
        unsafe {
            ep.SetMasterVolumeLevelScalar(level.min(100) as f32 / 100.0, std::ptr::null())?;
            // 슬라이더를 올리면 음소거도 풀어준다 / Raising the slider also unmutes.
            if level > 0 && ep.GetMute()?.as_bool() {
                ep.SetMute(BOOL::from(false), std::ptr::null())?;
            }
        }
        Ok(())
    }

    pub fn set_mute(muted: bool) -> Result<()> {
        let ep = endpoint()?;
        unsafe { ep.SetMute(BOOL::from(muted), std::ptr::null())? };
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn get() -> Result<Volume> {
        anyhow::bail!("Windows 전용 / Windows only")
    }
    pub fn set_level(_: u8) -> Result<()> {
        anyhow::bail!("Windows 전용 / Windows only")
    }
    pub fn set_mute(_: bool) -> Result<()> {
        anyhow::bail!("Windows 전용 / Windows only")
    }
}

pub use imp::{get, set_level, set_mute};
