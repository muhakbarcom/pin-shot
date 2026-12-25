//! Pinned screenshots: always-on-top layered windows that can be moved, zoomed and faded.

use crate::{
    canvas::{Canvas, Color, Rect},
    image::Image,
    notify, output,
};
use std::cell::RefCell;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const CLASS: PCWSTR = w!("PinShotPin");
const MIN_SIDE: f32 = 32.0;
const MAX_SIDE: f32 = 8000.0;

const COPY: usize = 1;
const SAVE: usize = 2;
const ACTUAL: usize = 3;
const CLOSE: usize = 4;
const CLOSE_ALL: usize = 5;
/// Menu ids from here on are `OPACITY + percent`.
const OPACITY: usize = 100;

thread_local! {
    static PINS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy)]
enum Drag {
    None,
    /// Pointer offset from the top-left corner.
    Move(i32, i32),
    Resize,
}

struct Pin {
    hwnd: HWND,
    img: Image,
    /// `img` halved this many times, so shrinking stays smooth.
    small: Option<(u32, Image)>,
    canvas: Canvas,
    pos: (i32, i32),
    scale: f32,
    opacity: i32,
    drag: Drag,
}

pub fn register(instance: HINSTANCE) -> Result<()> {
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(Error::from_thread());
        }
    }
    Ok(())
}

pub fn open(img: Image, pos: (i32, i32)) -> Result<()> {
    unsafe {
        let canvas = Canvas::new(img.w, img.h)?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("Pin Shot pin"),
            WS_POPUP,
            pos.0,
            pos.1,
            img.w,
            img.h,
            None,
            None,
            Some(instance),
            None,
        )?;
        let mut pin = Box::new(Pin { hwnd, img, small: None, canvas, pos, scale: 1.0, opacity: 100, drag: Drag::None });
        if let Err(e) = pin.show() {
            let _ = DestroyWindow(hwnd);
            return Err(e);
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(pin) as isize);
        PINS.with_borrow_mut(|p| p.push(hwnd.0 as isize));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

pub fn close_all() {
    for h in PINS.with_borrow(|p| p.clone()) {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn count() -> usize {
    PINS.with_borrow(|p| p.len())
}

/// Keeps the longer and shorter side of a `w` x `h` image within usable limits.
fn clamp_scale(w: i32, h: i32, scale: f32) -> f32 {
    let lo = (MIN_SIDE / w.max(h) as f32).min(1.0);
    let hi = (MAX_SIDE / w.max(h) as f32).max(1.0);
    scale.clamp(lo, hi)
}

/// New top-left corner that keeps the picture point under `p` in place.
fn zoom_origin(pos: (i32, i32), p: (i32, i32), ratio: f32) -> (i32, i32) {
    let axis = |pos: i32, p: i32| p - ((p - pos) as f32 * ratio).round() as i32;
    (axis(pos.0, p.0), axis(pos.1, p.1))
}

impl Pin {
    fn size(&self) -> (i32, i32) {
        let side = |v: i32| ((v as f32 * self.scale).round() as i32).max(1);
        (side(self.img.w), side(self.img.h))
    }

    fn show(&mut self) -> Result<()> {
        let (w, h) = self.size();
        self.canvas.resize(w, h)?;
        let halvings = (1.0 / self.scale).log2().floor().max(0.0) as u32;
        if halvings == 0 {
            self.small = None;
        } else if self.small.as_ref().map(|s| s.0) != Some(halvings) {
            let mut img = self.img.halved();
            for _ in 1..halvings {
                img = img.halved();
            }
            self.small = Some((halvings, img));
        }
        let full = Rect::new(0.0, 0.0, w as f32, h as f32);
        self.canvas.begin()?;
        let src = self.small.as_ref().map_or(&self.img, |s| &s.1);
        let drawn = self.canvas.draw_image(src, full, true);
        let edge = Rect::new(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0);
        self.canvas.stroke_round(edge, 0.0, 1.0, Color::rgba(125, 135, 150, 0.9));
        self.canvas.end()?;
        drawn?;
        self.present()
    }

    fn present(&self) -> Result<()> {
        let at = POINT { x: self.pos.0, y: self.pos.1 };
        self.canvas.present(self.hwnd, at, (self.opacity * 255 / 100) as u8)
    }

    fn zoom(&mut self, scale: f32, around: (i32, i32)) {
        let scale = clamp_scale(self.img.w, self.img.h, scale);
        let ratio = scale / self.scale;
        self.pos = zoom_origin(self.pos, around, ratio);
        self.scale = scale;
        let _ = self.show();
    }

    fn center(&self) -> (i32, i32) {
        let (w, h) = self.size();
        (self.pos.0 + w / 2, self.pos.1 + h / 2)
    }

    fn fade(&mut self, percent: i32) {
        self.opacity = percent.clamp(20, 100);
        let _ = self.present();
    }

    /// Is a window-relative point on the bottom-right resize corner?
    fn on_corner(&self, p: (i32, i32)) -> bool {
        let (w, h) = self.size();
        let reach = 18.min(w / 3).min(h / 3);
        p.0 >= w - reach && p.1 >= h - reach
    }

    fn drag_to(&mut self, p: (i32, i32)) {
        match self.drag {
            Drag::None => {}
            Drag::Move(dx, dy) => {
                self.pos = (p.0 - dx, p.1 - dy);
                let _ = self.present();
            }
            Drag::Resize => {
                let by_w = (p.0 - self.pos.0) as f32 / self.img.w as f32;
                let by_h = (p.1 - self.pos.1) as f32 / self.img.h as f32;
                self.zoom(by_w.max(by_h), self.pos);
            }
        }
    }

    fn act(&mut self, cmd: usize) {
        match cmd {
            COPY => {
                if let Err(e) = output::copy(self.hwnd, &self.img) {
                    notify("Could not copy", &e.message());
                }
            }
            SAVE => match output::save_as(self.hwnd, &self.img) {
                Ok(Some(path)) => crate::notify_saved(path),
                Ok(None) => {}
                Err(e) => notify("Could not save", &e.to_string()),
            },
            ACTUAL => self.zoom(1.0, self.center()),
            CLOSE => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            CLOSE_ALL => close_all(),
            c if c > OPACITY => self.fade((c - OPACITY) as i32),
            _ => {}
        }
    }

    fn key(&mut self, vk: VIRTUAL_KEY) {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        match vk {
            VK_ESCAPE | VK_DELETE => self.act(CLOSE),
            VK_C if ctrl => self.act(COPY),
            VK_S if ctrl => self.act(SAVE),
            VK_0 => self.act(ACTUAL),
            VK_OEM_PLUS | VK_ADD => self.zoom(self.scale * 1.1, self.center()),
            VK_OEM_MINUS | VK_SUBTRACT => self.zoom(self.scale / 1.1, self.center()),
            VK_LEFT => self.nudge(-1, 0),
            VK_RIGHT => self.nudge(1, 0),
            VK_UP => self.nudge(0, -1),
            VK_DOWN => self.nudge(0, 1),
            _ => {}
        }
    }

    fn nudge(&mut self, dx: i32, dy: i32) {
        self.pos = (self.pos.0 + dx, self.pos.1 + dy);
        let _ = self.present();
    }
}

/// Runs the right-click menu and returns the chosen command, or 0.
fn menu(hwnd: HWND, opacity: i32) -> usize {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(m, MF_STRING, COPY, w!("Copy\tCtrl+C"));
        let _ = AppendMenuW(m, MF_STRING, SAVE, w!("Save\tCtrl+S"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        for (pct, name) in [
            (100, w!("Opacity 100%")),
            (75, w!("Opacity 75%")),
            (50, w!("Opacity 50%")),
            (25, w!("Opacity 25%")),
        ] {
            let flags = if opacity == pct { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(m, flags, OPACITY + pct as usize, name);
        }
        let _ = AppendMenuW(m, MF_STRING, ACTUAL, w!("Actual Size\t0"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, CLOSE, w!("Close\tEsc"));
        let _ = AppendMenuW(m, MF_STRING, CLOSE_ALL, w!("Close All Pins"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, Some(0), hwnd, None);
        let _ = DestroyMenu(m);
        cmd.0 as usize
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let point = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
    match msg {
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let pin = &mut *ptr;
            pin.drag = if pin.on_corner(point) { Drag::Resize } else { Drag::Move(point.0, point.1) };
        }
        WM_MOUSEMOVE => {
            let pin = &mut *ptr;
            // Pins move while being dragged, so work in screen coordinates.
            pin.drag_to((point.0 + pin.pos.0, point.1 + pin.pos.1));
        }
        WM_LBUTTONUP => {
            (*ptr).drag = Drag::None;
            let _ = ReleaseCapture();
        }
        WM_CAPTURECHANGED => (*ptr).drag = Drag::None,
        WM_LBUTTONDBLCLK => (*ptr).act(CLOSE),
        WM_MOUSEWHEEL => {
            let pin = &mut *ptr;
            let notches = (wparam.0 >> 16) as i16 as f32 / 120.0;
            if wparam.0 & 0x0008 /* MK_CONTROL */ != 0 {
                pin.fade(pin.opacity + (notches * 10.0).round() as i32);
            } else {
                pin.zoom(pin.scale * 1.1f32.powf(notches), point);
            }
        }
        WM_RBUTTONUP => {
            let opacity = (*ptr).opacity;
            // The menu runs its own message loop, so hold no reference meanwhile.
            let cmd = menu(hwnd, opacity);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;
            if let Some(pin) = ptr.as_mut() {
                pin.act(cmd);
            }
        }
        WM_KEYDOWN => (*ptr).key(VIRTUAL_KEY(wparam.0 as u16)),
        WM_SETCURSOR => {
            let (x, y) = crate::capture::cursor();
            let pin = &*ptr;
            let shape = if pin.on_corner((x - pin.pos.0, y - pin.pos.1)) { IDC_SIZENWSE } else { IDC_SIZEALL };
            if let Ok(c) = LoadCursorW(None, shape) {
                SetCursor(Some(c));
            }
            return LRESULT(1);
        }
        WM_DPICHANGED => {}
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            PINS.with_borrow_mut(|p| p.retain(|h| *h != hwnd.0 as isize));
            drop(Box::from_raw(ptr));
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        assert_eq!(zoom_origin((100, 100), (150, 100), 2.0), (50, 100));
        assert_eq!(zoom_origin((100, 100), (100, 100), 0.5), (100, 100));
    }

    #[test]
    fn scale_limits_never_forbid_the_original_size() {
        for (w, h) in [(5, 5), (1920, 1080), (12000, 3000)] {
            assert_eq!(clamp_scale(w, h, 1.0), 1.0);
            assert!(clamp_scale(w, h, 0.0) > 0.0);
        }
        assert_eq!(clamp_scale(800, 400, 100.0), 10.0);
    }
}
