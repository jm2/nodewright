// SPDX-License-Identifier: GPL-3.0-or-later
//! The 3D scene in art direction D: the luminous tabletop's dark board,
//! lattice, patterned claims and glowing ground walls, with detailed 3D
//! nodes, cores and drones (proportions from docs/art/sketch_d.py).
//!
//! Coordinates: lattice point (x, y) sits at world (x, 0, y), one unit per
//! cell; north (row 0) is towards -z.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use proto::{EventView, Mirror};

use crate::camera::Rig;
use crate::menu::Screen;
use crate::palette::{self, Pattern};
use crate::session::Session;
use crate::settings::Settings;

/// Everything that belongs to the current board, so it can be cleared when
/// a new match starts.
#[derive(Component)]
pub struct OnBoard;

/// The shadow-casting key light.
#[derive(Component)]
pub struct KeyLight;

/// A starting view asked for on the command line (`--view`), used once.
#[derive(Resource, Default)]
pub struct StartView(pub Option<(Vec2, f32, f32)>);

pub fn bloom() -> bevy::post_process::bloom::Bloom {
    use bevy::post_process::bloom::Bloom;
    Bloom {
        intensity: 0.22,
        ..Bloom::NATURAL
    }
}

/// Shared meshes and materials.
#[derive(Resource)]
pub struct Kit {
    m: HashMap<&'static str, Handle<Mesh>>,
    steel: Handle<StandardMaterial>,
    steel2: Handle<StandardMaterial>,
    darkm: Handle<StandardMaterial>,
    hull: Handle<StandardMaterial>,
    core_a: Handle<StandardMaterial>,
    core_b: Handle<StandardMaterial>,
    core_c: Handle<StandardMaterial>,
    bulb_off: Handle<StandardMaterial>,
    dark_band: Handle<StandardMaterial>,
    lamp: Handle<StandardMaterial>,
    ice: Handle<StandardMaterial>,
    /// Per player: emissive trim, lit paint, bulb, wall, under-glow.
    glow: Vec<Handle<StandardMaterial>>,
    paint: Vec<Handle<StandardMaterial>>,
    bulb: Vec<Handle<StandardMaterial>>,
    wall: Vec<Handle<StandardMaterial>>,
    under: Vec<Handle<StandardMaterial>>,
}

fn metal(
    mats: &mut Assets<StandardMaterial>,
    c: Color,
    metallic: f32,
    rough: f32,
) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: c,
        metallic,
        perceptual_roughness: rough,
        ..default()
    })
}

fn emissive(mats: &mut Assets<StandardMaterial>, c: Color, k: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: c,
        emissive: palette::glow(c, k),
        ..default()
    })
}

fn frustum(r_bottom: f32, r_top: f32, h: f32, n: u32) -> Mesh {
    ConicalFrustum {
        radius_bottom: r_bottom,
        radius_top: r_top,
        height: h,
    }
    .mesh()
    .resolution(n)
    .build()
}

pub fn setup_kit(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    settings: Res<Settings>,
) {
    let mut m = HashMap::new();
    let mut add = |k: &'static str, mesh: Mesh| {
        m.insert(k, meshes.add(mesh));
    };
    // Node mast.
    add("node_base", frustum(0.17, 0.15, 0.06, 6));
    add("node_mast_on", frustum(0.07, 0.05, 0.34, 6));
    add("node_mast_off", frustum(0.07, 0.055, 0.20, 6));
    add(
        "node_band",
        Cylinder::new(0.078, 0.04).mesh().resolution(6).build(),
    );
    add("node_head", frustum(0.11, 0.09, 0.05, 8));
    add("node_bulb", Sphere::new(0.05).mesh().ico(2).expect("ico"));
    // Core hub.
    add("core_base", frustum(1.0, 0.95, 0.12, 8));
    add("core_tier", frustum(0.8, 0.72, 0.28, 8));
    add(
        "core_ring",
        Cylinder::new(0.735, 0.04).mesh().resolution(8).build(),
    );
    add("core_tower", frustum(0.36, 0.24, 0.65, 6));
    add(
        "core_band",
        Cylinder::new(0.262, 0.06).mesh().resolution(6).build(),
    );
    add("core_cap", frustum(0.2, 0.12, 0.13, 6));
    add("core_pod", Cuboid::new(0.28, 0.18, 0.22).into());
    add("core_post", Cuboid::new(0.06, 0.18, 0.06).into());
    add(
        "core_beam",
        Cylinder::new(0.05, 1.2).mesh().resolution(12).build(),
    );
    add(
        "core_halo",
        Torus::new(0.15, 0.19)
            .mesh()
            .minor_resolution(8)
            .major_resolution(32)
            .build(),
    );
    // Drones (sketch proportions ×1.55).
    add("rig_hull", Cuboid::new(0.53, 0.19, 0.37).into());
    add("rig_top", Cuboid::new(0.50, 0.03, 0.34).into());
    add("rig_upper", Cuboid::new(0.34, 0.09, 0.25).into());
    add("rig_arm", Cuboid::new(0.31, 0.06, 0.05).into());
    add(
        "under",
        Cylinder::new(0.22, 0.01).mesh().resolution(20).build(),
    );
    add("lan_track", Cuboid::new(0.62, 0.14, 0.14).into());
    add("lan_hull", Cuboid::new(0.59, 0.17, 0.37).into());
    add("lan_turret", Cuboid::new(0.28, 0.11, 0.25).into());
    add("lan_barrel", Cuboid::new(0.40, 0.045, 0.045).into());
    add("sap_body", Cuboid::new(0.47, 0.22, 0.40).into());
    add("sap_top", Cuboid::new(0.44, 0.03, 0.37).into());
    add("sap_leg", Cuboid::new(0.08, 0.16, 0.08).into());
    add(
        "sap_drill",
        Cone::new(0.11, 0.37).mesh().resolution(8).build(),
    );
    add("lamp", Sphere::new(0.035).mesh().ico(1).expect("ico"));
    // Shard crystal.
    add(
        "crystal",
        Cone::new(0.06, 0.42).mesh().resolution(5).build(),
    );

    let mut per =
        |f: &mut dyn FnMut(&mut Assets<StandardMaterial>, Color) -> Handle<StandardMaterial>| {
            (0..16)
                .map(|p| f(&mut mats, palette::team(p)))
                .collect::<Vec<_>>()
        };
    let glow = per(&mut |m, c| emissive(m, c, 4.0));
    let paint = per(&mut |m, c| metal(m, c, 0.35, 0.45));
    let bulb = per(&mut |m, c| emissive(m, c.mix(&Color::WHITE, 0.2), 7.0));
    let wall = per(&mut |m, c| {
        m.add(StandardMaterial {
            base_color: c,
            emissive: palette::glow(c, 14.0),
            unlit: true,
            ..default()
        })
    });
    let under = per(&mut |m, c| {
        m.add(StandardMaterial {
            base_color: c.with_alpha(0.35),
            emissive: palette::glow(c, 1.5),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        })
    });
    let kit = Kit {
        m,
        steel: metal(&mut mats, palette::STEEL, 0.75, 0.38),
        steel2: metal(&mut mats, palette::STEEL2, 0.7, 0.45),
        darkm: metal(&mut mats, palette::DARKM, 0.8, 0.35),
        hull: metal(&mut mats, palette::HULL, 0.7, 0.4),
        core_a: metal(&mut mats, Color::srgb(0.29, 0.32, 0.38), 0.7, 0.45),
        core_b: metal(&mut mats, Color::srgb(0.43, 0.48, 0.54), 0.75, 0.4),
        core_c: metal(&mut mats, Color::srgb(0.54, 0.58, 0.64), 0.8, 0.35),
        bulb_off: metal(&mut mats, Color::srgb(0.08, 0.09, 0.12), 0.2, 0.6),
        dark_band: emissive(&mut mats, palette::DANGER, 2.0),
        lamp: emissive(&mut mats, Color::WHITE, 10.0),
        ice: mats.add(StandardMaterial {
            base_color: palette::ICE,
            emissive: palette::glow(palette::ICE, 1.6),
            metallic: 0.3,
            perceptual_roughness: 0.2,
            ..default()
        }),
        glow,
        paint,
        bulb,
        wall,
        under,
    };
    commands.insert_resource(kit);

    // Lights: a cool key from the left with shadows, a blue fill from the
    // right, and a faint navy ambient (the sketch's two-light setup).
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.86, 0.9, 1.0),
            illuminance: 3200.0,
            shadow_maps_enabled: settings.shadows,
            ..default()
        },
        Transform::from_xyz(-8.0, 7.5, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
        KeyLight,
    ));
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.35, 0.6, 1.0),
            illuminance: 1800.0,
            ..default()
        },
        Transform::from_xyz(7.5, 3.5, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.25, 0.32, 0.55),
        brightness: 80.0,
        ..default()
    });
}

impl Kit {
    fn mesh(&self, k: &str) -> Mesh3d {
        Mesh3d(self.m[k].clone())
    }
    fn p(&self, v: &[Handle<StandardMaterial>], p: u16) -> MeshMaterial3d<StandardMaterial> {
        MeshMaterial3d(v[usize::from(p) % v.len()].clone())
    }
}

fn mat(h: &Handle<StandardMaterial>) -> MeshMaterial3d<StandardMaterial> {
    MeshMaterial3d(h.clone())
}

// ---------- scene bookkeeping ----------

#[derive(Component)]
pub struct Spin(pub f32);
#[derive(Component)]
pub struct Bob(pub f32);
/// A light that sputters; the value staggers it against its neighbours.
#[derive(Component)]
pub struct Flicker(pub f32);
#[derive(Component)]
pub struct Ripple {
    born: f32,
    mat: Handle<StandardMaterial>,
    colour: Color,
}

/// The lattice, which fades as the camera pulls out to the strategic view.
#[derive(Component)]
pub struct Lattice(Handle<StandardMaterial>);
#[derive(Component)]
pub struct DroneRoot {
    heading: f32,
    last: Vec2,
}

#[derive(Resource, Default)]
pub struct SceneState {
    built: bool,
    w: u16,
    h: u16,
    rev: u64,
    nodes: HashMap<usize, (Entity, (u16, u8, bool))>,
    cores: HashMap<u16, (Entity, bool)>,
    drones: HashMap<u32, Entity>,
    shards: HashMap<usize, Entity>,
    walls: HashMap<u16, Entity>,
    cells: Vec<Option<u16>>,
    territory: Option<Handle<Image>>,
    px_per_cell: u32,
}

impl SceneState {
    pub fn is_built(&self) -> bool {
        self.built
    }
}

/// Remove the current board, ready for the next match's.
pub fn clear_board(
    commands: &mut Commands,
    st: &mut SceneState,
    board: &Query<Entity, With<OnBoard>>,
    images: &mut Assets<Image>,
) {
    for e in board {
        commands.entity(e).despawn();
    }
    if let Some(t) = st.territory.take() {
        images.remove(&t);
    }
    *st = SceneState::default();
}

/// Build the board once the first keyframe arrives.
#[allow(clippy::too_many_arguments)]
pub fn build_board(
    mut commands: Commands,
    mut st: ResMut<SceneState>,
    mut rig: ResMut<Rig>,
    mut view: ResMut<StartView>,
    screen: Res<Screen>,
    s: Res<Session>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(m) = s.mirror.as_ref() else { return };
    if st.built || m.players.is_empty() {
        return;
    }
    st.built = true;
    st.w = m.w;
    st.h = m.h;
    let (w, h) = (f32::from(m.w), f32::from(m.h));
    *rig = Rig::new(Vec2::new(w, h));
    if let Some((f, z, y)) = view.0.take() {
        // A view asked for on the command line wins.
        rig.snap_to(f, z, y);
    } else if *screen == Screen::Menu {
        let (f, z, y) = crate::menu::backdrop_view(rig.board(), 0.0);
        rig.snap_to(f, z, y);
        rig.tilt = crate::menu::BACKDROP_TILT;
    } else if let Some(me) = s.you().and_then(|p| m.players.get(usize::from(p))) {
        // Start looking at your own core.
        let c = Vec2::new(f32::from(me.core.0) + 1.0, f32::from(me.core.1) + 1.0);
        rig.snap_to(c, crate::camera::DEFAULT_ZOOM, 0.0);
    }

    // The board: dark, slightly glossy.
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(w, h))),
        MeshMaterial3d(mats.add(StandardMaterial {
            base_color: palette::BOARD,
            metallic: 0.0,
            perceptual_roughness: 0.55,
            reflectance: 0.25,
            ..default()
        })),
        Transform::from_xyz(w / 2.0, 0.0, h / 2.0),
        OnBoard,
    ));
    // The lattice.
    let mut lines = Vec::new();
    for x in 0..=m.w {
        lines.push((Vec2::new(f32::from(x), 0.0), Vec2::new(f32::from(x), h)));
    }
    for y in 0..=m.h {
        lines.push((Vec2::new(0.0, f32::from(y)), Vec2::new(w, f32::from(y))));
    }
    let lattice = mats.add(StandardMaterial {
        base_color: palette::GRID,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(strips(&lines, 0.025, 0.002))),
        MeshMaterial3d(lattice.clone()),
        Lattice(lattice),
        NotShadowCaster,
        OnBoard,
    ));
    // Claims: one texel block per cell, patterned per player.
    let ppc = (2048 / u32::from(m.w.max(m.h))).clamp(4, 16);
    st.px_per_cell = ppc;
    let mut img = Image::new_fill(
        Extent3d {
            width: u32::from(m.w) * ppc,
            height: u32::from(m.h) * ppc,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    let tex = images.add(img);
    st.territory = Some(tex.clone());
    st.cells = vec![None; usize::from(m.w) * usize::from(m.h)];
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(w, h))),
        MeshMaterial3d(mats.add(StandardMaterial {
            base_color_texture: Some(tex),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(w / 2.0, 0.004, h / 2.0),
        NotShadowCaster,
        OnBoard,
    ));

    // Markers for your standing orders, one per drone kind, shown when set.
    let colour = palette::team(s.you().unwrap_or(0));
    let mark = mats.add(StandardMaterial {
        base_color: colour.with_alpha(0.6),
        emissive: palette::glow(colour, 4.0),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    let guard = s.rules().guard_cells as f32;
    for kind in 0..3 {
        // Riggers: a small ring. Lancers: a ring the size of the area they
        // guard. Sappers: a ring with a tall beacon, visible from afar.
        let (r, beam) = match kind {
            0 => (0.3, 0.5),
            1 => (guard, 0.9),
            _ => (0.45, 2.0),
        };
        commands
            .spawn((
                Transform::default(),
                Visibility::Hidden,
                OrderMark(kind),
                OnBoard,
            ))
            .with_children(|c| {
                c.spawn((
                    Mesh3d(meshes.add(Torus::new(r - 0.035, r + 0.035))),
                    MeshMaterial3d(mark.clone()),
                    Transform::from_xyz(0.0, 0.03, 0.0),
                    NotShadowCaster,
                ));
                c.spawn((
                    Mesh3d(meshes.add(Cylinder::new(0.03, beam))),
                    MeshMaterial3d(mark.clone()),
                    Transform::from_xyz(0.0, beam / 2.0, 0.0),
                    NotShadowCaster,
                ));
            });
    }
}

/// Marks where one of your standing orders points (by drone kind index).
#[derive(Component)]
pub struct OrderMark(usize);

/// Show your standing orders where they point.
pub fn sync_orders(
    s: Res<Session>,
    screen: Res<Screen>,
    mut q: Query<(&OrderMark, &mut Transform, &mut Visibility)>,
) {
    // The menu's backdrop match is all AI: no orders of yours to show.
    let focus = s
        .mirror
        .as_ref()
        .filter(|_| *screen == Screen::Game)
        .zip(s.you())
        .and_then(|(m, me)| m.players.get(usize::from(me)))
        .map_or([None; 3], |p| p.focus);
    for (mark, mut tf, mut vis) in &mut q {
        let want = match focus[mark.0] {
            Some((x, y)) => {
                tf.translation = Vec3::new(f32::from(x), 0.0, f32::from(y));
                Visibility::Inherited
            }
            None => Visibility::Hidden,
        };
        if *vis != want {
            *vis = want;
        }
    }
}

/// Flat quads along `lines` (in board units), `width` wide, at height `y`.
fn strips(lines: &[(Vec2, Vec2)], width: f32, y: f32) -> Mesh {
    let mut pos = Vec::new();
    let mut idx = Vec::new();
    for &(a, b) in lines {
        let d = (b - a).normalize_or_zero();
        let n = Vec2::new(-d.y, d.x) * width / 2.0;
        let (a, b) = (a - d * width / 2.0, b + d * width / 2.0);
        let i = pos.len() as u32;
        for p in [a - n, a + n, b + n, b - n] {
            pos.push([p.x, y, p.y]);
        }
        idx.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }
    let normals = vec![[0.0, 1.0, 0.0]; pos.len()];
    let uvs = vec![[0.0, 0.0]; pos.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(idx))
}

/// Bring the scene in line with the mirror's board structure.
#[allow(clippy::too_many_arguments)]
pub fn sync_structure(
    mut commands: Commands,
    mut st: ResMut<SceneState>,
    mut s: ResMut<Session>,
    kit: Res<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    time: Res<Time>,
) {
    if !st.built || st.rev == s.structure_rev {
        return;
    }
    st.rev = s.structure_rev;
    let events: Vec<EventView> = std::mem::take(&mut s.events);
    let Some(m) = s.mirror.as_ref() else { return };

    // Nodes.
    let mut seen = std::collections::HashSet::new();
    for y in 0..=m.h {
        for x in 0..=m.w {
            let i = m.point_index(x, y);
            let Some(n) = m.nodes[i] else { continue };
            seen.insert(i);
            let sapped = n.sap > 0 && n.state != 2;
            let key = (n.owner, n.state, sapped);
            if st.nodes.get(&i).is_some_and(|e| e.1 == key) {
                continue;
            }
            if let Some((e, _)) = st.nodes.remove(&i) {
                commands.entity(e).despawn();
            }
            let e = spawn_node(&mut commands, &kit, x, y, n.owner, n.state, sapped);
            st.nodes.insert(i, (e, key));
        }
    }
    let gone: Vec<usize> = st
        .nodes
        .keys()
        .filter(|i| !seen.contains(i))
        .copied()
        .collect();
    for i in gone {
        if let Some((e, _)) = st.nodes.remove(&i) {
            commands.entity(e).despawn();
        }
    }

    // Cores.
    for p in &m.players {
        let alive = p.alive;
        if st.cores.get(&p.id).is_some_and(|c| c.1 == alive) {
            continue;
        }
        if let Some((e, _)) = st.cores.remove(&p.id) {
            commands.entity(e).despawn();
        }
        let e = spawn_core(
            &mut commands,
            &kit,
            Vec2::new(f32::from(p.core.0) + 1.0, f32::from(p.core.1) + 1.0),
            p.id,
            alive,
        );
        st.cores.insert(p.id, (e, alive));
    }

    // Claims texture and walls.
    let mut changed_players = std::collections::BTreeSet::new();
    let ppc = st.px_per_cell;
    let mut changed_cells = Vec::new();
    for y in 0..m.h {
        for x in 0..m.w {
            let i = m.cell_index(x, y);
            let o = m.cells[i];
            if st.cells[i] != o {
                changed_players.extend(st.cells[i]);
                changed_players.extend(o);
                st.cells[i] = o;
                changed_cells.push((x, y, o));
            }
        }
    }
    // Only touch the texture when something changed: taking it mutably
    // re-uploads the whole image.
    if !changed_cells.is_empty()
        && let Some(mut img) = st.territory.as_ref().and_then(|h| images.get_mut(h))
    {
        let width = u32::from(m.w) * ppc;
        let data = img.data.get_or_insert_with(Vec::new);
        for (x, y, o) in changed_cells {
            paint_cell(data, width, ppc, x, y, o);
        }
    }
    for p in changed_players {
        if let Some(e) = st.walls.remove(&p) {
            commands.entity(e).despawn();
        }
        let edges = claim_edges(m, p);
        if !edges.is_empty() {
            let e = commands
                .spawn((
                    Mesh3d(meshes.add(strips(&edges, 0.09, 0.012))),
                    kit.p(&kit.wall, p),
                    NotShadowCaster,
                    OnBoard,
                ))
                .id();
            st.walls.insert(p, e);
        }
    }

    // Shards.
    let mut shard_seen = std::collections::HashSet::new();
    for y in 0..m.h {
        for x in 0..m.w {
            let i = m.cell_index(x, y);
            if !m.shards[i] {
                continue;
            }
            shard_seen.insert(i);
            st.shards
                .entry(i)
                .or_insert_with(|| spawn_shard(&mut commands, &kit, x, y));
        }
    }
    let gone: Vec<usize> = st
        .shards
        .keys()
        .filter(|i| !shard_seen.contains(i))
        .copied()
        .collect();
    for i in gone {
        if let Some(e) = st.shards.remove(&i) {
            commands.entity(e).despawn();
        }
    }

    // A capture ripple where each player's new claims landed this snapshot.
    let mut claimed: HashMap<u16, (Vec2, u32)> = HashMap::new();
    for e in &events {
        if let EventView::Claimed { player, x, y } = *e {
            let c = claimed.entry(player).or_insert((Vec2::ZERO, 0));
            c.0 += Vec2::new(f32::from(x) + 0.5, f32::from(y) + 0.5);
            c.1 += 1;
        }
    }
    let now = time.elapsed_secs();
    for (p, (sum, n)) in claimed {
        if n == 0 || n > 200 {
            continue; // the opening keyframe's claims aren't news
        }
        let c = sum / n as f32;
        let colour = palette::team(p);
        let mat = mats.add(StandardMaterial {
            base_color: colour,
            emissive: palette::glow(colour, 5.0),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(Annulus::new(0.95, 1.0).mesh().resolution(48).build())),
            MeshMaterial3d(mat.clone()),
            Transform::from_xyz(c.x, 0.02, c.y).with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
            Ripple {
                born: now,
                mat,
                colour,
            },
            NotShadowCaster,
            OnBoard,
        ));
    }
}

fn paint_cell(data: &mut [u8], width: u32, ppc: u32, x: u16, y: u16, owner: Option<u16>) {
    let pat = owner.map(palette::pattern);
    let rgb = owner.map_or([0, 0, 0], palette::team_srgba);
    for py in 0..ppc {
        for px in 0..ppc {
            // Pattern coordinates in 0..8 regardless of resolution.
            let (u, v) = (
                px as f32 * 8.0 / ppc as f32 + 0.25,
                py as f32 * 8.0 / ppc as f32 + 0.25,
            );
            let mark = match pat {
                None => false,
                Some(Pattern::Diamond) => {
                    let d = (u - 4.0).abs() + (v - 4.0).abs();
                    (2.0..2.9).contains(&d)
                }
                Some(Pattern::Stripes) => ((u + v) as u32).is_multiple_of(4),
                Some(Pattern::Dots) => [(2.0, 2.0), (6.0, 6.0), (2.0, 6.0), (6.0, 2.0)]
                    .iter()
                    .any(|&(cx, cy)| (u - cx).powi(2) + (v - cy).powi(2) < 0.8),
                Some(Pattern::Cross) => {
                    (u - 4.0).abs() < 0.6 && (v - 4.0).abs() < 2.5
                        || (v - 4.0).abs() < 0.6 && (u - 4.0).abs() < 2.5
                }
            };
            let alpha = match (owner, mark) {
                (None, _) => 0,
                (Some(_), false) => 44,
                (Some(_), true) => 120,
            };
            let i = (((u32::from(y) * ppc + py) * width + u32::from(x) * ppc + px) * 4) as usize;
            if let Some(px) = data.get_mut(i..i + 4) {
                px.copy_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
            }
        }
    }
}

/// The borders of `p`'s claim, as lattice segments.
fn claim_edges(m: &Mirror, p: u16) -> Vec<(Vec2, Vec2)> {
    let own = |x: i32, y: i32| {
        x >= 0
            && y >= 0
            && x < i32::from(m.w)
            && y < i32::from(m.h)
            && m.owner(x as u16, y as u16) == Some(p)
    };
    let mut out = Vec::new();
    for y in 0..i32::from(m.h) {
        for x in 0..i32::from(m.w) {
            if !own(x, y) {
                continue;
            }
            let (fx, fy) = (x as f32, y as f32);
            if !own(x, y - 1) {
                out.push((Vec2::new(fx, fy), Vec2::new(fx + 1.0, fy)));
            }
            if !own(x, y + 1) {
                out.push((Vec2::new(fx, fy + 1.0), Vec2::new(fx + 1.0, fy + 1.0)));
            }
            if !own(x - 1, y) {
                out.push((Vec2::new(fx, fy), Vec2::new(fx, fy + 1.0)));
            }
            if !own(x + 1, y) {
                out.push((Vec2::new(fx + 1.0, fy), Vec2::new(fx + 1.0, fy + 1.0)));
            }
        }
    }
    out
}

fn part(kit: &Kit, mesh: &str, m: MeshMaterial3d<StandardMaterial>, t: Transform) -> impl Bundle {
    (kit.mesh(mesh), m, t)
}

fn spawn_node(
    commands: &mut Commands,
    kit: &Kit,
    x: u16,
    y: u16,
    owner: u16,
    state: u8,
    sapped: bool,
) -> Entity {
    let on = state == 1;
    let dark = state == 2;
    let mast_h = if on { 0.34 } else { 0.20 };
    let top = 0.06 + mast_h;
    let mut e = commands.spawn((
        Transform::from_xyz(f32::from(x), 0.0, f32::from(y)),
        Visibility::default(),
        OnBoard,
    ));
    e.with_children(|c| {
        c.spawn(part(
            kit,
            "node_base",
            mat(&kit.steel2),
            Transform::from_xyz(0.0, 0.03, 0.0),
        ));
        c.spawn(part(
            kit,
            if on { "node_mast_on" } else { "node_mast_off" },
            mat(&kit.steel),
            Transform::from_xyz(0.0, 0.06 + mast_h / 2.0, 0.0),
        ));
        let band = if dark {
            mat(&kit.dark_band)
        } else {
            kit.p(&kit.glow, owner)
        };
        c.spawn(part(
            kit,
            "node_band",
            band,
            Transform::from_xyz(0.0, 0.18, 0.0),
        ));
        c.spawn(part(
            kit,
            "node_head",
            mat(&kit.darkm),
            Transform::from_xyz(0.0, top + 0.025, 0.0),
        ));
        let bulb = if on {
            kit.p(&kit.bulb, owner)
        } else {
            mat(&kit.bulb_off)
        };
        let mut b = c.spawn(part(
            kit,
            "node_bulb",
            bulb,
            Transform::from_xyz(0.0, top + 0.08, 0.0),
        ));
        if sapped {
            // A node being sapped sputters like a failing light; each one
            // out of step with its neighbours.
            b.insert(Flicker(f32::from(x) * 0.37 + f32::from(y) * 0.71));
        }
    });
    e.id()
}

fn spawn_core(commands: &mut Commands, kit: &Kit, at: Vec2, owner: u16, alive: bool) -> Entity {
    let mut e = commands.spawn((
        Transform::from_xyz(at.x, 0.0, at.y),
        Visibility::default(),
        OnBoard,
    ));
    e.with_children(|c| {
        let rot8 = Quat::from_rotation_y(PI / 8.0);
        c.spawn(part(
            kit,
            "core_base",
            mat(&kit.core_a),
            Transform::from_xyz(0.0, 0.06, 0.0).with_rotation(rot8),
        ));
        c.spawn(part(
            kit,
            "core_tier",
            mat(&kit.core_b),
            Transform::from_xyz(0.0, 0.26, 0.0).with_rotation(rot8),
        ));
        let trim = if alive {
            kit.p(&kit.glow, owner)
        } else {
            mat(&kit.darkm)
        };
        c.spawn(part(
            kit,
            "core_ring",
            trim.clone(),
            Transform::from_xyz(0.0, 0.33, 0.0).with_rotation(rot8),
        ));
        c.spawn(part(
            kit,
            "core_tower",
            mat(&kit.core_c),
            Transform::from_xyz(0.0, 0.725, 0.0),
        ));
        c.spawn(part(
            kit,
            "core_band",
            trim,
            Transform::from_xyz(0.0, 0.77, 0.0),
        ));
        c.spawn(part(
            kit,
            "core_cap",
            mat(&kit.darkm),
            Transform::from_xyz(0.0, 1.115, 0.0),
        ));
        for k in 0..4 {
            let a = FRAC_PI_4 + k as f32 * FRAC_PI_2;
            let (px, pz) = (0.62 * a.cos(), 0.62 * a.sin());
            let r = Quat::from_rotation_y(-a);
            c.spawn(part(
                kit,
                "core_pod",
                mat(&kit.core_b),
                Transform::from_xyz(px, 0.49, pz).with_rotation(r),
            ));
            c.spawn(part(
                kit,
                "core_post",
                mat(&kit.steel),
                Transform::from_xyz(px, 0.67, pz).with_rotation(r),
            ));
        }
        if alive {
            // The luminous tabletop's light column, rising from the reactor.
            c.spawn(part(
                kit,
                "core_beam",
                kit.p(&kit.bulb, owner),
                Transform::from_xyz(0.0, 1.78, 0.0),
            ));
            for (k, hgt) in [1.42f32, 1.78, 2.14].into_iter().enumerate() {
                c.spawn((
                    part(
                        kit,
                        "core_halo",
                        kit.p(&kit.glow, owner),
                        Transform::from_xyz(0.0, hgt, 0.0),
                    ),
                    Spin(k as f32 * 1.3),
                ));
            }
        }
    });
    e.id()
}

fn spawn_shard(commands: &mut Commands, kit: &Kit, x: u16, y: u16) -> Entity {
    let mut e = commands.spawn((
        Transform::from_xyz(f32::from(x) + 0.5, 0.0, f32::from(y) + 0.5),
        Visibility::default(),
        Bob(f32::from(x) * 0.7 + f32::from(y) * 1.3),
        OnBoard,
    ));
    e.with_children(|c| {
        for (dx, dz, s, tilt) in [
            (0.0, 0.0, 1.0, 0.0),
            (0.09, 0.05, 0.7, 0.35),
            (-0.08, 0.04, 0.75, -0.4),
            (0.02, -0.09, 0.55, 0.2),
        ] {
            let t = Transform::from_xyz(dx, 0.21 * s, dz)
                .with_rotation(Quat::from_rotation_z(tilt) * Quat::from_rotation_x(tilt * 0.5))
                .with_scale(Vec3::splat(s));
            c.spawn(part(kit, "crystal", mat(&kit.ice), t));
        }
    });
    e.id()
}

fn spawn_drone(commands: &mut Commands, kit: &Kit, owner: u16, kind: u8, at: Vec2) -> Entity {
    let mut e = commands.spawn((
        Transform::from_xyz(at.x, 0.0, at.y),
        Visibility::default(),
        DroneRoot {
            heading: 0.0,
            last: at,
        },
        OnBoard,
    ));
    let paint = kit.p(&kit.paint, owner);
    e.with_children(|c| {
        c.spawn((
            part(
                kit,
                "under",
                kit.p(&kit.under, owner),
                Transform::from_xyz(0.0, 0.02, 0.0),
            ),
            NotShadowCaster,
        ));
        match kind {
            0 => {
                // Rigger: a hovering worker with two arms.
                let mut body = c.spawn((
                    Transform::from_xyz(0.0, 0.0, 0.0),
                    Visibility::default(),
                    Bob(at.x),
                ));
                body.with_children(|b| {
                    b.spawn(part(
                        kit,
                        "rig_hull",
                        mat(&kit.hull),
                        Transform::from_xyz(0.0, 0.40, 0.0),
                    ));
                    b.spawn(part(
                        kit,
                        "rig_top",
                        paint.clone(),
                        Transform::from_xyz(0.0, 0.51, 0.0),
                    ));
                    b.spawn(part(
                        kit,
                        "rig_upper",
                        mat(&kit.darkm),
                        Transform::from_xyz(-0.03, 0.57, 0.0),
                    ));
                    for side in [-1.0, 1.0] {
                        b.spawn(part(
                            kit,
                            "rig_arm",
                            mat(&kit.steel),
                            Transform::from_xyz(0.33, 0.33, side * 0.13),
                        ));
                    }
                    b.spawn(part(
                        kit,
                        "lamp",
                        mat(&kit.lamp),
                        Transform::from_xyz(0.27, 0.44, 0.0),
                    ));
                });
            }
            1 => {
                // Lancer: a tracked twin-gun tank.
                for side in [-1.0, 1.0] {
                    c.spawn(part(
                        kit,
                        "lan_track",
                        mat(&kit.darkm),
                        Transform::from_xyz(0.0, 0.07, side * 0.22),
                    ));
                    c.spawn(part(
                        kit,
                        "lan_barrel",
                        mat(&kit.darkm),
                        Transform::from_xyz(0.33, 0.37, side * 0.06),
                    ));
                }
                c.spawn(part(
                    kit,
                    "lan_hull",
                    mat(&kit.hull),
                    Transform::from_xyz(0.0, 0.225, 0.0),
                ));
                c.spawn(part(
                    kit,
                    "lan_turret",
                    paint.clone(),
                    Transform::from_xyz(0.02, 0.365, 0.0),
                ));
                c.spawn(part(
                    kit,
                    "lamp",
                    mat(&kit.lamp),
                    Transform::from_xyz(0.30, 0.26, 0.0),
                ));
            }
            _ => {
                // Sapper: a legged crawler with a drill.
                for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    c.spawn(part(
                        kit,
                        "sap_leg",
                        mat(&kit.darkm),
                        Transform::from_xyz(sx * 0.16, 0.08, sz * 0.23),
                    ));
                }
                c.spawn(part(
                    kit,
                    "sap_body",
                    mat(&kit.hull),
                    Transform::from_xyz(0.0, 0.17, 0.0),
                ));
                c.spawn(part(
                    kit,
                    "sap_top",
                    paint.clone(),
                    Transform::from_xyz(0.0, 0.295, 0.0),
                ));
                c.spawn(part(
                    kit,
                    "sap_drill",
                    mat(&kit.steel),
                    Transform::from_xyz(0.42, 0.17, 0.0)
                        .with_rotation(Quat::from_rotation_z(-FRAC_PI_2)),
                ));
                c.spawn(part(
                    kit,
                    "lamp",
                    mat(&kit.lamp),
                    Transform::from_xyz(0.24, 0.24, 0.0),
                ));
            }
        }
    });
    e.id()
}

/// Drones move every frame: interpolated between snapshots, facing where
/// they're going.
pub fn sync_drones(
    mut commands: Commands,
    mut st: ResMut<SceneState>,
    s: Res<Session>,
    kit: Res<Kit>,
    time: Res<Time>,
    mut q: Query<(&mut Transform, &mut DroneRoot)>,
) {
    if !st.built {
        return;
    }
    let Some(m) = s.mirror.as_ref() else { return };
    let tick = s.draw_tick;
    let dt = time.delta_secs();
    for (&id, t) in &m.drones {
        let (x, y) = t.pos(tick);
        let at = Vec2::new(x as f32, y as f32);
        let e = *st
            .drones
            .entry(id)
            .or_insert_with(|| spawn_drone(&mut commands, &kit, t.owner, t.kind, at));
        if let Ok((mut tf, mut root)) = q.get_mut(e) {
            let mv = at - root.last;
            if mv.length_squared() > 1e-6 {
                let want = (-mv.y).atan2(mv.x);
                let mut d = want - root.heading;
                d = (d + PI).rem_euclid(TAU) - PI;
                root.heading += d * (1.0 - (-12.0 * dt).exp());
            }
            root.last = at;
            tf.translation = Vec3::new(at.x, 0.0, at.y);
            tf.rotation = Quat::from_rotation_y(root.heading);
        }
    }
    let gone: Vec<u32> = st
        .drones
        .keys()
        .filter(|id| !m.drones.contains_key(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(e) = st.drones.remove(&id) {
            commands.entity(e).despawn();
        }
    }
}

type RippleQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static mut Transform, &'static Ripple), (Without<Spin>, Without<Bob>)>;

/// Frame-time animation: halo rings, bobbing shards and riggers, flicker,
/// ripples, and the lattice fading at the strategic zoom.
#[allow(clippy::too_many_arguments)]
pub fn animate(
    mut commands: Commands,
    time: Res<Time>,
    mut spin: Query<(&mut Transform, &Spin), Without<Bob>>,
    mut bob: Query<(&mut Transform, &Bob), Without<Spin>>,
    mut flicker: Query<(&mut Visibility, &Flicker)>,
    mut ripples: RippleQuery,
    lattice: Query<&Lattice>,
    rig: Res<Rig>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let t = time.elapsed_secs();
    for (mut tf, s) in &mut spin {
        let k = 0.8 + 0.2 * (t * 1.6 + s.0).sin();
        tf.scale = Vec3::new(k, 1.0, 1.0 + 0.4 * (1.0 - k));
    }
    for (mut tf, b) in &mut bob {
        tf.translation.y = 0.04 * (t * 2.2 + b.0).sin() + 0.04;
    }
    for (mut v, f) in &mut flicker {
        // Mostly lit, with brief dropouts at uneven intervals: two slow
        // waves only dip below the line together now and then.
        let k = (t * 13.1 + f.0).sin() + (t * 21.7 + 2.1 * f.0).sin();
        let want = if k > -1.1 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
    for (e, mut tf, r) in &mut ripples {
        let age = t - r.born;
        if age > 1.2 {
            commands.entity(e).despawn();
            mats.remove(&r.mat);
        } else {
            let k = 0.3 + age * 1.6;
            tf.scale = Vec3::new(k, k, 1.0);
            if let Some(mut m) = mats.get_mut(&r.mat) {
                m.emissive = palette::glow(r.colour, 5.0 * (1.0 - age / 1.2).powi(2));
            }
        }
    }
    // Strategic view: the lattice fades so the territory map reads cleanly.
    if let Ok(l) = lattice.single()
        && let Some(mut m) = mats.get_mut(&l.0)
    {
        let t = ((rig.zoom - 0.7) / 0.25).clamp(0.0, 1.0);
        let a = 1.0 - 0.75 * t * t * (3.0 - 2.0 * t);
        if (m.base_color.alpha() - a).abs() > 0.005 {
            m.base_color = palette::GRID.with_alpha(a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_borders_trace_the_outline_and_skip_inner_edges() {
        let mut m = Mirror::new(6, 6);
        // An L of three cells for player 1, and one cell for player 2 touching it.
        for (x, y) in [(1, 1), (2, 1), (1, 2)] {
            let i = m.cell_index(x, y);
            m.cells[i] = Some(1);
        }
        let i = m.cell_index(2, 2);
        m.cells[i] = Some(2);
        let e1 = claim_edges(&m, 1);
        assert_eq!(e1.len(), 8, "an L-tromino has a perimeter of 8: {e1:?}");
        let e2 = claim_edges(&m, 2);
        assert_eq!(e2.len(), 4);
        // The shared edges between the two players appear in both outlines.
        let shared = e1.iter().filter(|a| e2.contains(a)).count();
        assert_eq!(shared, 2);
        assert!(claim_edges(&m, 3).is_empty());
    }

    #[test]
    fn claim_texture_has_a_fill_and_a_brighter_pattern() {
        let ppc = 8;
        let mut data = vec![0u8; (2 * ppc * ppc * 4) as usize];
        paint_cell(&mut data, 2 * ppc, ppc, 1, 0, Some(0));
        let alphas: Vec<u8> = data.chunks(4).map(|p| p[3]).collect();
        // The unowned left cell stays clear; the owned right cell has both levels.
        assert!(
            alphas
                .iter()
                .enumerate()
                .filter(|(i, _)| (*i as u32 % (2 * ppc)) < ppc)
                .all(|(_, &a)| a == 0)
        );
        assert!(alphas.contains(&44) && alphas.contains(&120));
        paint_cell(&mut data, 2 * ppc, ppc, 1, 0, None);
        assert!(
            data.chunks(4).all(|p| p[3] == 0),
            "releasing a cell clears it"
        );
    }
}
