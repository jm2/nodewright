// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimap (design §6): the whole board, north up, with territory,
//! cores, shards, drones, alerts and the outline of what the camera sees,
//! which turns as the view does. Pressing it moves the view there, and
//! dragging keeps moving it.
//!
//! It's an image painted on the CPU, a few pixels per cell (about 320
//! across), redrawn 20 times a second: cheap for any board up to 256×256.

use bevy::asset::RenderAssetUsages;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use proto::Mirror;
use sim::PlayerId;
use sim::geom::UNIT;

use crate::alerts::{self, Alerts};
use crate::camera::{MainCamera, Rig};
use crate::palette;
use crate::session::Session;
use crate::touch_ui;

/// The frame around the map; it shows once there's a board.
#[derive(Component)]
pub struct MinimapFrame;
/// The map itself.
#[derive(Component)]
pub struct Minimap;

/// The longer side of the map on screen, in UI pixels.
fn side() -> f32 {
    if touch_ui() { 128.0 } else { 176.0 }
}

/// Image pixels per cell: about 320 across.
pub fn scale(w: u16, h: u16) -> u32 {
    (320 / u32::from(w.max(h)).max(1)).clamp(1, 16)
}

pub fn spawn(commands: &mut Commands) -> Entity {
    commands
        .spawn((
            Node {
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(6)),
                margin: UiRect::bottom(px(8)),
                display: Display::None,
                ..default()
            },
            BorderColor::all(Color::srgba(0.30, 0.38, 0.58, 0.55)),
            // A press here is the map's, not the board's.
            Hovered::default(),
            MinimapFrame,
        ))
        .with_children(|f| {
            f.spawn((
                ImageNode::default(),
                Node {
                    width: px(side()),
                    height: px(side()),
                    border_radius: BorderRadius::all(px(5)),
                    ..default()
                },
                Minimap,
            ));
            // North is always up.
            f.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(2),
                    width: percent(100),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_child((
                Text::new("N"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(palette::MUTED),
                TextShadow::default(),
                Pickable::IGNORE,
            ));
        })
        .id()
}

/// The map's image, and when it was last painted.
#[derive(Default)]
pub struct Painter {
    image: Option<(Handle<Image>, u16, u16)>,
    last: f64,
}

/// What to draw over the board itself.
pub struct Overlay<'a> {
    pub me: Option<PlayerId>,
    /// The camera's view on the board, corner by corner (cells).
    pub view: Option<[Vec2; 4]>,
    /// Alerts: where, and how far through their pulse (0–1).
    pub pings: &'a [(Vec2, f32)],
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    s: Res<Session>,
    alerts: Res<Alerts>,
    rig: Res<Rig>,
    time: Res<Time>,
    camera: Query<&Camera, With<MainCamera>>,
    mut images: ResMut<Assets<Image>>,
    mut map: Query<(&mut ImageNode, &mut Node), With<Minimap>>,
    mut frame: Query<&mut Node, (With<MinimapFrame>, Without<Minimap>)>,
    mut st: Local<Painter>,
) {
    let (Ok((mut img, mut node)), Ok(mut frame)) = (map.single_mut(), frame.single_mut()) else {
        return;
    };
    let Some(m) = s.mirror.as_ref() else {
        if frame.display != Display::None {
            frame.display = Display::None;
        }
        return;
    };
    let now = time.elapsed_secs_f64();
    let fresh = st.image.as_ref().is_some_and(|i| (i.1, i.2) == (m.w, m.h));
    if fresh && now - st.last < 0.05 {
        return;
    }
    st.last = now;
    let k = scale(m.w, m.h);
    let (iw, ih) = (u32::from(m.w) * k, u32::from(m.h) * k);
    if !fresh {
        let image = Image::new_fill(
            Extent3d {
                width: iw,
                height: ih,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 0],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
        );
        let handle = images.add(image);
        img.image = handle.clone();
        st.image = Some((handle, m.w, m.h));
        // The board's shape, the longer side `side()` across.
        let long = f32::from(m.w.max(m.h).max(1));
        node.width = px((side() * f32::from(m.w) / long).round());
        node.height = px((side() * f32::from(m.h) / long).round());
        frame.display = Display::Flex;
    }

    let eye = GlobalTransform::from(rig.transform());
    let view = camera.single().ok().and_then(|cam| {
        let r = cam.logical_viewport_rect()?;
        let corners = [
            r.min,
            Vec2::new(r.max.x, r.min.y),
            r.max,
            Vec2::new(r.min.x, r.max.y),
        ];
        let mut out = [Vec2::ZERO; 4];
        for (o, c) in out.iter_mut().zip(corners) {
            let ray = cam.viewport_to_world(&eye, c).ok()?;
            let hit = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Vec3::Y))?;
            *o = Vec2::new(hit.x, hit.z);
        }
        Some(out)
    });
    let pings: Vec<(Vec2, f32)> = alerts
        .list
        .iter()
        .map(|a| (a.at, alerts::pulse(a, now)))
        .collect();
    let overlay = Overlay {
        me: s.you(),
        view,
        pings: &pings,
    };
    let Some((handle, ..)) = &st.image else {
        return;
    };
    if let Some(mut image) = images.get_mut(handle)
        && let Some(data) = image.data.as_mut()
    {
        paint(data, m, k, &overlay);
    }
}

const BG: [u8; 4] = [10, 15, 30, 235];
const LIGHT: [u8; 4] = [232, 238, 252, 255];
const SHARD: [u8; 4] = [190, 240, 255, 255];
const PING: [u8; 4] = [255, 160, 80, 255];

fn mix(a: [u8; 4], b: [u8; 3], t: f32) -> [u8; 4] {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2]), a[3]]
}

/// RGBA pixels, `w` wide, drawn on with clipping.
struct Canvas<'a> {
    px: &'a mut [u8],
    w: i32,
    h: i32,
}

impl Canvas<'_> {
    fn put(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            let i = ((y * self.w + x) * 4) as usize;
            self.px[i..i + 4].copy_from_slice(&c);
        }
    }

    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 4]) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                self.put(xx, yy, c);
            }
        }
    }

    /// A square dot of side `d` centred on `p`.
    fn dot(&mut self, p: Vec2, d: i32, c: [u8; 4]) {
        let x = (p.x - d as f32 / 2.0).round() as i32;
        let y = (p.y - d as f32 / 2.0).round() as i32;
        self.rect(x, y, d, d, c);
    }

    fn line(&mut self, a: Vec2, b: Vec2, t: i32, c: [u8; 4]) {
        let n = (b - a).abs().max_element().ceil().clamp(1.0, 4096.0) as i32;
        for i in 0..=n {
            self.dot(a.lerp(b, i as f32 / n as f32), t, c);
        }
    }

    fn ring(&mut self, centre: Vec2, r: f32, t: f32, c: [u8; 4]) {
        let reach = (r + t).ceil() as i32;
        let (cx, cy) = (centre.x.round() as i32, centre.y.round() as i32);
        for y in cy - reach..=cy + reach {
            for x in cx - reach..=cx + reach {
                let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(centre);
                if (d - r).abs() <= t / 2.0 {
                    self.put(x, y, c);
                }
            }
        }
    }
}

/// Paints the map: `k` pixels per cell, so `w * k` by `h * k` RGBA pixels.
pub fn paint(px: &mut [u8], m: &Mirror, k: u32, o: &Overlay) {
    let k = k as i32;
    let (w, h) = (i32::from(m.w), i32::from(m.h));
    let mut c = Canvas {
        px,
        w: w * k,
        h: h * k,
    };
    let kf = k as f32;
    // Territory: yours a little brighter.
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let colour = match m.cells.get(i).copied().flatten() {
                Some(p) => mix(
                    BG,
                    palette::team_srgba(p),
                    if Some(p) == o.me { 0.62 } else { 0.42 },
                ),
                None => BG,
            };
            c.rect(x * k, y * k, k, k, colour);
        }
    }
    for (i, _) in m.shards.iter().enumerate().filter(|s| *s.1) {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let centre = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * kf;
        c.dot(centre, (k / 2).max(2), SHARD);
    }
    // Cores: a framed badge over their cells.
    let core = i32::from(sim::Ruleset::default().core_size) * k;
    let frame = (k / 3).max(1);
    for p in &m.players {
        let (x, y) = (i32::from(p.core.0) * k, i32::from(p.core.1) * k);
        let team = palette::team_srgba(p.id);
        let fill = if p.alive {
            [team[0], team[1], team[2], 255]
        } else {
            mix(BG, team, 0.3)
        };
        c.rect(x, y, core, core, if p.alive { LIGHT } else { fill });
        c.rect(
            x + frame,
            y + frame,
            core - 2 * frame,
            core - 2 * frame,
            fill,
        );
    }
    // Drones, lighter than their territory.
    let d = (k * 3 / 5).max(2);
    for t in m.drones.values() {
        let (_, x, y) = t.latest();
        let at = Vec2::new(x as f32, y as f32) / UNIT as f32 * kf;
        let colour = mix([255, 255, 255, 255], palette::team_srgba(t.owner), 0.55);
        c.dot(at, d, colour);
    }
    let size = c.w.max(c.h) as f32;
    let thick = if size >= 200.0 { 2 } else { 1 };
    for &(at, pulse) in o.pings {
        let r = size / 64.0 * (1.0 + 1.6 * pulse);
        c.ring(at * kf, r, thick as f32 + 0.5, PING);
    }
    if let Some(v) = o.view {
        for i in 0..4 {
            c.line(v[i] * kf, v[(i + 1) % 4] * kf, thick, LIGHT);
        }
    }
}

/// Pressing the map, or dragging from it, moves the view there.
pub fn steer(
    mut rig: ResMut<Rig>,
    buttons: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window: Query<&Window, With<PrimaryWindow>>,
    map: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<Minimap>>,
    mut dragging: Local<bool>,
) {
    let (Ok(w), Ok((node, at, vis))) = (window.single(), map.single()) else {
        return;
    };
    if !vis.get() || node.size().min_element() <= 0.0 {
        *dragging = false;
        return;
    }
    let sf = w.scale_factor();
    // A window point (logical px) on the map, 0–1 across and down.
    let on_map = |p: Vec2| at.inverse().transform_point2(p * sf) / node.size() + 0.5;
    let inside = |u: Vec2| u.cmpge(Vec2::ZERO).all() && u.cmple(Vec2::ONE).all();
    let mut to = None;
    if let Some(p) = w.cursor_position() {
        if buttons.just_pressed(MouseButton::Left) {
            *dragging = inside(on_map(p));
        }
        if *dragging && buttons.pressed(MouseButton::Left) {
            to = Some(on_map(p));
        }
    }
    if !buttons.pressed(MouseButton::Left) {
        *dragging = false;
    }
    for t in touches.iter() {
        if inside(on_map(t.start_position())) {
            to = Some(on_map(t.position()));
        }
    }
    if let Some(u) = to {
        let board = rig.board();
        rig.go_to(u.clamp(Vec2::ZERO, Vec2::ONE) * board);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::PlayerView;

    fn pixel(px: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    #[test]
    fn about_320_pixels_across_whatever_the_board() {
        assert_eq!(scale(32, 32), 10);
        assert_eq!(scale(64, 48), 5);
        assert_eq!(scale(256, 256), 1);
        assert_eq!(scale(8, 8), 16);
    }

    #[test]
    fn the_map_shows_territory_cores_shards_and_the_view() {
        let mut m = Mirror::new(16, 16);
        m.players.push(PlayerView {
            id: 0,
            alive: true,
            energy: 0,
            integrity: 1000,
            cells_owned: 1,
            shards: 0,
            core: (10, 10),
            focus: [None; 3],
        });
        let i = m.cell_index(2, 3);
        m.cells[i] = Some(0);
        let j = m.cell_index(5, 12);
        m.shards[j] = true;
        let k = scale(16, 16);
        let w = 16 * k;
        let mut px = vec![0u8; (w * w * 4) as usize];
        let view = [
            Vec2::new(1.0, 1.0),
            Vec2::new(8.0, 1.0),
            Vec2::new(8.0, 8.0),
            Vec2::new(1.0, 8.0),
        ];
        let o = Overlay {
            me: Some(0),
            view: Some(view),
            pings: &[],
        };
        paint(&mut px, &m, k, &o);

        let centre = |x: u32, y: u32| pixel(&px, w, x * k + k / 2, y * k + k / 2);
        assert_eq!(centre(0, 15), BG, "open board");
        assert_eq!(
            centre(2, 3),
            mix(BG, palette::team_srgba(0), 0.62),
            "your cell"
        );
        assert_eq!(centre(5, 12), SHARD);
        let team = palette::team_srgba(0);
        assert_eq!(
            pixel(&px, w, 11 * k, 11 * k),
            [team[0], team[1], team[2], 255]
        );
        // The view's outline, along its top edge.
        assert_eq!(pixel(&px, w, 4 * k, k), LIGHT);
        assert_eq!(centre(4, 4), BG, "inside the view is the board");
    }
}
