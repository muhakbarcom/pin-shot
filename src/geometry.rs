//! Integer pixel rectangles plus selection moving and resizing.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Self {
        Self::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom()
    }

    pub fn inflate(&self, by: i32) -> Self {
        Self::new(self.x - by, self.y - by, self.w + by * 2, self.h + by * 2)
    }

    pub fn intersect(&self, o: &Self) -> Option<Self> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = (self.right().min(o.right()), self.bottom().min(o.bottom()));
        (r > x && b > y).then(|| Self::new(x, y, r - x, b - y))
    }

    /// Moves the area, without resizing it, so that it stays inside `outer` when it fits.
    pub fn keep_inside(&self, outer: &Self) -> Self {
        let x = self.x.min(outer.right() - self.w).max(outer.x);
        let y = self.y.min(outer.bottom() - self.h).max(outer.y);
        Self::new(x, y, self.w, self.h)
    }

    /// Finds the resize handle near `p`: -1, 0 or 1 per axis, (0, 0) excluded.
    pub fn handle_at(&self, p: (i32, i32), reach: i32) -> Option<(i32, i32)> {
        if !self.inflate(reach).contains(p) {
            return None;
        }
        let side = |v: i32, lo: i32, hi: i32| {
            if (v - hi).abs() <= reach {
                1
            } else if (v - lo).abs() <= reach {
                -1
            } else {
                0
            }
        };
        let h = (side(p.0, self.x, self.right()), side(p.1, self.y, self.bottom()));
        (h != (0, 0)).then_some(h)
    }

    /// Drags the edges chosen by `handle` to `p`. Crossing the opposite edge flips the area.
    pub fn resized(&self, handle: (i32, i32), p: (i32, i32)) -> Self {
        let axis = |side: i32, lo: i32, hi: i32, v: i32| match side {
            -1 => (v, hi),
            1 => (lo, v),
            _ => (lo, hi),
        };
        let (x0, x1) = axis(handle.0, self.x, self.right(), p.0);
        let (y0, y1) = axis(handle.1, self.y, self.bottom(), p.1);
        Self::from_points((x0, y0), (x1, y1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_in_any_order_make_the_same_area() {
        let want = Area::new(10, 20, 30, 40);
        assert_eq!(Area::from_points((10, 20), (40, 60)), want);
        assert_eq!(Area::from_points((40, 60), (10, 20)), want);
        assert_eq!(Area::from_points((40, 20), (10, 60)), want);
    }

    #[test]
    fn intersect_handles_negative_monitor_coordinates() {
        let left = Area::new(-1920, 0, 1920, 1080);
        assert_eq!(Area::new(-100, 10, 200, 50).intersect(&left), Some(Area::new(-100, 10, 100, 50)));
        assert_eq!(Area::new(0, 0, 10, 10).intersect(&left), None);
    }

    #[test]
    fn keep_inside_moves_but_never_resizes() {
        let outer = Area::new(0, 0, 100, 100);
        assert_eq!(Area::new(90, -5, 20, 20).keep_inside(&outer), Area::new(80, 0, 20, 20));
    }

    #[test]
    fn handles_and_flipping() {
        let a = Area::new(100, 100, 200, 100);
        assert_eq!(a.handle_at((101, 99), 6), Some((-1, -1)));
        assert_eq!(a.handle_at((200, 200), 6), Some((0, 1)));
        assert_eq!(a.handle_at((200, 150), 6), None);
        assert_eq!(a.handle_at((50, 100), 6), None);
        assert_eq!(a.resized((1, 0), (50, 0)), Area::new(50, 100, 50, 100));
    }
}
