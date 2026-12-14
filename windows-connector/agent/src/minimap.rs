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

pub fn capture(window: isize, crop: Option<crate::config::MinimapCrop>) -> Option<String> {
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
                    encode_png(pixels, w as usize, h as usize, crop)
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

fn encode_png(pixels: &[u8], w: usize, h: usize, crop: Option<crate::config::MinimapCrop>) -> Option<String> {
    let (left, top, span, side) = if let Some(crop) = crop {
        let (left, top, span) = crop.bounds(w, h)?;
        (left, top, span, span)
    } else {
        let span = (w * 9 / 100).min(h / 5);
        (w - span, 0, span, span.min(256))
    };
    let mut rgb = Vec::with_capacity(side * side * 3);
    for y in 0..side {
        for x in 0..side {
            let i = ((top + y * span / side) * w + left + x * span / side) * 4;
            rgb.extend([pixels[i + 2], pixels[i + 1], pixels[i]]);
        }
    }
    if rgb.iter().all(|&v| v == 0) {
        return None;
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, side as u32, side as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.write_header().ok()?.write_image_data(&rgb).ok()?;
    }
    Some(STANDARD.encode(out))
}
