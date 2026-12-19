//! Built-in tray icon, drawn at runtime into an `HICON` (no external `.ico`
//! file or resource compiler required).
//!
//! The artwork matches the app accent: a rounded indigo-to-azure tile with a
//! warm sun/spark and two snow-capped peaks.

use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

const SIZE: usize = 32;

pub fn create_tray_icon() -> Option<HICON> {
    let rgba = draw_icon(SIZE);
    // SAFETY: buffers and GDI objects below are created and released locally.
    unsafe { create_hicon(&rgba, SIZE as i32) }
}

fn rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

fn circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let dx = px - cx;
    let dy = py - cy;
    (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

/// Coverage of a triangular peak with its apex at `(ax, ay)` and sloping down
/// at `slope` px/px until `base_y`.
fn mountain(px: f32, py: f32, ax: f32, ay: f32, slope: f32, base_y: f32) -> f32 {
    let top = ay + (px - ax).abs() * slope;
    ((py - top) + 0.5).clamp(0.0, 1.0) * ((base_y - py) + 0.5).clamp(0.0, 1.0)
}

fn lerp3(a: (f32, f32, f32), b: (f32, f32, f32), t: f32) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// Draw the icon as RGBA rows (top-down), `size * size * 4` bytes.
fn draw_icon(size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let scale = 32.0f32 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5) * scale;
            let py = (y as f32 + 0.5) * scale;
            let d = rounded_rect(px, py, 16.0, 16.0, 14.6, 14.6, 7.0);
            let tile = (0.5 - d).clamp(0.0, 1.0);
            if tile <= 0.0 {
                continue;
            }
            let t = ((px + py) / 64.0).clamp(0.0, 1.0);
            let mut col = lerp3((109.0, 93.0, 246.0), (47.0, 143.0, 255.0), t);
            let gloss = (1.0 - py / 20.0).clamp(0.0, 1.0) * 0.10;
            col = lerp3(col, (255.0, 255.0, 255.0), gloss);

            let sun = circle(px, py, 23.4, 9.0, 2.5);
            if sun > 0.0 {
                col = lerp3(col, (255.0, 205.0, 96.0), sun);
            }
            let rear = mountain(px, py, 20.5, 11.5, 1.05, 26.5);
            if rear > 0.0 {
                col = lerp3(col, (196.0, 214.0, 255.0), rear * 0.95);
            }
            let front = mountain(px, py, 11.5, 14.5, 0.95, 26.5);
            if front > 0.0 {
                col = lerp3(col, (255.0, 255.0, 255.0), front);
            }
            let cap = mountain(px, py, 11.5, 14.5, 0.95, 17.8);
            if cap > 0.0 {
                col = lerp3(col, (218.0, 230.0, 255.0), cap * 0.8);
            }
            let i = (y * size + x) * 4;
            out[i] = col.2 as u8;
            out[i + 1] = col.1 as u8;
            out[i + 2] = col.0 as u8;
            out[i + 3] = (tile * 255.0) as u8;
        }
    }
    out
}

unsafe fn create_hicon(rgba: &[u8], size: i32) -> Option<HICON> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: (size * size * 4) as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    let hdc = CreateCompatibleDC(None);
    let mut bits: *mut c_void = std::ptr::null_mut();
    let color = match CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(b) if !b.is_invalid() => b,
        _ => {
            let _ = DeleteDC(hdc);
            return None;
        }
    };
    if bits.is_null() {
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteDC(hdc);
        return None;
    }
    // DIB rows are stored bottom-up.
    let row_bytes = size as usize * 4;
    let dst = std::slice::from_raw_parts_mut(bits as *mut u8, rgba.len());
    for y in 0..size as usize {
        let src_y = size as usize - 1 - y;
        dst[y * row_bytes..(y + 1) * row_bytes]
            .copy_from_slice(&rgba[src_y * row_bytes..(src_y + 1) * row_bytes]);
    }
    let mask = CreateBitmap(size, size, 1, 1, None);
    if mask.is_invalid() {
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteDC(hdc);
        return None;
    }
    let info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&info).ok();
    let _ = DeleteObject(HGDIOBJ(mask.0));
    let _ = DeleteObject(HGDIOBJ(color.0));
    let _ = DeleteDC(hdc);
    icon
}
