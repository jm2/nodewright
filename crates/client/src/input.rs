// SPDX-License-Identifier: GPL-3.0-or-later
//! Tools, picking and commands: what the pointer is over, what a click
//! would do, and a ghost showing whether it's allowed.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use proto::Cmd;
use sim::{Command, DroneKind, Reject, World};

use crate::camera::{MainCamera, Rig, VirtualCursor, cursor_on_board};
use crate::palette;
use crate::session::{Session, Status};
use crate::sound::{Sfx, SoundQueue};
use crate::touch::Gestures;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Node,
    Drone(DroneKind),
}

impl Tool {
    pub const TRAY: [(Tool, &'static str, &'static str); 5] = [
        (Tool::Select, "Esc", "Select"),
        (Tool::Node, "1", "Node"),
        (Tool::Drone(DroneKind::Rigger), "2", "Rigger"),
        (Tool::Drone(DroneKind::Lancer), "3", "Lancer"),
        (Tool::Drone(DroneKind::Sapper), "4", "Sapper"),
    ];
}

/// The active tool, what's under the pointer, and whether acting there is
/// allowed.
#[derive(Resource, Default)]
pub struct Pointer {
    pub tool: Tool,
    /// Board position under the pointer, in cell units.
    pub at: Option<Vec2>,
    pub target: Option<(u16, u16)>,
    pub verdict: Option<Result<(), Reject>>,
    /// With a drone tool away from your territory (or with Shift held), a
    /// click gives that kind a standing order instead of launching one:
    /// focus on this lattice point, or `None` to clear the order.
    pub order: Option<(DroneKind, Option<(u16, u16)>)>,
    /// The last lattice point a drag placed a node on.
    dragged: Option<(u16, u16)>,
    /// Gamepad acts at the screen centre until the mouse moves again.
    pad: bool,
}

impl Pointer {
    pub fn with_tool(tool: Tool) -> Pointer {
        Pointer { tool, ..default() }
    }
}

/// A sim world rebuilt from the mirror, for checking moves locally.
#[derive(Resource, Default)]
pub struct Preview {
    rev: u64,
    pub world: Option<World>,
}

pub fn refresh_preview(s: Res<Session>, mut pv: ResMut<Preview>) {
    if pv.rev != s.structure_rev {
        pv.rev = s.structure_rev;
        pv.world = s.mirror.as_ref().and_then(|m| m.preview_world(s.rules()));
    }
}

fn command(tool: Tool, (x, y): (u16, u16)) -> Option<Cmd> {
    match tool {
        Tool::Select => None,
        Tool::Node => Some(Cmd::PlaceNode { x, y }),
        Tool::Drone(k) => Some(Cmd::Spawn {
            kind: proto::kind_to(k),
            x,
            y,
        }),
    }
}

fn order_text(kind: DroneKind, set: bool) -> &'static str {
    match (kind, set) {
        (DroneKind::Rigger, true) => "Riggers will mend nodes near here first.",
        (DroneKind::Lancer, true) => "Lancers will guard here.",
        (DroneKind::Sapper, true) => "Sappers will drain rival nodes near here.",
        (DroneKind::Rigger, false) => "Riggers pick their own work again.",
        (DroneKind::Lancer, false) => "Lancers hunt freely again.",
        (DroneKind::Sapper, false) => "Sappers pick their own targets again.",
    }
}

pub fn reject_text(r: Reject) -> &'static str {
    match r {
        Reject::NotAdjacent => "A new node must sit next to one of yours.",
        Reject::Occupied => "There's already a node there.",
        Reject::InsideRivalClaim => "You can't build inside a rival's territory.",
        Reject::NotOwnCell => "Drones launch from your own territory.",
        Reject::CantAfford => "Not enough energy.",
        Reject::OutOfBoard => "That's off the board.",
        Reject::NotAlive => "You've been knocked out.",
        Reject::MatchOver => "The match is over.",
    }
}

#[allow(clippy::too_many_arguments)]
pub fn pick_and_act(
    mut ptr: ResMut<Pointer>,
    mut s: ResMut<Session>,
    pv: Res<Preview>,
    rig: Res<Rig>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    gamepads: Query<&Gamepad>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    ui: Query<&bevy::picking::hover::Hovered>,
    time: Res<Time>,
    virtual_cursor: Option<Res<VirtualCursor>>,
    touch: Res<Gestures>,
    mut sfx: ResMut<SoundQueue>,
) {
    // Tool selection (ignore chords with Command, Control or Alt).
    let no_mod = !crate::has_non_shift_modifier(&keys);
    if no_mod {
        for (code, i) in [
            (KeyCode::Escape, 0),
            (KeyCode::Digit1, 1),
            (KeyCode::Digit2, 2),
            (KeyCode::Digit3, 3),
            (KeyCode::Digit4, 4),
        ] {
            if keys.just_pressed(code) {
                ptr.tool = Tool::TRAY[i].0;
            }
        }
    }
    if buttons.just_pressed(MouseButton::Right) {
        ptr.tool = Tool::Select;
    }
    let mut pad_act = false;
    let mut clear = no_mod && keys.just_pressed(KeyCode::KeyX);
    for g in &gamepads {
        let idx = Tool::TRAY.iter().position(|t| t.0 == ptr.tool).unwrap_or(0);
        if g.just_pressed(GamepadButton::RightTrigger) {
            ptr.tool = Tool::TRAY[(idx + 1) % Tool::TRAY.len()].0;
            ptr.pad = true;
        }
        if g.just_pressed(GamepadButton::LeftTrigger) {
            ptr.tool = Tool::TRAY[(idx + Tool::TRAY.len() - 1) % Tool::TRAY.len()].0;
            ptr.pad = true;
        }
        if g.just_pressed(GamepadButton::East) {
            ptr.tool = Tool::Select;
        }
        if g.just_pressed(GamepadButton::South) {
            pad_act = true;
            ptr.pad = true;
        }
        if g.just_pressed(GamepadButton::West) {
            clear = true;
        }
    }
    if motion.delta != Vec2::ZERO {
        ptr.pad = false;
    }

    // What's under the pointer (a finger, or the screen centre for a
    // gamepad).
    if touch.pointing() {
        ptr.pad = false;
    }
    ptr.at = if ptr.pad {
        Some(rig.focus)
    } else if touch.pointing() {
        camera
            .single()
            .ok()
            .and_then(|(c, t)| cursor_on_board(None, touch.at(), c, t))
    } else {
        let fallback = virtual_cursor.and_then(|v| v.0);
        camera
            .single()
            .ok()
            .and_then(|(c, t)| cursor_on_board(window.single().ok(), fallback, c, t))
    };
    let (Some(m), Some(me)) = (s.mirror.as_ref(), s.you()) else {
        return;
    };
    let (w, h) = (m.w, m.h);
    ptr.target = ptr.at.and_then(|p| match ptr.tool {
        Tool::Select => None,
        Tool::Node => {
            let (x, y) = (p.x.round(), p.y.round());
            (x >= 0.0 && y >= 0.0 && x <= f32::from(w) && y <= f32::from(h))
                .then_some((x as u16, y as u16))
        }
        Tool::Drone(_) => {
            let (x, y) = (p.x.floor(), p.y.floor());
            (x >= 0.0 && y >= 0.0 && x < f32::from(w) && y < f32::from(h))
                .then_some((x as u16, y as u16))
        }
    });
    // Orders: away from your own territory, or anywhere with Shift (or a
    // long press).
    let shift = keys.pressed(KeyCode::ShiftLeft)
        || keys.pressed(KeyCode::ShiftRight)
        || touch.long_press.is_some();
    let current = |k: DroneKind| {
        m.players
            .get(usize::from(me))
            .and_then(|p| p.focus[k.index()])
    };
    ptr.order = match (ptr.tool, ptr.at, ptr.target) {
        (Tool::Drone(k), Some(p), Some((cx, cy))) if shift || m.owner(cx, cy) != Some(me) => {
            let q = (
                p.x.round().clamp(0.0, f32::from(w)) as u16,
                p.y.round().clamp(0.0, f32::from(h)) as u16,
            );
            // Clicking on the order you already gave takes it back.
            let again =
                current(k).is_some_and(|(fx, fy)| fx.abs_diff(q.0) <= 1 && fy.abs_diff(q.1) <= 1);
            Some((k, (!again).then_some(q)))
        }
        _ => None,
    };
    ptr.verdict = match (
        ptr.order,
        ptr.target.and_then(|t| command(ptr.tool, t)),
        &pv.world,
    ) {
        (Some(_), _, _) => Some(Ok(())),
        (None, Some(c), Some(world)) => c.to_sim().map(|c: Command| world.check(me, c)),
        _ => None,
    };

    // Acting. Clicks on the HUD don't reach the board (touches on it never
    // become taps).
    let over_ui = !touch.pointing() && ui.iter().any(|h| h.get());
    if s.status != Status::Playing || over_ui {
        return;
    }
    let now = time.elapsed_secs_f64();
    let click = buttons.just_pressed(MouseButton::Left)
        || pad_act
        || touch.tap.is_some()
        || touch.long_press.is_some();
    let held = buttons.pressed(MouseButton::Left) || touch.held;
    let order = match (ptr.order, ptr.tool) {
        (Some(o), _) if click => Some(o),
        (_, Tool::Drone(k)) if clear && current(k).is_some() => Some((k, None)),
        _ => None,
    };
    if let Some((k, at)) = order {
        s.send(Cmd::Focus {
            kind: proto::kind_to(k),
            at,
        });
        s.toast(now, order_text(k, at.is_some()), false);
        sfx.push(Sfx::Order);
        return;
    }
    // Holding the button with the node tool draws a chain of nodes.
    let drag = ptr.tool == Tool::Node && held && ptr.dragged != ptr.target;
    if !held {
        ptr.dragged = None;
    }
    if let (Some(t), true) = (ptr.target, click || drag) {
        let Some(cmd) = command(ptr.tool, t) else {
            return;
        };
        match ptr.verdict {
            Some(Ok(())) | None => {
                s.send(cmd);
                ptr.dragged = Some(t);
                sfx.push(if ptr.tool == Tool::Node {
                    Sfx::Place
                } else {
                    Sfx::Launch
                });
            }
            Some(Err(r)) if click => {
                s.toast(now, reject_text(r), true);
                sfx.push(Sfx::Reject);
            }
            Some(Err(_)) => {}
        }
    }
}

#[derive(Component)]
pub struct Ghost;

#[derive(Resource)]
pub struct GhostKit {
    ok: Handle<StandardMaterial>,
    bad: Handle<StandardMaterial>,
    point: Handle<Mesh>,
    cell: Handle<Mesh>,
    ring: Handle<Mesh>,
}

pub fn setup_ghost(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let add = |m: &mut Assets<StandardMaterial>, c: Color| {
        m.add(StandardMaterial {
            base_color: c.with_alpha(0.5),
            emissive: palette::glow(c, 3.0),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    };
    let kit = GhostKit {
        ok: add(&mut mats, Color::srgb(0.6, 1.0, 0.75)),
        bad: add(&mut mats, palette::DANGER),
        point: meshes.add(Cylinder::new(0.13, 0.5).mesh().resolution(6).build()),
        cell: meshes.add(Cuboid::new(0.9, 0.04, 0.9)),
        ring: meshes.add(Torus::new(0.32, 0.42)),
    };
    commands.spawn((
        Ghost,
        Mesh3d(kit.point.clone()),
        MeshMaterial3d(kit.ok.clone()),
        Transform::default(),
        Visibility::Hidden,
        bevy::light::NotShadowCaster,
    ));
    commands.insert_resource(kit);
}

pub fn show_ghost(
    ptr: Res<Pointer>,
    kit: Res<GhostKit>,
    mut q: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut Mesh3d,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        With<Ghost>,
    >,
) {
    let Ok((mut tf, mut vis, mut mesh, mut mat)) = q.single_mut() else {
        return;
    };
    let Some((x, y)) = ptr.target else {
        *vis = Visibility::Hidden;
        return;
    };
    *vis = Visibility::Visible;
    let ok = !matches!(ptr.verdict, Some(Err(_)));
    mat.0 = if ok { kit.ok.clone() } else { kit.bad.clone() };
    let (fx, fy) = (f32::from(x), f32::from(y));
    if let Some((_, at)) = ptr.order {
        // An order: a ring on the lattice point (red when it would clear one).
        let (px, py) = at.map_or((fx, fy), |(a, b)| (f32::from(a), f32::from(b)));
        mesh.0 = kit.ring.clone();
        if at.is_none() {
            mat.0 = kit.bad.clone();
        }
        *tf = Transform::from_xyz(px, 0.05, py);
    } else if ptr.tool == Tool::Node {
        mesh.0 = kit.point.clone();
        *tf = Transform::from_xyz(fx, 0.25, fy);
    } else {
        mesh.0 = kit.cell.clone();
        *tf = Transform::from_xyz(fx + 0.5, 0.03, fy + 0.5);
    }
}
