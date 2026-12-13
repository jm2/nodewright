// SPDX-License-Identifier: GPL-3.0-or-later
//! Start positions. Cores are spread evenly around a square ring inset from
//! the board edge, which works for any player count.

use crate::geom::{Cell, cell};

/// Top-left cells for `n` cores of edge `cs` on a `w x h` board.
pub fn ring_starts(w: u16, h: u16, n: u16, cs: u16) -> Vec<Cell> {
    let m = (w.min(h) / 8).max(1);
    let (x0, y0) = (m, m);
    let (x1, y1) = (w - m - cs, h - m - cs);
    let (sw, sh) = (u32::from(x1 - x0), u32::from(y1 - y0));
    let perim = 2 * (sw + sh);
    (0..u32::from(n))
        .map(|k| {
            // Start at the top-left corner and walk clockwise; with even n
            // this puts opponents opposite each other.
            let mut d = k * perim / u32::from(n);
            if d < sw {
                return cell(x0 + d as u16, y0);
            }
            d -= sw;
            if d < sh {
                return cell(x1, y0 + d as u16);
            }
            d -= sh;
            if d < sw {
                return cell(x1 - d as u16, y1);
            }
            d -= sw;
            cell(x0, y1 - d as u16)
        })
        .collect()
}
