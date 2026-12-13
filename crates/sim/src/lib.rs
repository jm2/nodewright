// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless, deterministic rules for the successor game (Nodewright).
//! No I/O, no engine, no floating point (ADR 0002, ADR 0003).

pub mod ascii;
pub mod geom;
pub mod hash;
pub mod maps;
pub mod rng;
pub mod ruleset;
pub mod world;

pub use geom::{Cell, PlayerId, Point, Pos, cell, pt};
pub use ruleset::{DroneKind, Ruleset, WinRules};
pub use world::{Command, Event, NodeState, Reject, WinBy, World};
