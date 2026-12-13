// SPDX-License-Identifier: GPL-3.0-or-later
//! Art direction D's palette ("luminous tabletop, 3D units"; docs/art).
//! Player colours always come with a claim pattern, so colour is never the
//! only cue.

use bevy::prelude::*;

pub const BG: Color = Color::srgb(0.039, 0.059, 0.118); // #0A0F1E
pub const BOARD: Color = Color::srgb(0.067, 0.102, 0.188); // #111A30
pub const GRID: Color = Color::srgb(0.145, 0.192, 0.310); // #25314F
pub const STEEL: Color = Color::srgb(0.435, 0.486, 0.588); // #6F7C96
pub const STEEL2: Color = Color::srgb(0.302, 0.345, 0.439); // #4D5870
pub const DARKM: Color = Color::srgb(0.110, 0.133, 0.196); // #1C2232
pub const HULL: Color = Color::srgb(0.42, 0.47, 0.56);
pub const ICE: Color = Color::srgb(0.75, 0.94, 1.0); // #BFEFFF
pub const TEXT: Color = Color::srgb(0.933, 0.949, 0.980); // #EEF2FA
pub const MUTED: Color = Color::srgb(0.639, 0.686, 0.796); // #A3AFCB
pub const DANGER: Color = Color::srgb(1.0, 0.36, 0.23);

/// Sixteen player colours, the first three as in the sketches.
const TEAM: [u32; 16] = [
    0xF2A93B, 0x3CC8E8, 0xE05AA8, 0x7BD65B, 0x8B7CF6, 0xF26D5B, 0xE8E05A, 0x5B8DF6, 0x2BB39A,
    0xD98BE8, 0xB5D93B, 0xF28FB0, 0xE8ECF4, 0xC9A27A, 0xA0B4FF, 0xFF8A3D,
];

pub fn team(p: u16) -> Color {
    let c = TEAM[usize::from(p) % TEAM.len()];
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub fn team_srgba(p: u16) -> [u8; 3] {
    let c = TEAM[usize::from(p) % TEAM.len()];
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// Claim patterns, cycled with the colour: diamond, stripes, dots, cross.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Diamond,
    Stripes,
    Dots,
    Cross,
}

pub fn pattern(p: u16) -> Pattern {
    match p % 4 {
        0 => Pattern::Diamond,
        1 => Pattern::Stripes,
        2 => Pattern::Dots,
        _ => Pattern::Cross,
    }
}

/// Emissive version of a colour, `k` times as bright (for bloom).
pub fn glow(c: Color, k: f32) -> LinearRgba {
    let l = c.to_linear();
    LinearRgba::rgb(l.red * k, l.green * k, l.blue * k)
}
