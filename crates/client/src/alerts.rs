// SPDX-License-Identifier: GPL-3.0-or-later
//! Alerts (design §6): one of your nodes being sapped, or your core losing
//! integrity. Each pings on the minimap, and while it's off screen a badge
//! at the screen's edge points to it; pressing the badge takes the view
//! there. The sounds for the same things are in sound.rs.

use std::collections::HashMap;

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::{Activate, Button, observe};
use bevy::window::PrimaryWindow;
use proto::Mirror;
use sim::PlayerId;

use crate::camera::{MainCamera, Rig};
use crate::menu::Screen;
use crate::palette;
use crate::session::{Session, Status};
use crate::{TOUCH_TARGET, touch_ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Node,
    Core,
}

#[derive(Clone, Copy, Debug)]
pub struct Alert {
    pub kind: Kind,
    /// On the board, in cell units.
    pub at: Vec2,
    /// When it was raised and when it was last seen to be happening (s).
    pub since: f64,
    pub seen: f64,
}

/// How long an alert stays after the last sign of trouble (s).
const LINGER: f64 = 4.0;
/// Trouble this close (cells) to an alert of the same kind is that alert.
const NEAR: f32 = 5.0;
/// Edge badges at most; the core's come first, then the newest.
const BADGES: usize = 6;

#[derive(Resource, Default)]
pub struct Alerts {
    pub list: Vec<Alert>,
    /// Your nodes being sapped, by point index, and how far along.
    sap: HashMap<usize, u8>,
    integrity: Option<i32>,
    rev: u64,
    /// Where each edge badge points, for pressing it.
    shown: [Option<Vec2>; BADGES],
}

impl Alerts {
    /// Looks for new trouble in the latest state of the match.
    pub fn observe(&mut self, m: &Mirror, me: PlayerId, rev: u64, now: f64) {
        if let Some(p) = m.players.get(usize::from(me)) {
            if p.alive && self.integrity.is_some_and(|i| p.integrity < i) {
                let half = f32::from(sim::Ruleset::default().core_size) / 2.0;
                let at = Vec2::new(f32::from(p.core.0), f32::from(p.core.1)) + half;
                self.raise(Kind::Core, at, now);
            }
            self.integrity = Some(p.integrity);
        }
        // Sapping shows as a node's progress growing; it only changes with
        // the board's structure.
        if rev != self.rev {
            self.rev = rev;
            let stride = usize::from(m.w) + 1;
            let mut sap = HashMap::new();
            for (i, n) in m.nodes.iter().enumerate() {
                let Some(n) = n else { continue };
                if n.owner != me || n.sap == 0 || n.state == 2 {
                    continue;
                }
                sap.insert(i, n.sap);
                if self.sap.get(&i).is_none_or(|&before| n.sap > before) {
                    let at = Vec2::new((i % stride) as f32, (i / stride) as f32);
                    self.raise(Kind::Node, at, now);
                }
            }
            self.sap = sap;
        }
        self.list.retain(|a| now - a.seen < LINGER);
    }

    fn raise(&mut self, kind: Kind, at: Vec2, now: f64) {
        match self
            .list
            .iter_mut()
            .find(|a| a.kind == kind && a.at.distance(at) < NEAR)
        {
            Some(a) => a.seen = now,
            None => self.list.push(Alert {
                kind,
                at,
                since: now,
                seen: now,
            }),
        }
    }

    /// The alerts worth a badge: the core's first, then the newest.
    fn ranked(&self) -> Vec<Alert> {
        let mut v = self.list.clone();
        v.sort_by(|a, b| {
            (b.kind == Kind::Core)
                .cmp(&(a.kind == Kind::Core))
                .then(b.since.total_cmp(&a.since))
        });
        v.truncate(BADGES);
        v
    }
}

/// Keeps the alerts up to date; there are none outside a match.
pub fn watch(s: Res<Session>, screen: Res<Screen>, time: Res<Time>, mut alerts: ResMut<Alerts>) {
    match (s.you(), s.mirror.as_ref()) {
        (Some(me), Some(m)) if *screen == Screen::Game && s.status == Status::Playing => {
            alerts.observe(m, me, s.structure_rev, time.elapsed_secs_f64());
        }
        _ => {
            if !alerts.list.is_empty() || alerts.integrity.is_some() {
                *alerts = Alerts::default();
            }
        }
    }
}

/// A 0–1 pulse, once every 0.8 s from when the alert was raised.
pub fn pulse(a: &Alert, now: f64) -> f32 {
    ((now - a.since) / 0.8).fract() as f32
}

fn colour(kind: Kind) -> Color {
    match kind {
        Kind::Core => palette::DANGER,
        Kind::Node => Color::srgb(1.0, 0.72, 0.30),
    }
}

#[derive(Component)]
pub struct BadgeLayer;
#[derive(Component)]
pub struct Badge(usize);
#[derive(Component)]
pub struct BadgeArrow(usize);
#[derive(Component)]
pub struct BadgeText(usize);

fn badge_size() -> f32 {
    if touch_ui() { TOUCH_TARGET } else { 40.0 }
}
const BORDER: f32 = 2.0;
/// The arrow: a triangle this long, on a base twice `ARROW_HALF`.
const ARROW: f32 = 10.0;
const ARROW_HALF: f32 = 7.0;

/// A triangle pointing right: a node with no inside and only its left
/// border coloured (the UI shader gives each pixel to its nearest border).
fn arrow_colour(c: Color) -> BorderColor {
    BorderColor {
        left: c,
        top: Color::NONE,
        right: Color::NONE,
        bottom: Color::NONE,
    }
}

/// The layer the edge badges sit in, the size of the HUD.
pub fn spawn(commands: &mut Commands) -> Entity {
    let size = badge_size();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                top: px(0),
                right: px(0),
                bottom: px(0),
                ..default()
            },
            Pickable::IGNORE,
            BadgeLayer,
        ))
        .with_children(|l| {
            for i in 0..BADGES {
                l.spawn((
                    Button,
                    Hovered::default(),
                    observe(
                        move |_: On<Activate>, alerts: Res<Alerts>, mut rig: ResMut<Rig>| {
                            if let Some(at) = alerts.shown[i] {
                                rig.go_to(at);
                            }
                        },
                    ),
                    Node {
                        position_type: PositionType::Absolute,
                        width: px(size),
                        height: px(size),
                        border: UiRect::all(px(BORDER)),
                        border_radius: BorderRadius::all(px(size / 2.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.06, 0.12, 0.88)),
                    BorderColor::all(colour(Kind::Node)),
                    Badge(i),
                ))
                .with_children(|b| {
                    b.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            width: px(ARROW),
                            height: px(2.0 * ARROW_HALF),
                            border: UiRect {
                                left: px(ARROW),
                                right: px(0),
                                top: px(ARROW_HALF),
                                bottom: px(ARROW_HALF),
                            },
                            ..default()
                        },
                        arrow_colour(colour(Kind::Node)),
                        UiTransform::default(),
                        Pickable::IGNORE,
                        BadgeArrow(i),
                    ));
                    b.spawn((
                        Text::new(""),
                        TextFont {
                            font_size: FontSize::Px(11.0),
                            ..default()
                        },
                        TextColor(palette::TEXT),
                        Pickable::IGNORE,
                        BadgeText(i),
                    ));
                });
            }
        })
        .id()
}

/// Where on the edge of `size` (less the margins: left, top, right,
/// bottom) a badge goes to point from the centre along `dir`.
pub fn edge_spot(size: Vec2, margins: [f32; 4], dir: Vec2) -> Vec2 {
    let [l, t, r, b] = margins;
    let lo = Vec2::new(l, t);
    let hi = (size - Vec2::new(r, b)).max(lo);
    let c = (lo + hi) / 2.0;
    let half = (hi - lo) / 2.0;
    let d = dir.normalize_or(Vec2::Y);
    let tx = if d.x.abs() > 1e-6 {
        half.x / d.x.abs()
    } else {
        f32::INFINITY
    };
    let ty = if d.y.abs() > 1e-6 {
        half.y / d.y.abs()
    } else {
        f32::INFINITY
    };
    c + d * tx.min(ty)
}

/// Places a badge at the screen's edge for each alert that's off screen.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show(
    mut alerts: ResMut<Alerts>,
    rig: Res<Rig>,
    time: Res<Time>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<&Camera, With<MainCamera>>,
    layer: Query<(&ComputedNode, &UiGlobalTransform), With<BadgeLayer>>,
    mut badges: Query<(&Badge, &mut Node, &mut BorderColor)>,
    mut arrows: Query<(&BadgeArrow, &mut Node, &mut UiTransform, &mut BorderColor), Without<Badge>>,
    mut texts: Query<(&BadgeText, &mut Text)>,
) {
    let now = time.elapsed_secs_f64();
    let sf = window.single().map_or(1.0, |w| w.scale_factor());
    let (Ok(cam), Ok((node, at))) = (camera.single(), layer.single()) else {
        return;
    };
    let eye = GlobalTransform::from(rig.transform());
    // The layer's size and a window point inside it, in UI pixels.
    let ui = node.inverse_scale_factor();
    let size = node.size() * ui;
    let to_layer = |p: Vec2| (at.inverse().transform_point2(p * sf) + node.size() / 2.0) * ui;
    let s = badge_size();
    let m = s / 2.0 + ARROW + 4.0;
    // Clear of the resource strip and the tool tray.
    let margins = [m, m + 44.0, m, m + 72.0];

    let mut shown = [None; BADGES];
    let mut spots: [Option<(Alert, Vec2, Vec2)>; BADGES] = [None; BADGES];
    let mut k = 0;
    for a in alerts.ranked() {
        let world = Vec3::new(a.at.x, 0.0, a.at.y);
        let dir = match cam.world_to_viewport(&eye, world).map(to_layer) {
            Ok(p) => {
                let inside = p.cmpge(Vec2::ZERO).all() && p.cmple(size).all();
                if inside {
                    continue;
                }
                p - size / 2.0
            }
            // Behind the camera: go by the direction across the board.
            Err(_) => {
                let d = a.at - rig.focus;
                let right = Vec2::new(rig.yaw.cos(), -rig.yaw.sin());
                let fwd = Vec2::new(-rig.yaw.sin(), -rig.yaw.cos());
                Vec2::new(d.dot(right), -d.dot(fwd))
            }
        };
        let spot = edge_spot(size, margins, dir);
        shown[k] = Some(a.at);
        spots[k] = Some((a, spot, dir.normalize_or(Vec2::Y)));
        k += 1;
    }
    alerts.shown = shown;

    for (b, mut n, mut border) in &mut badges {
        let want = match spots[b.0] {
            Some((a, spot, _)) => {
                let glow = 0.55 + 0.45 * (1.0 - pulse(&a, now));
                *border = BorderColor::all(colour(a.kind).with_alpha(glow));
                n.left = px(spot.x - s / 2.0);
                n.top = px(spot.y - s / 2.0);
                Display::Flex
            }
            None => Display::None,
        };
        if n.display != want {
            n.display = want;
        }
    }
    for (b, mut n, mut tf, mut border) in &mut arrows {
        let Some((a, _, d)) = spots[b.0] else {
            continue;
        };
        // Inside the badge's border; the arrow starts at its rim and
        // turns (clockwise on screen) to point along `d`.
        let centre = Vec2::splat(s / 2.0 - BORDER);
        let mid = centre + d * (s / 2.0 + ARROW / 2.0 - 1.0);
        n.left = px(mid.x - ARROW / 2.0);
        n.top = px(mid.y - ARROW_HALF);
        tf.rotation = Rot2::radians(d.y.atan2(d.x));
        *border = arrow_colour(colour(a.kind));
    }
    for (b, mut t) in &mut texts {
        let label = match spots[b.0] {
            Some((a, ..)) if a.kind == Kind::Core => "Core",
            Some(_) => "Node",
            None => "",
        };
        if t.0 != label {
            t.0 = label.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::{NodeView, PlayerView};

    fn match_with(me: PlayerId) -> Mirror {
        let mut m = Mirror::new(16, 16);
        m.players.push(PlayerView {
            id: me,
            alive: true,
            energy: 0,
            integrity: 1000,
            cells_owned: 4,
            shards: 0,
            core: (6, 6),
            focus: [None; 3],
        });
        m
    }

    fn sap(m: &mut Mirror, x: u16, y: u16, sap: u8) {
        let i = m.point_index(x, y);
        m.nodes[i] = Some(NodeView {
            owner: 0,
            state: 1,
            power: 255,
            sap,
        });
    }

    #[test]
    fn a_node_being_sapped_raises_one_alert_that_fades_after() {
        let mut m = match_with(0);
        let mut a = Alerts::default();
        a.observe(&m, 0, 1, 0.0);
        assert!(a.list.is_empty());

        sap(&mut m, 2, 3, 10);
        sap(&mut m, 3, 3, 10);
        a.observe(&m, 0, 2, 1.0);
        assert_eq!(a.list.len(), 1, "neighbours are one alert");
        assert_eq!(
            (a.list[0].kind, a.list[0].at),
            (Kind::Node, Vec2::new(2.0, 3.0))
        );

        // Still being sapped: it stays.
        sap(&mut m, 2, 3, 60);
        a.observe(&m, 0, 3, 4.0);
        a.observe(&m, 0, 3, 7.0);
        assert_eq!(a.list.len(), 1);
        // The sapping stopped: it goes LINGER seconds after the last sign.
        a.observe(&m, 0, 4, 8.5);
        assert!(a.list.is_empty());
    }

    #[test]
    fn the_core_losing_integrity_raises_an_alert_at_its_centre() {
        let mut m = match_with(0);
        let mut a = Alerts::default();
        a.observe(&m, 0, 1, 0.0);
        m.players[0].integrity = 900;
        a.observe(&m, 0, 1, 0.5);
        assert_eq!(a.list.len(), 1);
        assert_eq!(
            (a.list[0].kind, a.list[0].at),
            (Kind::Core, Vec2::new(7.0, 7.0))
        );
        // Someone else's nodes aren't your alerts.
        let i = m.point_index(12, 12);
        m.nodes[i] = Some(NodeView {
            owner: 1,
            state: 1,
            power: 255,
            sap: 99,
        });
        a.observe(&m, 0, 2, 0.6);
        assert_eq!(a.list.len(), 1);
    }

    #[test]
    fn badges_sit_on_the_edge_towards_the_alert() {
        let size = Vec2::new(1000.0, 500.0);
        let m = [50.0; 4];
        assert_eq!(edge_spot(size, m, Vec2::X), Vec2::new(950.0, 250.0));
        assert_eq!(edge_spot(size, m, -Vec2::Y), Vec2::new(500.0, 50.0));
        // Up and to the right, steeply: the top edge.
        let p = edge_spot(size, m, Vec2::new(1.0, -2.0));
        assert_eq!(p.y, 50.0);
        assert!((p.x - 600.0).abs() < 1e-3);
    }
}
