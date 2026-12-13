// SPDX-License-Identifier: GPL-3.0-or-later
//! Board geometry. A board of `w x h` cells has `(w+1) x (h+1)` lattice points.
//! Cell `(x, y)` has corners `(x, y)`, `(x+1, y)`, `(x, y+1)` and `(x+1, y+1)`.
//! Continuous positions use fixed-point units: [`UNIT`] per cell edge, with the
//! lattice point `(x, y)` at `(x * UNIT, y * UNIT)`.

pub type PlayerId = u16;

/// Fixed-point units per cell edge.
pub const UNIT: i32 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
}

pub const fn pt(x: u16, y: u16) -> Point {
    Point { x, y }
}

pub const fn cell(x: u16, y: u16) -> Cell {
    Cell { x, y }
}

impl Point {
    pub fn pos(self) -> Pos {
        Pos {
            x: i32::from(self.x) * UNIT,
            y: i32::from(self.y) * UNIT,
        }
    }
}

impl Cell {
    pub fn centre(self) -> Pos {
        Pos {
            x: i32::from(self.x) * UNIT + UNIT / 2,
            y: i32::from(self.y) * UNIT + UNIT / 2,
        }
    }
    pub fn corners(self) -> [Point; 4] {
        let (x, y) = (self.x, self.y);
        [pt(x, y), pt(x + 1, y), pt(x, y + 1), pt(x + 1, y + 1)]
    }
}

/// A continuous position in fixed-point units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub fn dist2(self, o: Pos) -> i64 {
        let dx = i64::from(self.x - o.x);
        let dy = i64::from(self.y - o.y);
        dx * dx + dy * dy
    }

    /// Move towards `to` by at most `step` units. Integer-only, so it gives
    /// the same result on every platform.
    pub fn step_towards(self, to: Pos, step: i32) -> Pos {
        let d2 = self.dist2(to);
        let step64 = i64::from(step);
        if d2 <= step64 * step64 {
            return to;
        }
        let d = (d2 as u64).isqrt() as i64;
        Pos {
            x: self.x + ((i64::from(to.x - self.x) * step64) / d) as i32,
            y: self.y + ((i64::from(to.y - self.y) * step64) / d) as i32,
        }
    }

    pub fn cell(self) -> Cell {
        Cell {
            x: (self.x / UNIT) as u16,
            y: (self.y / UNIT) as u16,
        }
    }
}
