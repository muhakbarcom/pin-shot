//! Annotation shapes, and composing them with a screenshot into one picture.

use crate::{
    beautify,
    canvas::{Canvas, Color, Rect},
    geometry::Area,
    image::Image,
};
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Arrow,
    Box,
    Text,
    Highlight,
    Blur,
}

pub enum Shape {
    Arrow { from: (i32, i32), to: (i32, i32), color: Color, width: f32 },
    Box { area: Area, color: Color, width: f32 },
    Highlight { area: Area, color: Color },
    /// One pixel of `cells` covers a `block` x `block` square of `area`.
    Blur { area: Area, cells: Image, block: i32 },
    Text { at: (i32, i32), text: String, color: Color, size: f32 },
}

impl Shape {
    /// Draws the shape shifted by `(dx, dy)`.
    pub fn draw(&self, c: &Canvas, dx: i32, dy: i32) -> Result<()> {
        let shift = |a: &Area| Rect::from(Area::new(a.x + dx, a.y + dy, a.w, a.h));
        match self {
            Shape::Arrow { from, to, color, width } => {
                let p = |v: &(i32, i32)| ((v.0 + dx) as f32, (v.1 + dy) as f32);
                c.polygon(&arrow_outline(p(from), p(to), *width), *color)?;
            }
            Shape::Box { area, color, width } => c.stroke_round(shift(area), *width, *width, *color),
            Shape::Highlight { area, color } => c.fill_rect(shift(area), color.alpha(0.38)),
            Shape::Blur { area, cells, block } => {
                let r = shift(area);
                c.push_clip(r);
                let full = Rect::new(r.x, r.y, (cells.w * block) as f32, (cells.h * block) as f32);
                let drawn = c.draw_image(cells, full, false);
                c.pop_clip();
                drawn?;
            }
            Shape::Text { at, text, color, size } => {
                let font = c.font(w!("Segoe UI"), *size, true)?;
                let r = Rect::new((at.0 + dx) as f32, (at.1 + dy) as f32, 1.0, 1.0);
                c.text(text, &font, r, *color);
            }
        }
        Ok(())
    }
}

/// Outline of a tapered arrow whose tip is exactly at `to`.
fn arrow_outline(from: (f32, f32), to: (f32, f32), width: f32) -> Vec<(f32, f32)> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return Vec::new();
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = (width * 4.5).min(len);
    let at = |along: f32, side: f32| (from.0 + ux * along - uy * side, from.1 + uy * along + ux * side);
    let neck = len - head * 0.85;
    let wing = head * 0.55;
    vec![
        at(0.0, -width * 0.2),
        at(neck, -width * 0.5),
        at(len - head, -wing),
        to,
        at(len - head, wing),
        at(neck, width * 0.5),
        at(0.0, width * 0.2),
    ]
}

/// Paints the selected part of `shot`, its shapes and an optional beautify frame onto `canvas`.
/// `at` is where the top-left corner of the selection goes.
pub fn compose<'a>(
    canvas: &mut Canvas,
    size: (i32, i32),
    shot: &Image,
    sel: Area,
    shapes: impl Iterator<Item = &'a Shape>,
    frame: Option<&Image>,
    at: (i32, i32),
) -> Result<()> {
    let pad = beautify::padding(sel.w, sel.h);
    let frame_at = (at.0 - pad, at.1 - pad);
    if let Some(f) = frame {
        canvas.blit(f, f.area(), frame_at);
    }
    canvas.blit(shot, sel, at);

    let placed = Area::new(at.0, at.1, sel.w, sel.h);
    canvas.begin()?;
    canvas.push_clip(placed.into());
    let mut drawn = Ok(());
    for s in shapes {
        drawn = drawn.and(s.draw(canvas, at.0 - sel.x, at.1 - sel.y));
    }
    canvas.pop_clip();
    canvas.end()?;

    if let Some(f) = frame {
        beautify::round_corners(canvas.pixels(), size.0, size.1, placed, f, frame_at);
    }
    drawn
}

/// Renders the finished picture for copying, saving or pinning.
pub fn render(shot: &Image, sel: Area, shapes: &[Shape], frame: Option<&Image>) -> Result<Image> {
    let pad = if frame.is_some() { beautify::padding(sel.w, sel.h) } else { 0 };
    let size = (sel.w + pad * 2, sel.h + pad * 2);
    let mut canvas = Canvas::new(size.0, size.1)?;
    compose(&mut canvas, size, shot, sel, shapes.iter(), frame, (pad, pad))?;
    let mut img = canvas.to_image();
    for px in img.bgra.chunks_exact_mut(4) {
        px[3] = 255;
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::rgba(255, 0, 0, 1.0);

    fn white(w: i32, h: i32) -> Image {
        Image { w, h, bgra: vec![255; (w * h * 4) as usize] }
    }

    fn px(img: &Image, x: i32, y: i32) -> [u8; 3] {
        let i = (y * img.w + x) as usize * 4;
        [img.bgra[i + 2], img.bgra[i + 1], img.bgra[i]]
    }

    #[test]
    fn arrow_ends_at_the_pointer() {
        let o = arrow_outline((0.0, 0.0), (100.0, 0.0), 6.0);
        assert_eq!(o[3], (100.0, 0.0));
        assert!(o.iter().all(|p| p.0 >= 0.0 && p.0 <= 100.0));
        assert!(arrow_outline((5.0, 5.0), (5.0, 5.0), 6.0).is_empty());
    }

    #[test]
    fn shapes_land_on_the_screenshot_and_keep_the_rest() {
        let shot = white(200, 200);
        let sel = Area::new(50, 50, 100, 100);
        let shapes = [
            Shape::Arrow { from: (60, 60), to: (140, 60), color: RED, width: 6.0 },
            Shape::Highlight { area: Area::new(60, 90, 20, 20), color: RED },
        ];
        let out = render(&shot, sel, &shapes, None).unwrap();
        assert_eq!((out.w, out.h), (100, 100));
        assert_eq!(px(&out, 70, 10), [255, 0, 0]);
        assert_eq!(px(&out, 90, 90), [255, 255, 255], "the screenshot survives Direct2D");
        let hl = px(&out, 20, 50);
        assert!(hl[0] == 255 && (150..170).contains(&hl[1]));
    }

    #[test]
    fn blur_removes_detail() {
        let mut shot = white(64, 64);
        for (i, p) in shot.bgra.chunks_exact_mut(4).enumerate() {
            let v = if (i % 64 + i / 64) % 2 == 0 { 0 } else { 255 };
            p.copy_from_slice(&[v, v, v, 255]);
        }
        let area = Area::new(8, 8, 40, 40);
        let cells = shot.pixelated(area, 16).unwrap();
        let out = render(&shot, shot.area(), &[Shape::Blur { area, cells, block: 16 }], None).unwrap();
        for y in 8..48 {
            for x in 8..48 {
                assert_eq!(px(&out, x, y), [127, 127, 127]);
            }
        }
        assert_ne!(px(&out, 7, 7), [127, 127, 127]);
        assert_ne!(px(&out, 48, 48), [127, 127, 127]);
    }

    #[test]
    fn beautified_output_is_padded_and_opaque() {
        let shot = white(120, 90);
        let frame = beautify::frame(120, 90, &beautify::STYLES[0]);
        let out = render(&shot, shot.area(), &[], Some(&frame)).unwrap();
        let pad = beautify::padding(120, 90);
        assert_eq!((out.w, out.h), (120 + pad * 2, 90 + pad * 2));
        assert_eq!(px(&out, out.w / 2, out.h / 2), [255, 255, 255]);
        assert_ne!(px(&out, pad, pad), [255, 255, 255]);
        assert!(out.bgra.chunks_exact(4).all(|p| p[3] == 255));
    }
}
