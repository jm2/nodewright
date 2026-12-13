// SPDX-License-Identifier: GPL-3.0-or-later
//! ASCII debug view. Lattice points: `.` empty, a player's letter for a
//! powered node (`A`, `B`, ...), lower case for unpowered, `*` for dark.
//! `---` and `|` mark walls (an edge between two powered nodes of the same
//! player). Cells show a drone (`r`, `l`, `s`, lower case = the first drone in
//! the cell), else the owner's digit (player id mod 10), else `$` for a shard,
//! else blank.

use crate::geom::{Point, cell, pt};
use crate::ruleset::DroneKind;
use crate::world::{NodeState, World};

fn letter(owner: u16, upper: bool) -> char {
    let base = if upper { b'A' } else { b'a' };
    char::from(base + (owner % 26) as u8)
}

pub fn render(w: &World) -> String {
    let wall = |a: Point, b: Point| match (w.node(a), w.node(b)) {
        (Some(x), Some(y)) => {
            x.owner == y.owner && x.state == NodeState::Powered && y.state == NodeState::Powered
        }
        _ => false,
    };
    let mut out = String::new();
    for y in 0..=w.h {
        for x in 0..=w.w {
            let p = pt(x, y);
            out.push(match w.node(p) {
                None => '.',
                Some(s) => match s.state {
                    NodeState::Powered => letter(s.owner, true),
                    NodeState::Unpowered => letter(s.owner, false),
                    NodeState::Dark => '*',
                },
            });
            if x < w.w {
                out.push_str(if wall(p, pt(x + 1, y)) { "---" } else { "   " });
            }
        }
        out.push('\n');
        if y == w.h {
            break;
        }
        for x in 0..=w.w {
            out.push(if wall(pt(x, y), pt(x, y + 1)) {
                '|'
            } else {
                ' '
            });
            if x < w.w {
                let c = cell(x, y);
                let drone = w.drones.iter().find(|d| d.pos.cell() == c);
                let ch = match (drone, w.owner(c)) {
                    (Some(d), _) => match d.kind {
                        DroneKind::Rigger => 'r',
                        DroneKind::Lancer => 'l',
                        DroneKind::Sapper => 's',
                    },
                    (None, Some(o)) => char::from(b'0' + (o % 10) as u8),
                    (None, None) if w.shard_at(c) => '$',
                    (None, None) => ' ',
                };
                out.push(' ');
                out.push(ch);
                out.push(' ');
            }
        }
        out.push('\n');
    }
    out
}
