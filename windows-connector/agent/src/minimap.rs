//! Capture only the opted-in WoW foreground client's minimap, never the desktop.
use base64::{engine::general_purpose::STANDARD, Engine};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
    },
    Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
    UI::WindowsAndMessaging::{GetClientRect, GetForegroundWindow},
};

pub fn capture(window: isize) -> Option<String> {
    let hwnd = HWND(window as *mut _);
    unsafe {
        if GetForegroundWindow() != hwnd {
            return None;
        }
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect).ok()?;
        let (w, h) = (rect.right, rect.bottom);
        if !(640..=7680).contains(&w) || !(360..=4320).contains(&h) {
            return None;
        }
        let dc = CreateCompatibleDC(HDC::default());
        if dc.0.is_null() {
            return None;
        }
        let result = (|| {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, bitmap);
            let frame =
                if !old.0.is_null() && !bits.is_null() && PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3)).as_bool() && GetForegroundWindow() == hwnd {
                    let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4);
                    bmp(pixels, w as usize, h as usize)
                } else {
                    None
                };
            if !old.0.is_null() {
                SelectObject(dc, old);
            }
            let _ = DeleteObject(bitmap);
            frame
        })();
        let _ = DeleteDC(dc);
        result
    }
}

fn bmp(pixels: &[u8], w: usize, h: usize) -> Option<String> {
    const SIDE: usize = 128;
    // Calibrated for the supplied top-right UI. Do not transmit tooltips or the rest of the client.
    let span = (w * 9 / 100).min(h / 5);
    let x0 = w - span;
    let mut out = vec![0u8; 54 + SIDE * SIDE * 3];
    out[..2].copy_from_slice(b"BM");
    let len = out.len() as u32;
    out[2..6].copy_from_slice(&len.to_le_bytes());
    out[10] = 54;
    out[14] = 40;
    out[18..22].copy_from_slice(&(SIDE as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(-(SIDE as i32)).to_le_bytes());
    out[26] = 1;
    out[28] = 24;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let i = ((y * span / SIDE) * w + x0 + x * span / SIDE) * 4;
            let j = 54 + (y * SIDE + x) * 3;
            out[j..j + 3].copy_from_slice(&pixels[i..i + 3]);
        }
    }
    if out[54..].iter().all(|&v| v == 0) {
        return None;
    }
    Some(STANDARD.encode(out))
}
