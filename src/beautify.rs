//! One-click presentation frame: gradient background, soft shadow and rounded corners.

use crate::{geometry::Area, image::Image};

pub struct Style {
    pub name: &'static str,
    from: [f32; 3],
    to: [f32; 3],
}

pub const STYLES: [Style; 4] = [
    Style { name: "Ocean", from: [37.0, 99.0, 235.0], to: [34.0, 211.0, 238.0] },
    Style { name: "Sunset", from: [244.0, 63.0, 94.0], to: [251.0, 191.0, 36.0] },
    Style { name: "Forest", from: [5.0, 122.0, 85.0], to: [163.0, 230.0, 53.0] },
    Style { name: "Graphite", from: [31.0, 41.0, 55.0], to: [107.0, 114.0, 128.0] },
];

pub fn padding(w: i32, h: i32) -> i32 {
    (w.max(h) * 7 / 100).clamp(28, 110)
}

pub fn radius(w: i32, h: i32) -> i32 {
    (w.min(h) / 20).clamp(6, 16).min(w.min(h) / 2)
}

/// Signed distance from a pixel centre to a rounded rectangle; negative means inside.
fn distance(x: i32, y: i32, r: Area, radius: f32) -> f32 {
    let (hw, hh) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
    let qx = (x as f32 + 0.5 - r.x as f32 - hw).abs() - hw + radius;
    let qy = (y as f32 + 0.5 - r.y as f32 - hh).abs() - hh + radius;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

/// Builds the gradient and shadow that go behind a `w` x `h` screenshot.
pub fn frame(w: i32, h: i32, style: &Style) -> Image {
    let pad = padding(w, h);
    let rad = radius(w, h) as f32;
    let mut out = Image::new(w + pad * 2, h + pad * 2);
    let shadow = Area::new(pad, pad + pad / 6, w, h);
    let spread = pad as f32 * 0.95;
    let (gw, gh) = (out.w as f32, out.h as f32);
    let width = out.w as usize;
    for (i, px) in out.bgra.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % width) as i32, (i / width) as i32);
        let t = (x as f32 / gw + y as f32 / gh) / 2.0;
        let fall = (1.0 - distance(x, y, shadow, rad) / spread).clamp(0.0, 1.0);
        let light = 1.0 - 0.38 * fall * fall * fall;
        for c in 0..3 {
            px[2 - c] = ((style.from[c] + (style.to[c] - style.from[c]) * t) * light).round() as u8;
        }
        px[3] = 255;
    }
    out
}

/// Rounds the corners of the screenshot at `shot` by blending `frame`, placed at `at`, back over them.
pub fn round_corners(dst: &mut [u8], dst_w: i32, dst_h: i32, shot: Area, frame: &Image, at: (i32, i32)) {
    let r = radius(shot.w, shot.h);
    for cy in [shot.y, shot.bottom() - r] {
        for cx in [shot.x, shot.right() - r] {
            let Some(vis) = Area::new(cx, cy, r, r).intersect(&Area::new(0, 0, dst_w, dst_h)) else { continue };
            for y in vis.y..vis.bottom() {
                for x in vis.x..vis.right() {
                    let back = (distance(x, y, shot, r as f32) + 0.5).clamp(0.0, 1.0);
                    let d = (y as usize * dst_w as usize + x as usize) * 4;
                    let f = ((y - at.1) as usize * frame.w as usize + (x - at.0) as usize) * 4;
                    for c in 0..3 {
                        let (a, b) = (dst[d + c] as f32, frame.bgra[f + c] as f32);
                        dst[d + c] = (a + (b - a) * back).round() as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_is_opaque_and_darker_near_the_shot() {
        let f = frame(300, 200, &STYLES[0]);
        let pad = padding(300, 200);
        assert_eq!((f.w, f.h), (300 + pad * 2, 200 + pad * 2));
        assert!(f.bgra.chunks_exact(4).all(|p| p[3] == 255));
        let blue = |x: i32, y: i32| f.bgra[(y * f.w + x) as usize * 4];
        assert!(blue(f.w / 2, pad + 201) < blue(f.w / 2, f.h - 1));
    }

    #[test]
    fn corners_show_the_frame_but_edges_and_centre_do_not() {
        let f = frame(100, 80, &STYLES[1]);
        let pad = padding(100, 80);
        let shot = Area::new(pad, pad, 100, 80);
        let mut dst = Image { w: f.w, h: f.h, bgra: vec![9; f.bgra.len()] };
        round_corners(&mut dst.bgra, f.w, f.h, shot, &f, (0, 0));
        let at = |x: i32, y: i32| (y * f.w + x) as usize * 4;
        for (x, y) in [(pad, pad), (pad + 99, pad), (pad, pad + 79), (pad + 99, pad + 79)] {
            let i = at(x, y);
            assert_eq!(dst.bgra[i..i + 3], f.bgra[i..i + 3]);
        }
        assert_eq!(dst.bgra[at(pad + 50, pad)], 9);
        assert_eq!(dst.bgra[at(pad + 50, pad + 40)], 9);
    }

    #[test]
    fn tiny_and_offscreen_shots_do_not_panic() {
        let f = frame(1, 1, &STYLES[2]);
        let mut dst = Image::new(5, 5);
        round_corners(&mut dst.bgra, 5, 5, Area::new(-3, -3, 1, 1), &f, (-31, -31));
        let f = frame(200, 200, &STYLES[2]);
        let p = padding(200, 200);
        round_corners(&mut dst.bgra, 5, 5, Area::new(-3, -3, 200, 200), &f, (-3 - p, -3 - p));
    }
}
