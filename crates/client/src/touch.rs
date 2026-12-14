// SPDX-License-Identifier: GPL-3.0-or-later
//! Touch screens: fingers become the actions the mouse gives.
//!
//! - A tap acts where it lands: places a node, launches a drone, gives an
//!   order, presses a button.
//! - A long press gives a drone order even over your own territory (as
//!   Shift-click does).
//! - One finger dragging lays a chain of nodes with the node tool, and pans
//!   the view with any other.
//! - Two fingers pan, pinch to zoom and twist to rotate.
//!
//! A gesture that starts on the HUD belongs to the HUD: the board ignores it.

use std::f32::consts::{PI, TAU};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;

use crate::input::{Pointer, Tool};

/// How far (logical px) a finger can wander and still tap.
pub const SLOP: f32 = 12.0;
/// How long (s) a still finger takes to become a long press.
pub const LONG_PRESS: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    /// One finger down, not moved yet: a tap or a long press so far.
    Pending { start: Vec2, at: f32 },
    /// One finger laying a node chain.
    Act,
    /// One finger panning.
    Pan,
    /// Two fingers on the view.
    Two,
    /// Done (or the HUD's): wait for every finger to lift.
    Spent,
}

/// This frame's touch actions, for the camera and the pointer.
#[derive(Resource, Default, Debug, Clone)]
pub struct Gestures {
    phase: Phase,
    last: Vec<(u64, Vec2)>,
    /// A finger has touched the screen at some point: show touch hints.
    pub seen: bool,
    /// Screen movement the view should follow (logical px).
    pub pan: Vec2,
    /// Pinch: new finger distance over the old (1 for none).
    pub zoom: f32,
    /// Twist in radians, clockwise on screen.
    pub twist: f32,
    /// Where two fingers are, to zoom about.
    pub centre: Option<Vec2>,
    /// A tap, where it landed.
    pub tap: Option<Vec2>,
    /// A long press, where.
    pub long_press: Option<Vec2>,
    /// The acting finger, for the preview and node chains.
    pub point: Option<Vec2>,
    /// The acting finger is down (as the left button held).
    pub held: bool,
}

impl Gestures {
    /// One frame: the fingers down now (sorted by id), fingers that touched
    /// and lifted within this frame (start and end), the time in seconds,
    /// whether one finger acts (node chains) rather than pans, and whether
    /// a new gesture starts on the HUD.
    pub fn update(
        &mut self,
        fingers: &[(u64, Vec2)],
        flicked: &[(Vec2, Vec2)],
        now: f32,
        drag_acts: bool,
        on_hud: impl Fn(Vec2) -> bool,
    ) {
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
        self.twist = 0.0;
        self.centre = None;
        self.tap = None;
        self.long_press = None;
        self.point = None;
        self.held = false;
        if !fingers.is_empty() || !flicked.is_empty() {
            self.seen = true;
        }
        let prev = |id: u64| self.last.iter().find(|f| f.0 == id).map(|f| f.1);

        match (self.phase, fingers) {
            (Phase::Idle, []) => {
                // Down and up between two frames: still a tap.
                if let Some(&(start, end)) = flicked.first()
                    && start.distance(end) <= SLOP
                    && !on_hud(start)
                {
                    self.tap = Some(end);
                }
            }
            (Phase::Pending { at, .. }, []) => {
                if now - at < LONG_PRESS {
                    self.tap = self.last.first().map(|f| f.1);
                }
                self.phase = Phase::Idle;
            }
            (_, []) => self.phase = Phase::Idle,
            (Phase::Idle, [(_, p)]) => {
                if on_hud(*p) {
                    self.phase = Phase::Spent;
                } else {
                    self.phase = Phase::Pending { start: *p, at: now };
                    self.point = Some(*p);
                }
            }
            (Phase::Pending { start, at }, [(_, p)]) => {
                if p.distance(start) > SLOP {
                    if drag_acts {
                        // The chain starts where the finger went down.
                        self.phase = Phase::Act;
                        self.point = Some(start);
                        self.held = true;
                    } else {
                        self.phase = Phase::Pan;
                        self.pan = *p - start;
                    }
                } else if now - at >= LONG_PRESS {
                    self.long_press = Some(*p);
                    self.phase = Phase::Spent;
                } else {
                    self.point = Some(*p);
                }
            }
            (Phase::Act, [(_, p)]) => {
                self.point = Some(*p);
                self.held = true;
            }
            (Phase::Pan, [(id, p)]) => {
                if let Some(q) = prev(*id) {
                    self.pan = *p - q;
                }
            }
            // A second finger lifted: don't let the other one tap or pan.
            (Phase::Two, [_]) => self.phase = Phase::Spent,
            (Phase::Spent, [_]) => {}
            (phase, [(ia, a), (ib, b), ..]) => {
                if phase == Phase::Idle && on_hud(*a) {
                    self.phase = Phase::Spent;
                } else if phase == Phase::Spent {
                } else if let (Phase::Two, Some(pa), Some(pb)) = (phase, prev(*ia), prev(*ib)) {
                    let (m0, m1) = ((pa + pb) / 2.0, (*a + *b) / 2.0);
                    self.pan = m1 - m0;
                    let (d0, d1) = (pa.distance(pb), a.distance(*b));
                    if d0 > 1.0 && d1 > 1.0 {
                        self.zoom = d1 / d0;
                    }
                    let (v0, v1) = (pb - pa, *b - *a);
                    let mut turn = v1.y.atan2(v1.x) - v0.y.atan2(v0.x);
                    if turn > PI {
                        turn -= TAU;
                    } else if turn < -PI {
                        turn += TAU;
                    }
                    self.twist = turn;
                    self.centre = Some(m1);
                } else {
                    // Fingers changed: start measuring from here.
                    self.phase = Phase::Two;
                }
            }
        }
        self.last = fingers.to_vec();
    }

    /// A finger is acting on the board: the pointer follows it, not the mouse.
    pub fn pointing(&self) -> bool {
        self.point.is_some() || self.tap.is_some() || self.long_press.is_some()
    }

    /// Where the pointer is, for a touch.
    pub fn at(&self) -> Option<Vec2> {
        self.tap.or(self.long_press).or(self.point)
    }
}

/// Feeds the touches into [`Gestures`] each frame.
pub fn read(
    mut g: ResMut<Gestures>,
    touches: Res<Touches>,
    time: Res<Time>,
    ptr: Res<Pointer>,
    window: Query<&Window, With<PrimaryWindow>>,
    hud: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<Hovered>>,
) {
    let mut fingers: Vec<(u64, Vec2)> = touches.iter().map(|t| (t.id(), t.position())).collect();
    fingers.sort_by_key(|f| f.0);
    let flicked: Vec<(Vec2, Vec2)> = touches
        .iter_just_released()
        .filter(|t| !g.last.iter().any(|f| f.0 == t.id()))
        .map(|t| (t.start_position(), t.position()))
        .collect();
    // HUD layout is in physical pixels; touches are logical.
    let scale = window.single().map_or(1.0, |w| w.scale_factor());
    let on_hud = |p: Vec2| {
        hud.iter()
            .any(|(n, t, v)| v.get() && n.contains_point(*t, p * scale))
    };
    g.update(
        &fingers,
        &flicked,
        time.elapsed_secs(),
        ptr.tool == Tool::Node,
        on_hud,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Plays frames of finger positions through a recogniser.
    fn play(drag_acts: bool, frames: &[&[(u64, Vec2)]]) -> Vec<Gestures> {
        let mut g = Gestures::default();
        let mut out = Vec::new();
        for (i, f) in frames.iter().enumerate() {
            g.update(f, &[], i as f32 * DT, drag_acts, |_| false);
            out.push(g.clone());
        }
        out
    }

    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn a_quick_still_touch_taps_where_it_lifted() {
        let f = play(
            false,
            &[&[(1, at(100.0, 100.0))], &[(1, at(104.0, 101.0))], &[], &[]],
        );
        assert_eq!(f[2].tap, Some(at(104.0, 101.0)));
        assert!(f[..2].iter().all(|g| g.tap.is_none()));
        assert_eq!(f[3].tap, None, "a tap acts once");
        assert_eq!(
            f[0].point,
            Some(at(100.0, 100.0)),
            "the preview follows the finger"
        );
    }

    #[test]
    fn a_touch_inside_one_frame_still_taps() {
        let mut g = Gestures::default();
        g.update(&[], &[(at(5.0, 5.0), at(6.0, 5.0))], 0.0, false, |_| false);
        assert_eq!(g.tap, Some(at(6.0, 5.0)));
        g.update(&[], &[(at(5.0, 5.0), at(6.0, 5.0))], 0.0, false, |p| {
            p.x < 10.0
        });
        assert_eq!(g.tap, None, "not on the HUD");
    }

    #[test]
    fn holding_still_is_a_long_press_and_then_no_tap() {
        let mut g = Gestures::default();
        let mut presses = 0;
        for i in 0..60 {
            g.update(&[(1, at(50.0, 50.0))], &[], i as f32 * DT, false, |_| false);
            presses += usize::from(g.long_press.is_some());
        }
        g.update(&[], &[], 1.0, false, |_| false);
        assert_eq!(presses, 1);
        assert_eq!(g.tap, None);
    }

    #[test]
    fn one_finger_pans_by_its_movement_or_lays_a_chain() {
        let frames: &[&[(u64, Vec2)]] = &[
            &[(1, at(100.0, 100.0))],
            &[(1, at(120.0, 100.0))],
            &[(1, at(130.0, 90.0))],
            &[],
        ];
        let pan = play(false, frames);
        let total: Vec2 = pan.iter().map(|g| g.pan).sum();
        assert_eq!(total, at(30.0, -10.0));
        assert!(pan.iter().all(|g| g.tap.is_none() && !g.held));

        let chain = play(true, frames);
        assert_eq!(
            chain[1].point,
            Some(at(100.0, 100.0)),
            "starts where it went down"
        );
        assert!(chain[1].held && chain[2].held && !chain[3].held);
        assert_eq!(chain[2].point, Some(at(130.0, 90.0)));
        assert!(chain.iter().all(|g| g.pan == Vec2::ZERO && g.tap.is_none()));
    }

    #[test]
    fn two_fingers_pinch_twist_and_pan() {
        let f = play(
            false,
            &[
                &[(1, at(100.0, 100.0)), (2, at(200.0, 100.0))],
                // Spread to twice the distance, turned a quarter, moved right.
                &[(1, at(160.0, 0.0)), (2, at(160.0, 200.0))],
                &[(2, at(160.0, 200.0))],
                &[],
            ],
        );
        assert!((f[1].zoom - 2.0).abs() < 1e-4);
        assert!((f[1].twist - PI / 2.0).abs() < 1e-4);
        assert_eq!(f[1].pan, at(10.0, 0.0));
        assert_eq!(f[1].centre, Some(at(160.0, 100.0)));
        assert!(
            f.iter().all(|g| g.tap.is_none()),
            "lifting one finger isn't a tap"
        );
        assert_eq!(f[2].pan, Vec2::ZERO);
    }

    #[test]
    fn gestures_that_start_on_the_hud_are_left_to_it() {
        let mut g = Gestures::default();
        let hud = |p: Vec2| p.y > 600.0;
        for (i, y) in [650.0, 640.0, 500.0].into_iter().enumerate() {
            g.update(&[(1, at(100.0, y))], &[], i as f32 * DT, false, hud);
            assert_eq!(g.pan, Vec2::ZERO);
            assert_eq!(g.point, None);
        }
        g.update(&[], &[], 0.1, false, hud);
        assert_eq!(g.tap, None);
    }
}
