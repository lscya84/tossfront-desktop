#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
pub struct Foreground {
    pub pid: u32,
    pub program: String,
    pub window: isize,
}

#[cfg(windows)]
pub fn current() -> Option<Foreground> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    let window = unsafe { GetForegroundWindow() };
    if window.0.is_null() {
        return None;
    }
    let mut pid = 0;
    if unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) } == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0; 32768];
    let mut size = buffer.len() as u32;
    let result = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size) };
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    if unsafe { GetForegroundWindow() } != window {
        return None;
    }
    let path = std::ffi::OsString::from_wide(&buffer[..size as usize]);
    let program = std::path::Path::new(&path).file_name()?.to_str()?.to_owned();
    Some(Foreground { pid, program, window: window.0 as isize })
}
