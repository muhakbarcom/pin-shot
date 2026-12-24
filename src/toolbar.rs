//! The floating toolbar below the selection: layout, hit-testing and drawing.

use crate::{
    annotate::Tool,
    canvas::{Canvas, Color, Rect},
    geometry::Area,
};
use windows::{core::*, Win32::Graphics::DirectWrite::IDWriteTextFormat};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Tool(Tool),
    Color(usize),
    Size,
    Undo,
    Beautify,
    Pin,
    Copy,
    Save,
    Close,
}

pub const COLORS: [Color; 5] = [
    Color::rgba(239, 68, 68, 1.0),
    Color::rgba(250, 204, 21, 1.0),
    Color::rgba(34, 197, 94, 1.0),
    Color::rgba(59, 130, 246, 1.0),
    Color::rgba(255, 255, 255, 1.0),
];

const GROUPS: [&[Button]; 4] = [
    &[
        Button::Tool(Tool::Move),
        Button::Tool(Tool::Arrow),
        Button::Tool(Tool::Box),
        Button::Tool(Tool::Text),
        Button::Tool(Tool::Highlight),
        Button::Tool(Tool::Blur),
    ],
    &[
        Button::Color(0),
        Button::Color(1),
        Button::Color(2),
        Button::Color(3),
        Button::Color(4),
        Button::Size,
        Button::Undo,
    ],
    &[Button::Beautify],
    &[Button::Pin, Button::Copy, Button::Save, Button::Close],
];

const PANEL: Color = Color::rgba(22, 25, 32, 0.97);
const INK: Color = Color::rgba(226, 232, 240, 1.0);
pub const ACCENT: Color = Color::rgba(59, 130, 246, 1.0);

pub struct Fonts {
    pub scale: f32,
    pub label: IDWriteTextFormat,
    letter: IDWriteTextFormat,
    icon: IDWriteTextFormat,
}

impl Fonts {
    pub fn new(c: &Canvas, scale: f32) -> Result<Self> {
        Ok(Self {
            scale,
            label: c.font(w!("Segoe UI"), 12.0 * scale, false)?,
            letter: c.font(w!("Segoe UI"), 16.0 * scale, true)?,
            icon: c.font(w!("Segoe MDL2 Assets"), 15.0 * scale, false)?,
        })
    }
}

/// What the toolbar needs to know to draw itself.
pub struct Look {
    pub tool: Tool,
    pub color: usize,
    pub level: i32,
    pub beautify: Option<&'static str>,
    pub can_undo: bool,
    pub hot: Option<Button>,
}

pub struct Toolbar {
    pub panel: Area,
    buttons: Vec<(Button, Area)>,
}

impl Toolbar {
    /// Places the toolbar under `around`, above it, or inside it, whichever fits on `monitor`.
    pub fn new(around: Area, monitor: Area, scale: f32) -> Self {
        let px = |v: f32| (v * scale).round() as i32;
        let (pad, side, dot, gap) = (px(5.0), px(32.0), px(24.0), px(9.0));
        let mut buttons = Vec::new();
        let mut x = pad;
        for (i, group) in GROUPS.iter().enumerate() {
            if i > 0 {
                x += gap;
            }
            for &b in *group {
                let w = if matches!(b, Button::Color(_)) { dot } else { side };
                buttons.push((b, Area::new(x, pad, w, side)));
                x += w;
            }
        }
        let (w, h, away) = (x + pad, side + pad * 2, px(8.0));
        let y = if around.bottom() + away + h <= monitor.bottom() {
            around.bottom() + away
        } else if around.y - away - h >= monitor.y {
            around.y - away - h
        } else {
            around.bottom() - away - h
        };
        let panel = Area::new(around.right() - w, y, w, h).keep_inside(&monitor);
        for (_, a) in &mut buttons {
            a.x += panel.x;
            a.y += panel.y;
        }
        Self { panel, buttons }
    }

    pub fn hit(&self, p: (i32, i32)) -> Option<Button> {
        self.buttons.iter().find(|(_, a)| a.contains(p)).map(|(b, _)| *b)
    }

    pub fn draw(&self, c: &Canvas, f: &Fonts, look: &Look, monitor: Area) {
        let s = f.scale;
        c.fill_round(self.panel.into(), 9.0 * s, PANEL);
        c.stroke_round(self.panel.into(), 9.0 * s, 1.0, Color::rgba(255, 255, 255, 0.14));
        for (i, &(b, a)) in self.buttons.iter().enumerate() {
            if i > 0 && group_of(b) != group_of(self.buttons[i - 1].0) {
                let line = Rect::new(a.x as f32 - 5.0 * s, a.y as f32 + 7.0 * s, 1.0, a.h as f32 - 14.0 * s);
                c.fill_rect(line, Color::rgba(255, 255, 255, 0.16));
            }
            self.draw_button(c, f, look, b, a.into());
        }
        if let Some((b, a)) = look.hot.and_then(|h| self.buttons.iter().find(|(b, _)| *b == h)) {
            draw_tip(c, f, &tip(*b, look), *a, self.panel, monitor);
        }
    }

    fn draw_button(&self, c: &Canvas, f: &Fonts, look: &Look, b: Button, r: Rect) {
        let s = f.scale;
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if let Button::Color(i) = b {
            if i == look.color {
                c.fill_circle(cx, cy, 10.0 * s, INK);
                c.fill_circle(cx, cy, 8.5 * s, PANEL);
            }
            c.fill_circle(cx, cy, 6.5 * s, COLORS[i]);
            return;
        }
        let active = b == Button::Tool(look.tool) || (b == Button::Beautify && look.beautify.is_some());
        let inner = Rect::new(r.x + s, r.y + s, r.w - 2.0 * s, r.h - 2.0 * s);
        if active {
            c.fill_round(inner, 6.0 * s, ACCENT);
        } else if look.hot == Some(b) {
            c.fill_round(inner, 6.0 * s, Color::rgba(255, 255, 255, 0.12));
        }
        let ink = if b == Button::Undo && !look.can_undo { INK.alpha(0.35) } else { INK };
        let icon = match b {
            Button::Tool(Tool::Highlight) => "\u{E7E6}",
            Button::Undo => "\u{E7A7}",
            Button::Beautify => "\u{E790}",
            Button::Pin => "\u{E718}",
            Button::Copy => "\u{E8C8}",
            Button::Save => "\u{E74E}",
            Button::Close => "\u{E711}",
            Button::Tool(Tool::Text) => return c.text_centered("T", &f.letter, r, ink),
            Button::Tool(Tool::Arrow) => {
                let shape = crate::annotate::Shape::Arrow {
                    from: ((cx - 7.0 * s) as i32, (cy + 7.0 * s) as i32),
                    to: ((cx + 7.0 * s) as i32, (cy - 7.0 * s) as i32),
                    color: ink,
                    width: 2.2 * s,
                };
                let _ = shape.draw(c, 0, 0);
                return;
            }
            Button::Tool(Tool::Move) => {
                // Mouse pointer. Drawn by hand: Windows 10 has no such glyph.
                let points = [(-5., -8.), (-5., 6.), (-1.6, 3.), (0.8, 8.), (3.2, 6.9), (0.9, 2.1), (5.2, 2.)];
                let _ = c.polygon(&points.map(|(x, y): (f32, f32)| (cx + x * s, cy + y * s)), ink);
                return;
            }
            Button::Tool(Tool::Box) => {
                let r = Rect::new(cx - 7.0 * s, cy - 6.0 * s, 14.0 * s, 12.0 * s);
                return c.stroke_round(r, 1.5 * s, 1.6 * s, ink);
            }
            Button::Tool(Tool::Blur) => {
                let d = 4.0 * s;
                for i in 0..16 {
                    let (col, row) = ((i % 4) as f32, (i / 4) as f32);
                    let shade = if (i + i / 4) % 2 == 0 { 1.0 } else { 0.35 };
                    let cell = Rect::new(cx + (col - 2.0) * d, cy + (row - 2.0) * d, d, d);
                    c.fill_rect(cell, ink.alpha(shade));
                }
                return;
            }
            Button::Size => return c.fill_circle(cx, cy, (1.5 + look.level as f32) * s, ink),
            Button::Color(_) => return,
        };
        c.text_centered(icon, &f.icon, r, ink);
    }
}

fn group_of(b: Button) -> usize {
    GROUPS.iter().position(|g| g.contains(&b)).unwrap_or(0)
}

fn tip(b: Button, look: &Look) -> String {
    match b {
        Button::Tool(Tool::Move) => "Move and resize (V)".into(),
        Button::Tool(Tool::Arrow) => "Arrow (A)".into(),
        Button::Tool(Tool::Box) => "Box (R)".into(),
        Button::Tool(Tool::Text) => "Text (T)".into(),
        Button::Tool(Tool::Highlight) => "Highlight (H)".into(),
        Button::Tool(Tool::Blur) => "Pixelate (B)".into(),
        Button::Color(i) => format!("Color ({})", i + 1),
        Button::Size => "Size (mouse wheel)".into(),
        Button::Undo => "Undo (Ctrl+Z)".into(),
        Button::Beautify => format!("Beautify: {} (G)", look.beautify.unwrap_or("off")),
        Button::Pin => "Pin to screen (P)".into(),
        Button::Copy => "Copy (Enter)".into(),
        Button::Save => "Save (Ctrl+S)".into(),
        Button::Close => "Cancel (Esc)".into(),
    }
}

fn draw_tip(c: &Canvas, f: &Fonts, text: &str, button: Area, panel: Area, monitor: Area) {
    let s = f.scale;
    let w = (text.chars().count() as f32 * 6.6 * s + 18.0 * s) as i32;
    let h = (24.0 * s) as i32;
    let gap = (6.0 * s) as i32;
    let below = panel.bottom() + gap;
    let y = if below + h <= monitor.bottom() { below } else { panel.y - gap - h };
    let a = Area::new(button.x + button.w / 2 - w / 2, y, w, h).keep_inside(&monitor);
    c.fill_round(a.into(), 5.0 * s, PANEL);
    c.text_centered(text, &f.label, a.into(), INK);
}

/// Small dark label, used for the selection size and the start hint.
pub fn draw_label(c: &Canvas, f: &Fonts, text: &str, at: Area) {
    c.fill_round(at.into(), 5.0 * f.scale, PANEL);
    c.text_centered(text, &f.label, at.into(), INK);
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Area = Area::new(-1920, 0, 1920, 1080);

    #[test]
    fn toolbar_prefers_below_then_above_then_inside() {
        let below = Toolbar::new(Area::new(-1000, 100, 700, 300), MON, 1.0).panel;
        assert!(below.y >= 400);
        let above = Toolbar::new(Area::new(-1000, 700, 700, 370), MON, 1.0).panel;
        assert!(above.bottom() <= 700);
        let inside = Toolbar::new(MON, MON, 1.0).panel;
        assert!(inside.y > 900 && inside.bottom() <= 1080);
    }

    #[test]
    fn toolbar_stays_on_the_monitor_and_every_button_is_reachable() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let t = Toolbar::new(Area::new(-1920, 0, 20, 20), MON, scale);
            assert_eq!(t.panel.intersect(&MON), Some(t.panel));
            for &(b, a) in &t.buttons {
                assert_eq!(t.hit((a.x + a.w / 2, a.y + a.h / 2)), Some(b));
            }
        }
    }
}
