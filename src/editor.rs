//! Frozen full-desktop overlay: pick an area, annotate it, then pin, copy or save.

use crate::{
    annotate::{compose, render, Shape, Tool},
    beautify::{self, STYLES},
    canvas::{Canvas, Color},
    capture,
    geometry::Area,
    image::Image,
    notify, output, pin,
    toolbar::{draw_label, Button, Fonts, Look, Toolbar, ACCENT, COLORS},
};
use std::cell::Cell;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const CLASS: PCWSTR = w!("PinShotOverlay");
const MAX_LEVEL: i32 = 8;

thread_local! {
    static OPEN: Cell<isize> = const { Cell::new(0) };
}

/// What is selected when the overlay opens.
pub enum Start {
    Pick,
    ActiveWindow,
    Monitor,
}

#[derive(Clone, Copy)]
enum Drag {
    None,
    Select((i32, i32)),
    Move(i32, i32),
    Resize((i32, i32)),
    Draw((i32, i32)),
}

enum Finish {
    Pin,
    Copy,
    Save,
}

struct Editor {
    hwnd: HWND,
    /// Virtual-screen position of overlay pixel 0,0. Everything else is relative to it.
    origin: (i32, i32),
    shot: Image,
    dim: Image,
    canvas: Canvas,
    fonts: Fonts,
    windows: Vec<Area>,
    sel: Option<Area>,
    drag: Drag,
    mouse: (i32, i32),
    tool: Tool,
    color: usize,
    level: i32,
    shapes: Vec<Shape>,
    redo: Vec<Shape>,
    typing: Option<((i32, i32), String)>,
    /// First half of a surrogate pair from WM_CHAR.
    surrogate: Option<u16>,
    style: Option<usize>,
    frame: Option<(i32, i32, usize, Image)>,
}

pub fn register(instance: HINSTANCE) -> Result<()> {
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance,
        lpszClassName: CLASS,
        ..Default::default()
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return Err(Error::from_thread());
    }
    Ok(())
}

pub fn open(start: Start) -> Result<()> {
    if OPEN.get() != 0 {
        return Ok(());
    }
    let screen = capture::virtual_screen();
    let origin = (screen.x, screen.y);
    let local = |a: Area| Area::new(a.x - origin.0, a.y - origin.1, a.w, a.h);
    let sel = match start {
        Start::Pick => None,
        Start::ActiveWindow => capture::active_window().map(local),
        Start::Monitor => Some(local(capture::monitor_at(capture::cursor()).0)),
    };
    let windows = capture::windows().into_iter().map(local).collect();
    let shot = capture::grab(screen)?;
    let canvas = Canvas::new(screen.w, screen.h)?;
    let cursor = capture::cursor();
    let fonts = Fonts::new(&canvas, capture::monitor_at(cursor).1)?;

    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("Pin Shot"),
            WS_POPUP,
            screen.x,
            screen.y,
            screen.w,
            screen.h,
            None,
            None,
            Some(instance),
            None,
        )?;
        let editor = Box::new(Editor {
            hwnd,
            origin,
            dim: shot.dimmed(),
            shot,
            canvas,
            fonts,
            windows,
            sel,
            drag: Drag::None,
            mouse: (cursor.0 - origin.0, cursor.1 - origin.1),
            tool: Tool::Move,
            color: 0,
            level: 3,
            shapes: Vec::new(),
            redo: Vec::new(),
            typing: None,
            surrogate: None,
            style: None,
            frame: None,
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(editor) as isize);
        OPEN.set(hwnd.0 as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    Ok(())
}

fn ctrl_down() -> bool {
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 }
}

fn shift_down() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

impl Editor {
    fn screen(&self) -> Area {
        self.shot.area()
    }

    /// Monitor holding `p`, in overlay pixels, and its scale.
    fn monitor(&self, p: (i32, i32)) -> (Area, f32) {
        let (m, scale) = capture::monitor_at((p.0 + self.origin.0, p.1 + self.origin.1));
        (Area::new(m.x - self.origin.0, m.y - self.origin.1, m.w, m.h), scale)
    }

    fn refresh(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn close(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn hovered_window(&self) -> Option<Area> {
        self.windows.iter().find(|a| a.contains(self.mouse)).copied()
    }

    /// The area being shown, including one that is still being dragged out.
    fn current(&self) -> Option<Area> {
        let a = match (self.drag, self.sel) {
            (Drag::Select(from), _) => Area::from_points(from, self.mouse),
            (Drag::Resize(handle), Some(sel)) => sel.resized(handle, self.mouse),
            (Drag::Move(dx, dy), Some(sel)) => {
                Area::new(self.mouse.0 - dx, self.mouse.1 - dy, sel.w, sel.h).keep_inside(&self.screen())
            }
            (_, sel) => sel?,
        };
        a.intersect(&self.screen())
    }

    /// Toolbar for a settled selection.
    fn toolbar(&self) -> Option<Toolbar> {
        let sel = self.sel?;
        if !matches!(self.drag, Drag::None | Drag::Draw(_)) {
            return None;
        }
        let (mon, scale) = self.monitor((sel.x + sel.w / 2, sel.y + sel.h / 2));
        let pad = if self.style.is_some() { beautify::padding(sel.w, sel.h) } else { 0 };
        Some(Toolbar::new(sel.inflate(pad), mon, scale))
    }

    fn stroke(&self) -> f32 {
        (1.0 + self.level as f32) * self.fonts.scale
    }

    fn text_size(&self) -> f32 {
        (12.0 + self.level as f32 * 4.0) * self.fonts.scale
    }

    fn shape(&self, from: (i32, i32), to: (i32, i32)) -> Option<Shape> {
        let color = COLORS[self.color];
        let area = Area::from_points(from, to);
        let big_enough = area.w > 3 && area.h > 3;
        match self.tool {
            Tool::Arrow if area.w > 3 || area.h > 3 => Some(Shape::Arrow { from, to, color, width: self.stroke() }),
            Tool::Box if big_enough => Some(Shape::Box { area, color, width: self.stroke() }),
            Tool::Highlight if big_enough => Some(Shape::Highlight { area, color }),
            Tool::Blur if big_enough => {
                let area = area.intersect(&self.sel?)?;
                let block = (14.0 * self.fonts.scale) as i32;
                let cells = self.shot.pixelated(area, block)?;
                Some(Shape::Blur { area, cells, block })
            }
            _ => None,
        }
    }

    fn add(&mut self, shape: Shape) {
        self.shapes.push(shape);
        self.redo.clear();
    }

    fn typed_shape(&self, caret: &str) -> Option<Shape> {
        let (at, text) = self.typing.as_ref()?;
        Some(Shape::Text {
            at: *at,
            text: format!("{text}{caret}"),
            color: COLORS[self.color],
            size: self.text_size(),
        })
    }

    fn commit_text(&mut self) {
        let shape = self.typed_shape("");
        if self.typing.take().is_some_and(|(_, t)| !t.trim().is_empty()) {
            if let Some(s) = shape {
                self.add(s);
            }
        }
    }

    fn undo(&mut self) {
        if self.typing.take().is_none() {
            self.redo.extend(self.shapes.pop());
        }
    }

    fn update_frame(&mut self) {
        let (Some(sel), Some(style)) = (self.sel, self.style) else { return };
        let fresh = matches!(&self.frame, Some((w, h, s, _)) if (*w, *h, *s) == (sel.w, sel.h, style));
        if !fresh {
            self.frame = Some((sel.w, sel.h, style, beautify::frame(sel.w, sel.h, &STYLES[style])));
        }
    }

    fn paint(&mut self) -> Result<()> {
        let screen = self.screen();
        let focus = self.current().map_or(self.mouse, |a| (a.x + a.w / 2, a.y + a.h / 2));
        let (mon, scale) = self.monitor(focus);
        if self.fonts.scale != scale {
            self.fonts = Fonts::new(&self.canvas, scale)?;
        }
        let settled = matches!(self.drag, Drag::None | Drag::Draw(_));
        if settled {
            self.update_frame();
        }

        self.canvas.blit(&self.dim, screen, (0, 0));
        let area = self.current();
        if let Some(sel) = area {
            let draft = match self.drag {
                Drag::Draw(from) => self.shape(from, self.mouse),
                _ => self.typed_shape("|"),
            };
            let frame = match &self.frame {
                Some((_, _, _, img)) if settled && self.style.is_some() => Some(img),
                _ => None,
            };
            let shapes = self.shapes.iter().chain(draft.iter());
            compose(&mut self.canvas, (screen.w, screen.h), &self.shot, sel, shapes, frame, (sel.x, sel.y))?;
        } else if let Some(win) = self.hovered_window() {
            self.canvas.blit(&self.shot, win, (win.x, win.y));
        }

        let toolbar = self.toolbar();
        let c = &self.canvas;
        let s = scale;
        c.begin()?;
        if let Some(sel) = area {
            if self.style.is_none() || !settled {
                c.stroke_round(sel.into(), 0.0, 1.5 * s, ACCENT);
            }
            if settled && self.tool == Tool::Move {
                for (hx, hy) in [(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)] {
                    let (x, y) = ((sel.x + sel.w * hx / 2) as f32, (sel.y + sel.h * hy / 2) as f32);
                    c.fill_circle(x, y, 5.0 * s, Color::rgba(255, 255, 255, 1.0));
                    c.fill_circle(x, y, 3.5 * s, ACCENT);
                }
            }
            let (w, h, gap) = ((92.0 * s) as i32, (22.0 * s) as i32, (8.0 * s) as i32);
            let pad = if self.style.is_some() && settled { beautify::padding(sel.w, sel.h) } else { 0 };
            let label = Area::new(sel.x - pad, sel.y - pad - h - gap, w, h).keep_inside(&mon);
            draw_label(c, &self.fonts, &format!("{} \u{d7} {}", sel.w, sel.h), label);
        } else {
            if let Some(win) = self.hovered_window() {
                c.stroke_round(win.into(), 0.0, 2.0 * s, ACCENT);
            }
            let w = (430.0 * s) as i32;
            let hint = Area::new(mon.x + (mon.w - w) / 2, mon.y + (28.0 * s) as i32, w, (30.0 * s) as i32);
            draw_label(c, &self.fonts, "Drag to select an area, click to pick a window, Esc to cancel", hint);
        }
        if let Some(t) = &toolbar {
            let look = Look {
                tool: self.tool,
                color: self.color,
                level: self.level,
                beautify: self.style.map(|i| STYLES[i].name),
                can_undo: !self.shapes.is_empty() || self.typing.is_some(),
                hot: if matches!(self.drag, Drag::None) { t.hit(self.mouse) } else { None },
            };
            t.draw(c, &self.fonts, &look, mon);
        }
        c.end()
    }

    fn mouse_down(&mut self) {
        let p = self.mouse;
        if let Some(t) = self.toolbar() {
            if let Some(b) = t.hit(p) {
                self.press(b);
                return self.refresh();
            }
            if t.panel.contains(p) {
                return;
            }
        }
        let reach = (7.0 * self.fonts.scale) as i32;
        self.drag = match (self.sel, self.tool) {
            (None, _) => Drag::Select(p),
            (Some(sel), Tool::Move) => {
                if let Some(h) = sel.handle_at(p, reach) {
                    Drag::Resize(h)
                } else if sel.contains(p) {
                    Drag::Move(p.0 - sel.x, p.1 - sel.y)
                } else if self.shapes.is_empty() {
                    Drag::Select(p)
                } else {
                    Drag::None
                }
            }
            (Some(sel), Tool::Text) => {
                self.commit_text();
                if sel.contains(p) {
                    self.typing = Some(((p.0, p.1 - (self.text_size() * 0.7) as i32), String::new()));
                }
                Drag::None
            }
            (Some(sel), _) if sel.contains(p) => Drag::Draw(p),
            _ => Drag::None,
        };
        if !matches!(self.drag, Drag::None) {
            unsafe {
                SetCapture(self.hwnd);
            }
        }
        self.refresh();
    }

    fn mouse_up(&mut self) {
        unsafe {
            let _ = ReleaseCapture();
        }
        let area = self.current().filter(|a| a.w > 4 && a.h > 4);
        match self.drag {
            // A plain click picks the window under the pointer.
            Drag::Select(_) => self.sel = area.or_else(|| self.hovered_window()).and_then(|a| a.intersect(&self.screen())),
            Drag::Move(..) | Drag::Resize(_) => self.sel = area.or(self.sel),
            Drag::Draw(from) => {
                if let Some(s) = self.shape(from, self.mouse) {
                    self.add(s);
                }
            }
            Drag::None => {}
        }
        self.drag = Drag::None;
        self.refresh();
    }

    fn press(&mut self, b: Button) {
        match b {
            Button::Tool(t) => {
                self.commit_text();
                self.tool = t;
            }
            Button::Color(i) => self.color = i,
            Button::Size => self.level = if self.level >= MAX_LEVEL { 1 } else { self.level + 1 },
            Button::Undo => self.undo(),
            Button::Beautify => {
                self.style = match self.style {
                    None => Some(0),
                    Some(i) if i + 1 < STYLES.len() => Some(i + 1),
                    Some(_) => None,
                }
            }
            Button::Pin => self.finish(Finish::Pin),
            Button::Copy => self.finish(Finish::Copy),
            Button::Save => self.finish(Finish::Save),
            Button::Close => self.close(),
        }
    }

    fn finish(&mut self, how: Finish) {
        let Some(sel) = self.sel else { return };
        self.commit_text();
        self.update_frame();
        let frame = self.style.and(self.frame.as_ref()).map(|f| &f.3);
        let img = match render(&self.shot, sel, &self.shapes, frame) {
            Ok(img) => img,
            Err(e) => return notify("Could not create the picture", &e.message()),
        };
        // Hide first: encoding a large PNG takes a moment.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        let failed = match how {
            Finish::Pin => {
                let pad = if frame.is_some() { beautify::padding(sel.w, sel.h) } else { 0 };
                let at = (sel.x + self.origin.0 - pad, sel.y + self.origin.1 - pad);
                pin::open(img, at).err().map(|e| ("Could not pin", e.message()))
            }
            Finish::Copy => output::copy(self.hwnd, &img).err().map(|e| ("Could not copy", e.message())),
            Finish::Save => match output::save_as(HWND::default(), &img) {
                Ok(Some(path)) => {
                    crate::notify_saved(path);
                    None
                }
                Ok(None) => {
                    // User cancelled Save As: restore overlay with annotations intact.
                    unsafe {
                        let _ = ShowWindow(self.hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(self.hwnd);
                    }
                    return;
                }
                Err(e) => Some(("Could not save", e.to_string())),
            },
        };
        match failed {
            None => self.close(),
            // Keep the annotations so the user can try another way.
            Some((title, why)) => {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                }
                notify(title, &why);
            }
        }
    }

    fn key(&mut self, vk: VIRTUAL_KEY) {
        if ctrl_down() {
            match vk {
                VK_C => self.finish(Finish::Copy),
                VK_S => self.finish(Finish::Save),
                VK_Z if shift_down() => self.shapes.extend(self.redo.pop()),
                VK_Z => self.undo(),
                VK_Y => self.shapes.extend(self.redo.pop()),
                _ => {}
            }
            return self.refresh();
        }
        if let Some((_, text)) = &mut self.typing {
            match vk {
                VK_ESCAPE => self.typing = None,
                VK_RETURN if shift_down() => text.push('\n'),
                VK_RETURN => self.commit_text(),
                VK_BACK => {
                    text.pop();
                }
                _ => return,
            }
            return self.refresh();
        }
        if vk == VK_ESCAPE {
            return self.close();
        }
        let Some(sel) = self.sel else { return };
        let step = if shift_down() { 10 } else { 1 };
        let nudge = |dx, dy| Some(Area::new(sel.x + dx, sel.y + dy, sel.w, sel.h).keep_inside(&self.shot.area()));
        match vk {
            VK_LEFT => self.sel = nudge(-step, 0),
            VK_RIGHT => self.sel = nudge(step, 0),
            VK_UP => self.sel = nudge(0, -step),
            VK_DOWN => self.sel = nudge(0, step),
            VK_V => self.press(Button::Tool(Tool::Move)),
            VK_A => self.press(Button::Tool(Tool::Arrow)),
            VK_R => self.press(Button::Tool(Tool::Box)),
            VK_T => self.press(Button::Tool(Tool::Text)),
            VK_H => self.press(Button::Tool(Tool::Highlight)),
            VK_B => self.press(Button::Tool(Tool::Blur)),
            VK_G => self.press(Button::Beautify),
            VK_P => self.press(Button::Pin),
            VK_RETURN => self.press(Button::Copy),
            VK_1 | VK_2 | VK_3 | VK_4 | VK_5 => self.color = (vk.0 - VK_1.0) as usize,
            _ => return,
        }
        self.refresh();
    }

    fn char(&mut self, unit: u16) {
        let Some((_, text)) = &mut self.typing else { return };
        let units: Vec<u16> = self.surrogate.take().into_iter().chain([unit]).collect();
        match String::from_utf16(&units) {
            Ok(s) => text.extend(s.chars().filter(|c| !c.is_control())),
            Err(_) => self.surrogate = Some(unit),
        }
        self.refresh();
    }

    fn cursor(&self) -> PCWSTR {
        if self.toolbar().is_some_and(|t| t.panel.contains(self.mouse)) {
            return IDC_ARROW;
        }
        let Some(sel) = self.sel else { return IDC_CROSS };
        if self.tool == Tool::Text && sel.contains(self.mouse) {
            return IDC_IBEAM;
        }
        if self.tool != Tool::Move {
            return IDC_CROSS;
        }
        match sel.handle_at(self.mouse, (7.0 * self.fonts.scale) as i32) {
            Some((0, _)) => IDC_SIZENS,
            Some((_, 0)) => IDC_SIZEWE,
            Some((a, b)) if a == b => IDC_SIZENWSE,
            Some(_) => IDC_SIZENESW,
            None if sel.contains(self.mouse) => IDC_SIZEALL,
            None => IDC_CROSS,
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Editor;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    match msg {
        WM_PAINT => {
            let ed = &mut *ptr;
            let painted = ed.paint();
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let _ = BitBlt(dc, 0, 0, ed.shot.w, ed.shot.h, Some(ed.canvas.dc()), 0, 0, SRCCOPY);
            let _ = EndPaint(hwnd, &ps);
            if painted.is_err() {
                // Never leave a broken overlay covering the desktop.
                ed.close();
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_DPICHANGED => {}
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
            let ed = &mut *ptr;
            ed.mouse = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            match msg {
                WM_LBUTTONDOWN => ed.mouse_down(),
                WM_LBUTTONUP => ed.mouse_up(),
                WM_LBUTTONDBLCLK => {
                    let on_bar = ed.toolbar().is_some_and(|t| t.panel.contains(ed.mouse));
                    if !on_bar && ed.tool == Tool::Move && ed.sel.is_some_and(|s| s.contains(ed.mouse)) {
                        ed.finish(Finish::Copy);
                    } else {
                        ed.mouse_down();
                    }
                }
                _ => ed.refresh(),
            }
        }
        WM_RBUTTONUP => {
            // Step back: first drop an empty selection, then leave.
            let ed = &mut *ptr;
            if ed.sel.is_some() && ed.shapes.is_empty() && ed.typing.is_none() {
                ed.sel = None;
                ed.tool = Tool::Move;
                ed.refresh();
            } else if ed.sel.is_none() {
                ed.close();
            }
        }
        WM_MOUSEWHEEL => {
            let ed = &mut *ptr;
            let up = (wparam.0 >> 16) as i16 > 0;
            ed.level = (ed.level + if up { 1 } else { -1 }).clamp(1, MAX_LEVEL);
            ed.refresh();
        }
        WM_KEYDOWN => (*ptr).key(VIRTUAL_KEY(wparam.0 as u16)),
        WM_CHAR => (*ptr).char(wparam.0 as u16),
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, (*ptr).cursor()) {
                SetCursor(Some(c));
            }
            return LRESULT(1);
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            OPEN.set(0);
            drop(Box::from_raw(ptr));
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}
