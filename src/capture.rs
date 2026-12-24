//! Screen grabbing and window / monitor geometry, all in physical virtual-screen pixels.

use crate::{canvas::create_dib, geometry::Area, image::Image};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

pub fn virtual_screen() -> Area {
    unsafe {
        Area::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Bounds and DPI scale of the monitor nearest to a point.
pub fn monitor_at(p: (i32, i32)) -> (Area, f32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (from_rect(mi.rcMonitor), dx.max(96) as f32 / 96.0)
    }
}

pub fn grab(area: Area) -> Result<Image> {
    unsafe {
        let (bmp, bits) = create_dib(area.w, area.h)?;
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let old = SelectObject(dc, bmp.into());
        let copied = BitBlt(dc, 0, 0, area.w, area.h, Some(screen), area.x, area.y, SRCCOPY | CAPTUREBLT);
        let _ = GdiFlush();
        let mut img = Image::new(area.w, area.h);
        let bytes = img.bgra.len();
        img.bgra.copy_from_slice(std::slice::from_raw_parts(bits, bytes));
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        let _ = DeleteObject(bmp.into());
        copied?;
        for px in img.bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(img)
    }
}

fn from_rect(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// The visible frame of a window, without the invisible resize border.
fn window_area(hwnd: HWND) -> Option<Area> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut _,
            size_of::<RECT>() as u32,
        )
        .or_else(|_| GetWindowRect(hwnd, &mut r))
        .ok()?;
    }
    from_rect(r).intersect(&virtual_screen())
}

pub fn active_window() -> Option<Area> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    window_area(hwnd)
}

/// Visible top-level windows, front to back.
pub fn windows() -> Vec<Area> {
    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list.0 as *mut Vec<Area>);
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let click_through = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0;
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && cloaked == 0 && !click_through {
            list.extend(window_area(hwnd).filter(|a| a.w > 8 && a.h > 8));
        }
        TRUE
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}
