//! Opaque top-down BGRA images: cropping, copying, pixelating and halving.

use crate::geometry::Area;

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

impl Image {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, bgra: vec![0; w as usize * h as usize * 4] }
    }

    pub fn area(&self) -> Area {
        Area::new(0, 0, self.w, self.h)
    }

    pub fn dimmed(&self) -> Self {
        let mut out = self.clone();
        for px in out.bgra.chunks_exact_mut(4) {
            for c in &mut px[..3] {
                *c = (*c as u16 * 115 / 255) as u8;
            }
        }
        out
    }

    /// Averages `area` into one pixel per `block`. Drawn enlarged, the detail is truly gone.
    pub fn pixelated(&self, area: Area, block: i32) -> Option<Self> {
        let area = area.intersect(&self.area())?;
        let (cols, rows) = ((area.w + block - 1) / block, (area.h + block - 1) / block);
        let mut out = Self::new(cols, rows);
        for row in 0..rows {
            for col in 0..cols {
                let cell = Area::new(area.x + col * block, area.y + row * block, block, block).intersect(&area)?;
                let mut sum = [0u64; 3];
                for y in cell.y..cell.bottom() {
                    let start = (y as usize * self.w as usize + cell.x as usize) * 4;
                    for px in self.bgra[start..start + cell.w as usize * 4].chunks_exact(4) {
                        for c in 0..3 {
                            sum[c] += px[c] as u64;
                        }
                    }
                }
                let n = (cell.w * cell.h) as u64;
                let i = (row * cols + col) as usize * 4;
                for c in 0..3 {
                    out.bgra[i + c] = (sum[c] / n) as u8;
                }
                out.bgra[i + 3] = 255;
            }
        }
        Some(out)
    }

    /// Half-size copy, averaging 2x2 pixels, so small pins stay smooth.
    pub fn halved(&self) -> Self {
        let mut out = Self::new((self.w / 2).max(1), (self.h / 2).max(1));
        for y in 0..out.h {
            for x in 0..out.w {
                let i = (y * out.w + x) as usize * 4;
                for c in 0..4 {
                    let mut sum = 0u16;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(self.w - 1);
                        let sy = (y * 2 + dy).min(self.h - 1);
                        sum += self.bgra[(sy as usize * self.w as usize + sx as usize) * 4 + c] as u16;
                    }
                    out.bgra[i + c] = (sum / 4) as u8;
                }
            }
        }
        out
    }
}

/// Copies `part` of `src` to `at` in a `dst_w` x `dst_h` BGRA buffer, clipped to both images.
pub fn blit(dst: &mut [u8], dst_w: i32, dst_h: i32, src: &Image, part: Area, at: (i32, i32)) {
    let Some(clipped) = part.intersect(&src.area()) else { return };
    let to = Area::new(at.0 + clipped.x - part.x, at.1 + clipped.y - part.y, clipped.w, clipped.h);
    let Some(vis) = to.intersect(&Area::new(0, 0, dst_w, dst_h)) else { return };
    let (sx, sy) = (clipped.x + vis.x - to.x, clipped.y + vis.y - to.y);
    let bytes = vis.w as usize * 4;
    for row in 0..vis.h {
        let s = ((sy + row) as usize * src.w as usize + sx as usize) * 4;
        let d = ((vis.y + row) as usize * dst_w as usize + vis.x as usize) * 4;
        dst[d..d + bytes].copy_from_slice(&src.bgra[s..s + bytes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(w: i32, h: i32) -> Image {
        let mut img = Image::new(w, h);
        for (i, px) in img.bgra.chunks_exact_mut(4).enumerate() {
            px.copy_from_slice(&[i as u8, 0, 0, 255]);
        }
        img
    }

    #[test]
    fn blit_clips_on_every_side() {
        let src = numbered(4, 4);
        let mut dst = Image::new(3, 3);
        blit(&mut dst.bgra, 3, 3, &src, src.area(), (-2, -2));
        assert_eq!(dst.bgra[0], 10);
        assert_eq!(dst.bgra[4], 11);
        assert_eq!(dst.bgra[8 + 3], 0, "outside the source stays untouched");
        blit(&mut dst.bgra, 3, 3, &src, Area::new(-1, -1, 9, 9), (0, 0));
        assert_eq!(dst.bgra[(3 + 1) * 4], 0, "source pixel 0 lands at 1,1");
        assert_eq!(dst.bgra[(3 + 2) * 4], 1);
        blit(&mut dst.bgra, 3, 3, &src, src.area(), (50, 50));
    }

    #[test]
    fn pixelate_averages_and_covers_partial_blocks() {
        let mut img = Image::new(5, 2);
        for (i, px) in img.bgra.chunks_exact_mut(4).enumerate() {
            let v = if i % 5 < 2 { 100 } else { 200 };
            px.copy_from_slice(&[v, v, v, 255]);
        }
        let p = img.pixelated(img.area(), 2).unwrap();
        assert_eq!((p.w, p.h), (3, 1));
        assert_eq!([p.bgra[0], p.bgra[4], p.bgra[8]], [100, 200, 200]);
        assert!(img.pixelated(Area::new(50, 50, 5, 5), 2).is_none());
    }

    #[test]
    fn halving_never_reaches_zero() {
        let p = numbered(1, 5).halved();
        assert_eq!((p.w, p.h), (1, 2));
    }
}
