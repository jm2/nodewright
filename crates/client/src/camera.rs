// SPDX-License-Identifier: GPL-3.0-or-later
//! The RTS camera (design §6, "Camera controls").
//!
//! One zoom axis drives both distance and pitch: about 35° close up, 55° in
//! the middle, easing to straight down at full zoom-out, where the whole
//! board fits. Zoom goes towards the cursor. Rotation is free yaw around the
//! focus, and everything glides with frame-rate-independent smoothing.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use bevy::camera::ScalingMode;
use bevy::input::gestures::{PinchGesture, RotationGesture};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::touch::Gestures;

/// The camera's state. `focus` is on the board plane, in cell units.
#[derive(Resource, Clone, Debug)]
pub struct Rig {
    pub focus: Vec2,
    /// 0 = closest, 1 = the whole board straight down.
    pub zoom: f32,
    pub yaw: f32,
    /// Tilt override in radians, added to the zoom curve's pitch.
    pub tilt: f32,
    target_focus: Vec2,
    target_zoom: f32,
    target_yaw: f32,
    board: Vec2,
    /// Where to go back to after the strategic view (Tab).
    before_strategic: Option<f32>,
    /// How long Q or E has been held, for hold-to-rotate.
    held: f32,
}

pub const DEFAULT_ZOOM: f32 = 0.45;
const FOV: f32 = 0.70; // vertical, radians

impl Rig {
    pub fn new(board: Vec2) -> Rig {
        let focus = board / 2.0;
        Rig {
            focus,
            zoom: DEFAULT_ZOOM,
            yaw: 0.0,
            tilt: 0.0,
            target_focus: focus,
            target_zoom: DEFAULT_ZOOM,
            target_yaw: 0.0,
            board,
            before_strategic: None,
            held: 0.0,
        }
    }

    /// Jump (without gliding) to a view, e.g. for screenshots or a start position.
    pub fn snap_to(&mut self, focus: Vec2, zoom: f32, yaw: f32) {
        self.focus = focus;
        self.target_focus = focus;
        self.zoom = zoom;
        self.target_zoom = zoom;
        self.yaw = yaw;
        self.target_yaw = yaw;
    }

    /// Glide towards a view (the menu's slow orbit).
    pub fn aim(&mut self, focus: Vec2, zoom: f32, yaw: f32) {
        self.target_focus = focus;
        self.target_zoom = zoom;
        self.target_yaw = yaw;
    }

    pub fn board(&self) -> Vec2 {
        self.board
    }

    /// Glide to look at a point on the board (the minimap, an alert).
    pub fn go_to(&mut self, focus: Vec2) {
        self.target_focus = focus;
        self.clamp();
    }

    /// Move towards the targets with frame-rate-independent smoothing.
    pub fn glide(&mut self, dt: f32, rate: f32) {
        let a = 1.0 - (-rate * dt).exp();
        self.focus = self.focus.lerp(self.target_focus, a);
        self.zoom += (self.target_zoom - self.zoom) * a;
        self.yaw += (self.target_yaw - self.yaw) * a;
    }

    fn d_min(&self) -> f32 {
        5.0
    }
    /// Far enough to fit the whole board, looking straight down.
    fn d_max(&self) -> f32 {
        let span = self.board.x.max(self.board.y) * 1.15 + 2.0;
        (span / (2.0 * (FOV / 2.0).tan())).max(self.d_min() * 1.5)
    }
    pub fn distance(&self, zoom: f32) -> f32 {
        self.d_min() * (self.d_max() / self.d_min()).powf(zoom)
    }
    pub fn pitch(&self, zoom: f32) -> f32 {
        let deg = if zoom < 0.5 {
            35.0 + 20.0 * (zoom / 0.5)
        } else {
            let t = (zoom - 0.5) / 0.5;
            55.0 + 35.0 * t * t * (3.0 - 2.0 * t)
        };
        (deg.to_radians() + self.tilt).clamp(30f32.to_radians(), FRAC_PI_2)
    }
    /// One wheel notch changes the distance by about 15%.
    fn notch(&self) -> f32 {
        1.15f32.ln() / (self.d_max() / self.d_min()).ln()
    }

    pub fn transform(&self) -> Transform {
        let d = self.distance(self.zoom);
        let p = self.pitch(self.zoom);
        let focus = Vec3::new(self.focus.x, 0.0, self.focus.y);
        // Yaw 0 looks north (towards -z), so the camera sits south of the focus.
        let back = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
        let pos = focus + back * (p.cos() * d) + Vec3::Y * (p.sin() * d);
        let north = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        Transform::from_translation(pos).looking_at(focus, north)
    }

    fn clamp(&mut self) {
        self.target_focus = self.target_focus.clamp(Vec2::ZERO, self.board);
        self.target_zoom = self.target_zoom.clamp(0.0, 1.0);
    }
}

#[derive(Component)]
pub struct MainCamera;

pub fn projection() -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: FOV,
        ..default()
    })
}

/// A true isometric view from the south-west, where the key light falls on
/// the near sides: a parallel projection, all three axes equally foreshortened. It shows the whole board, or with
/// `close` as (centre, cells) that many cells' width across the picture.
/// Only screenshots use it; play keeps the perspective camera.
pub fn isometric(board: Vec2, close: Option<(Vec2, f32)>) -> (Transform, Projection) {
    /// Room for what stands on the board (cores, node tips), in cells.
    const TALLEST: f32 = 1.5;
    const MARGIN: f32 = 1.04;
    let pitch = (1.0f32 / 3.0).sqrt().asin();
    let yaw = -FRAC_PI_4;
    // On screen the board is a diamond, this far from corner to corner.
    let across = (board.x + board.y) * yaw.cos();
    let deep = across * pitch.sin() + TALLEST * pitch.cos();
    let focus = close.map_or(board / 2.0, |(at, _)| at);
    let centre = Vec3::new(focus.x, TALLEST / 2.0, focus.y);
    let back = Vec3::new(
        yaw.sin() * pitch.cos(),
        pitch.sin(),
        yaw.cos() * pitch.cos(),
    );
    // Twice the board's width away, so none of it is behind the camera.
    let at = Transform::from_translation(centre + back * across * 2.0).looking_at(centre, Vec3::Y);
    let lens = Projection::Orthographic(OrthographicProjection {
        scaling_mode: match close {
            Some((_, cells)) => ScalingMode::FixedHorizontal {
                viewport_width: cells,
            },
            None => ScalingMode::AutoMin {
                min_width: across * MARGIN,
                min_height: deep * MARGIN,
            },
        },
        ..OrthographicProjection::default_3d()
    });
    (at, lens)
}

/// A pointer position for offscreen frames, which have no window cursor
/// (`--cursor X,Y`).
#[derive(Resource, Clone, Copy, Default)]
pub struct VirtualCursor(pub Option<Vec2>);

/// Where the cursor's ray meets the board plane, in cell units.
pub fn cursor_on_board(
    window: Option<&Window>,
    fallback: Option<Vec2>,
    camera: &Camera,
    at: &GlobalTransform,
) -> Option<Vec2> {
    let pos = window.and_then(|w| w.cursor_position()).or(fallback)?;
    let ray = camera.viewport_to_world(at, pos).ok()?;
    let hit = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
    Some(Vec2::new(hit.x, hit.z))
}

#[allow(clippy::too_many_arguments)]
pub fn control(
    mut rig: ResMut<Rig>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    mut pinch: MessageReader<PinchGesture>,
    mut twist: MessageReader<RotationGesture>,
    gamepads: Query<&Gamepad>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    virtual_cursor: Option<Res<VirtualCursor>>,
    touch: Res<Gestures>,
) {
    let dt = time.delta_secs();
    let window = window.single().ok();
    let fallback = virtual_cursor.and_then(|v| v.0);
    // Zoom about the cursor, or between two fingers.
    let under_cursor = camera.single().ok().and_then(|(c, t)| match touch.centre {
        Some(p) => cursor_on_board(None, Some(p), c, t),
        None => cursor_on_board(window, fallback, c, t),
    });
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let d = rig.distance(rig.zoom);
    // World units per screen pixel at the focus, roughly.
    let px = window.map_or(1.0 / 600.0, |w| {
        2.0 * (FOV / 2.0).tan() / w.height().max(1.0)
    }) * d;
    let fwd = Vec2::new(-rig.yaw.sin(), -rig.yaw.cos());
    let right = Vec2::new(rig.yaw.cos(), -rig.yaw.sin());

    let mut zoom_steps = 0.0;
    // Wheels and trackpads differ by the units the OS reports.
    match scroll.unit {
        MouseScrollUnit::Line => {
            zoom_steps -= scroll.delta.y;
            rig.target_yaw += scroll.delta.x * 15f32.to_radians();
        }
        MouseScrollUnit::Pixel => {
            // A two-finger swipe pans.
            let pan = (right * -scroll.delta.x + fwd * scroll.delta.y) * px;
            rig.target_focus += pan;
        }
    }
    for g in pinch.read() {
        zoom_steps -= g.0 * 8.0;
    }
    for g in twist.read() {
        rig.target_yaw -= g.0;
    }
    // Touch: the board follows the fingers.
    rig.target_focus += (right * -touch.pan.x + fwd * touch.pan.y) * px;
    zoom_steps -= touch.zoom.ln() * 8.0;
    rig.target_yaw += touch.twist;

    // Keyboard (ignored while Command, Control or Alt is held so OS/window
    // shortcuts don't spin or pan the camera).
    if !crate::has_non_shift_modifier(&keys) {
        let k = |c: KeyCode| keys.pressed(c);
        if k(KeyCode::Equal) || k(KeyCode::NumpadAdd) {
            zoom_steps -= 6.0 * dt;
        }
        if k(KeyCode::Minus) || k(KeyCode::NumpadSubtract) {
            zoom_steps += 6.0 * dt;
        }
        for (code, dir) in [(KeyCode::KeyQ, -1.0), (KeyCode::KeyE, 1.0)] {
            if keys.just_pressed(code) {
                // Tap: the next 45° step.
                let steps = (rig.target_yaw / FRAC_PI_4).round() + dir;
                rig.target_yaw = steps * FRAC_PI_4;
                rig.held = 0.0;
            } else if keys.pressed(code) {
                rig.held += dt;
                if rig.held > 0.3 {
                    rig.target_yaw += dir * PI * 0.6 * dt;
                }
            }
        }
        let mut pan = Vec2::ZERO;
        for (codes, v) in [
            ([KeyCode::KeyW, KeyCode::ArrowUp], fwd),
            ([KeyCode::KeyS, KeyCode::ArrowDown], -fwd),
            ([KeyCode::KeyA, KeyCode::ArrowLeft], -right),
            ([KeyCode::KeyD, KeyCode::ArrowRight], right),
        ] {
            if keys.any_pressed(codes) {
                pan += v;
            }
        }
        rig.target_focus += pan.normalize_or_zero() * d * 0.9 * dt;
        if keys.just_pressed(KeyCode::Home) {
            rig.target_yaw = 0.0;
            rig.target_zoom = DEFAULT_ZOOM;
            rig.tilt = 0.0;
        }
        if keys.just_pressed(KeyCode::Tab) {
            match rig.before_strategic.take() {
                Some(z) => rig.target_zoom = z,
                None => {
                    rig.before_strategic = Some(rig.target_zoom);
                    rig.target_zoom = 1.0;
                    rig.target_focus = rig.board / 2.0;
                }
            }
        }
    }

    // Middle mouse: drag grabs the board; with Shift it rotates and tilts.
    if buttons.pressed(MouseButton::Middle) {
        let m = motion.delta;
        if shift {
            rig.target_yaw -= m.x * 0.006;
            rig.tilt = (rig.tilt - m.y * 0.004).clamp(-0.6, 0.6);
        } else {
            rig.target_focus += (right * -m.x + fwd * m.y) * px;
        }
    }

    // Gamepad: right stick zooms (vertical) and rotates (horizontal); left
    // stick moves the focus.
    for g in &gamepads {
        let ax = |a: GamepadAxis| g.get(a).unwrap_or(0.0);
        let dead = |v: f32| if v.abs() < 0.15 { 0.0 } else { v };
        zoom_steps -= dead(ax(GamepadAxis::RightStickY)) * 5.0 * dt;
        rig.target_yaw += dead(ax(GamepadAxis::RightStickX)) * PI * 0.6 * dt;
        let l = Vec2::new(
            dead(ax(GamepadAxis::LeftStickX)),
            dead(ax(GamepadAxis::LeftStickY)),
        );
        rig.target_focus += (right * l.x + fwd * l.y) * d * 0.9 * dt;
        if g.just_pressed(GamepadButton::RightThumb) {
            rig.target_yaw = 0.0;
            rig.target_zoom = DEFAULT_ZOOM;
            rig.tilt = 0.0;
        }
    }

    if zoom_steps != 0.0 {
        let before = rig.target_zoom;
        let notch = rig.notch();
        rig.target_zoom = (rig.target_zoom + zoom_steps * notch).clamp(0.0, 1.0);
        // Zoom towards the cursor: keep the board point under it in place.
        if let Some(p) = under_cursor {
            let (d0, d1) = (rig.distance(before), rig.distance(rig.target_zoom));
            rig.target_focus = zoom_about(rig.target_focus, p, d0, d1);
        }
        rig.before_strategic = None;
    }
    rig.clamp();

    rig.glide(dt, 14.0);
}

/// The new focus after the distance goes from `d0` to `d1`, such that the
/// board point `p` stays at the same place on screen. The view is a fixed
/// projection scaled about the focus, so `p`'s offset scales by `d1 / d0`.
pub fn zoom_about(focus: Vec2, p: Vec2, d0: f32, d1: f32) -> Vec2 {
    p + (focus - p) * (d1 / d0)
}

pub fn apply(rig: Res<Rig>, mut cam: Query<&mut Transform, With<MainCamera>>) {
    if let Ok(mut t) = cam.single_mut() {
        *t = rig.transform();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deg(r: f32) -> f32 {
        r.to_degrees()
    }

    #[test]
    fn zoom_sets_the_pitch_from_low_to_straight_down() {
        let rig = Rig::new(Vec2::splat(64.0));
        assert!((deg(rig.pitch(0.0)) - 35.0).abs() < 0.5);
        assert!((deg(rig.pitch(0.5)) - 55.0).abs() < 0.5);
        assert!((deg(rig.pitch(1.0)) - 90.0).abs() < 0.01);
        let mut last = 0.0;
        for i in 0..=100 {
            let p = rig.pitch(i as f32 / 100.0);
            assert!(p >= last, "pitch must not drop as you zoom out");
            assert!(p >= 30f32.to_radians());
            last = p;
        }
    }

    #[test]
    fn full_zoom_out_fits_the_whole_board() {
        for size in [16.0, 64.0, 256.0] {
            let rig = Rig::new(Vec2::splat(size));
            let half_view = rig.distance(1.0) * (FOV / 2.0).tan();
            assert!(
                half_view >= size / 2.0,
                "{size}: sees {half_view} of {}",
                size / 2.0
            );
            assert!(rig.distance(0.0) < rig.distance(1.0));
        }
    }

    #[test]
    fn the_camera_looks_at_its_focus_from_any_yaw() {
        let mut rig = Rig::new(Vec2::splat(32.0));
        for yaw in [0.0, 0.7, -2.0, 3.0] {
            for zoom in [0.0, 0.45, 1.0] {
                rig.snap_to(Vec2::new(10.0, 20.0), zoom, yaw);
                let t = rig.transform();
                let ray = Ray3d::new(t.translation, t.forward());
                let hit = ray
                    .plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))
                    .expect("looks at the board");
                assert!(
                    hit.distance(Vec3::new(10.0, 0.0, 20.0)) < 1e-3,
                    "yaw {yaw} zoom {zoom}: {hit}"
                );
            }
        }
        // Yaw 0 faces north (towards row 0, which is -z).
        rig.snap_to(Vec2::splat(16.0), 0.45, 0.0);
        assert!(rig.transform().forward().z < -0.1);
    }

    #[test]
    fn the_isometric_view_foreshortens_the_axes_equally_and_fits_the_board() {
        let board = Vec2::new(20.0, 12.0);
        let (at, lens) = isometric(board, None);
        let Projection::Orthographic(o) = lens else {
            panic!("isometric needs a parallel projection");
        };
        let ScalingMode::AutoMin {
            min_width,
            min_height,
        } = o.scaling_mode
        else {
            panic!("the view must fit the board at any aspect ratio");
        };
        let to_view = at.rotation.inverse();
        let seen = |axis: Vec3| (to_view * axis).truncate().length();
        assert!((seen(Vec3::X) - seen(Vec3::Y)).abs() < 1e-4);
        assert!((seen(Vec3::X) - seen(Vec3::Z)).abs() < 1e-4);
        for (x, z) in [
            (0.0, 0.0),
            (board.x, 0.0),
            (0.0, board.y),
            (board.x, board.y),
        ] {
            for y in [0.0, 1.5] {
                let v = to_view * (Vec3::new(x, y, z) - at.translation);
                assert!(v.x.abs() <= min_width / 2.0, "{x},{y},{z}: {v}");
                assert!(v.y.abs() <= min_height / 2.0, "{x},{y},{z}: {v}");
                assert!(v.z < 0.0, "behind the camera: {v}");
            }
        }
    }

    #[test]
    fn a_wheel_notch_changes_the_distance_by_about_15_percent() {
        let rig = Rig::new(Vec2::splat(48.0));
        let z = 0.3;
        let ratio = rig.distance(z + rig.notch()) / rig.distance(z);
        assert!((ratio - 1.15).abs() < 1e-3, "{ratio}");
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        // Screen position of a board point, for a straight-down view: its
        // offset from the focus divided by the distance.
        let (f, p) = (Vec2::new(10.0, 10.0), Vec2::new(14.0, 7.0));
        for (d0, d1) in [(20.0, 10.0), (10.0, 30.0)] {
            let f2 = zoom_about(f, p, d0, d1);
            let before = (p - f) / d0;
            let after = (p - f2) / d1;
            assert!((before - after).length() < 1e-5);
        }
    }
}
