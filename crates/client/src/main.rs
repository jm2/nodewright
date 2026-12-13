// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright, the game client.
//!
//! ```text
//! nodewright                          a game against the AI on this machine
//! nodewright --host [--humans N]      host on the LAN (others join you)
//! nodewright --join ADDR [--fp HEX]   join a host by address
//! nodewright --find                   join the first open game on the LAN
//! ```
//!
//! Every mode talks to an authoritative server (in-process for solo and
//! host) through the same protocol (ADR 0004).

mod camera;
mod hud;
mod input;
mod palette;
mod scene;
mod session;

use std::path::PathBuf;
use std::process::ExitCode;

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::DiagnosticsStore;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::window::{ExitCondition, PresentMode, WindowResolution};
use bevy::winit::WinitPlugin;

use session::{Mode, Options, Session};

const USAGE: &str = "usage: nodewright [--ai N] [--size N] [--seed N] [--name NAME]
                  [--host [--humans N] [--port P]] [--join ADDR [--fp HEX]] [--find]
                  [--no-vsync] [--no-shadows] [--no-bloom] [--autoplay]
                  [--screenshot PATH --after SECS [--res WxH] [--view X,Y,ZOOM,YAW]
                   [--cursor PX,PY] [--tool 0-4]]";

struct Cli {
    opts: Options,
    vsync: bool,
    gfx: scene::Graphics,
    shot: Option<Shot>,
    view: Option<(Vec2, f32, f32)>,
    cursor: Option<Vec2>,
    tool: usize,
}

/// Render offscreen, save one frame after `after` seconds of play, exit.
#[derive(Resource, Clone)]
struct Shot {
    path: PathBuf,
    after: f64,
    res: (u32, u32),
    image: Option<Handle<Image>>,
    started: Option<f64>,
    taken: bool,
}

fn parse() -> Result<Cli, String> {
    let mut args = std::env::args().skip(1);
    let mut ais = 1usize;
    let mut humans = 2usize;
    let mut port = net::DEFAULT_PORT;
    let mut mode = None;
    let mut name = std::env::var("USER").unwrap_or_else(|_| "Player".into());
    let mut size = 24u16;
    let mut seed = 0u64;
    let mut vsync = true;
    let mut gfx = scene::Graphics {
        shadows: true,
        bloom: true,
    };
    let mut autoplay = false;
    let mut shot_path = None;
    let mut after = 20.0;
    let mut res = (1600, 900);
    let mut view = None;
    let mut cursor = None;
    let mut tool = 0;
    let mut host = false;
    let mut join: Option<std::net::SocketAddr> = None;
    let mut fp = None;
    let mut seed_given = false;
    fn num<T: std::str::FromStr>(v: Option<String>, flag: &str) -> Result<T, String> {
        v.and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("{flag} needs a number"))
    }
    while let Some(a) = args.next() {
        match a.as_str() {
            "--ai" => ais = num(args.next(), "--ai")?,
            "--humans" => humans = num(args.next(), "--humans")?,
            "--port" => port = num(args.next(), "--port")?,
            "--size" => size = num(args.next(), "--size")?,
            "--seed" => {
                seed = num(args.next(), "--seed")?;
                seed_given = true;
            }
            "--name" => name = args.next().ok_or("--name needs a name")?,
            "--host" => host = true,
            "--join" => {
                let a = args.next().ok_or("--join needs an address")?;
                let a = if a.contains(':') {
                    a
                } else {
                    format!("{a}:{}", net::DEFAULT_PORT)
                };
                join = Some(a.parse().map_err(|e| format!("--join: {e}"))?);
            }
            "--fp" => {
                fp = Some(
                    net::Fingerprint::from_hex(&args.next().ok_or("--fp needs a fingerprint")?)
                        .ok_or("--fp: not a fingerprint")?,
                )
            }
            "--find" => mode = Some(Mode::Discover),
            "--no-vsync" => vsync = false,
            "--no-shadows" => gfx.shadows = false,
            "--no-bloom" => gfx.bloom = false,
            "--autoplay" => autoplay = true,
            "--screenshot" => {
                shot_path = Some(PathBuf::from(
                    args.next().ok_or("--screenshot needs a path")?,
                ))
            }
            "--after" => after = num(args.next(), "--after")?,
            "--res" => {
                let v = args.next().ok_or("--res needs WxH")?;
                let (w, h) = v.split_once('x').ok_or("--res needs WxH")?;
                res = (
                    w.parse().map_err(|_| "--res: bad width")?,
                    h.parse().map_err(|_| "--res: bad height")?,
                );
            }
            "--view" => {
                let v = args.next().ok_or("--view needs X,Y,ZOOM,YAW")?;
                let f: Vec<f32> = v.split(',').filter_map(|s| s.parse().ok()).collect();
                let [x, y, z, yaw] = f[..] else {
                    return Err("--view needs X,Y,ZOOM,YAW".into());
                };
                view = Some((Vec2::new(x, y), z, yaw.to_radians()));
            }
            "--cursor" => {
                let v = args.next().ok_or("--cursor needs PX,PY")?;
                let (x, y) = v.split_once(',').ok_or("--cursor needs PX,PY")?;
                cursor = Some(Vec2::new(
                    x.parse().map_err(|_| "--cursor: bad x")?,
                    y.parse().map_err(|_| "--cursor: bad y")?,
                ));
            }
            "--tool" => tool = num::<usize>(args.next(), "--tool")?.min(4),
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown option {other}\n{USAGE}")),
        }
    }
    if !seed_given {
        seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs());
    }
    let mode = match (mode, join, host) {
        (Some(m), _, _) => m,
        (None, Some(addr), _) => Mode::Join { addr, pin: fp },
        (None, None, true) => Mode::Host { humans, ais, port },
        (None, None, false) => Mode::Solo { ais: ais.max(1) },
    };
    let shot = shot_path.map(|path| Shot {
        path,
        after,
        res,
        image: None,
        started: None,
        taken: false,
    });
    Ok(Cli {
        opts: Options {
            mode,
            name,
            size: size.clamp(8, 512),
            seed,
            snapshot_hz: 30,
            autoplay: autoplay || shot.is_some(),
        },
        vsync,
        gfx,
        shot,
        view,
        cursor,
        tool,
    })
}

fn main() -> ExitCode {
    let cli = match parse() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let mut app = App::new();
    let window = if cli.shot.is_some() {
        WindowPlugin {
            primary_window: None,
            exit_condition: ExitCondition::DontExit,
            ..default()
        }
    } else {
        WindowPlugin {
            primary_window: Some(Window {
                title: "Nodewright".into(),
                resolution: WindowResolution::new(1600, 900),
                present_mode: if cli.vsync {
                    PresentMode::AutoVsync
                } else {
                    PresentMode::AutoNoVsync
                },
                ..default()
            }),
            ..default()
        }
    };
    if cli.shot.is_some() {
        // Offscreen: no display server needed, and the loop runs flat out so
        // the printed frame rate measures the renderer, not a window cap.
        app.add_plugins((
            DefaultPlugins.set(window).disable::<WinitPlugin>(),
            ScheduleRunnerPlugin::run_loop(std::time::Duration::ZERO),
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(window));
    }
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .insert_resource(ClearColor(palette::BG))
        .insert_resource(cli.gfx)
        .insert_resource(Session::start(cli.opts.clone()))
        .insert_resource({
            let mut rig = camera::Rig::new(Vec2::splat(f32::from(cli.opts.size)));
            if let Some((f, z, y)) = cli.view {
                rig.snap_to(f, z, y);
            }
            rig
        })
        .init_resource::<scene::SceneState>()
        .insert_resource(input::Pointer::with_tool(input::Tool::TRAY[cli.tool].0))
        .insert_resource(camera::VirtualCursor(cli.cursor))
        .init_resource::<input::Preview>()
        .add_systems(
            Startup,
            (
                spawn_camera,
                scene::setup_kit,
                input::setup_ghost,
                hud::setup.after(spawn_camera),
            ),
        )
        .add_systems(
            Update,
            (
                session::pump,
                scene::build_board,
                scene::sync_structure,
                input::refresh_preview,
                camera::control,
                camera::apply,
                input::pick_and_act,
                input::show_ghost,
                scene::sync_drones,
                scene::animate,
                hud::update,
                hud::recolour_swatches,
            )
                .chain(),
        );
    if let Some(shot) = cli.shot {
        app.insert_resource(shot)
            .add_systems(Update, take_screenshot.after(hud::update));
    }
    app.run();
    ExitCode::SUCCESS
}

fn spawn_camera(
    mut commands: Commands,
    rig: Res<camera::Rig>,
    gfx: Res<scene::Graphics>,
    shot: Option<ResMut<Shot>>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut cam = commands.spawn((
        Camera3d::default(),
        Camera {
            clear_color: ClearColorConfig::Custom(palette::BG),
            ..default()
        },
        camera::projection(),
        Tonemapping::TonyMcMapface,
        Bloom {
            intensity: 0.22,
            ..Bloom::NATURAL
        },
        rig.transform(),
        camera::MainCamera,
    ));
    if let Some(mut shot) = shot {
        let (w, h) = shot.res;
        let mut img = Image::new_fill(
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        img.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC
            | TextureUsages::COPY_DST
            | TextureUsages::RENDER_ATTACHMENT;
        let handle = images.add(img);
        cam.insert(RenderTarget::Image(handle.clone().into()));
        shot.image = Some(handle);
    }
    if !gfx.bloom {
        cam.remove::<Bloom>();
    }
    let id = cam.id();
    commands.insert_resource(hud::UiCamera(id));
}

fn take_screenshot(
    mut commands: Commands,
    mut shot: ResMut<Shot>,
    s: Res<Session>,
    time: Res<Time>,
    diags: Res<DiagnosticsStore>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs_f64();
    if let session::Status::Closed(why) = &s.status {
        eprintln!("closed: {why}");
        exit.write(AppExit::error());
        return;
    }
    // NW_TRACE=1 prints the session state once a second (debugging aid).
    if std::env::var_os("NW_TRACE").is_some() && (now.fract() < time.delta_secs_f64()) {
        let fps = diags
            .get(&FrameTimeDiagnosticsPlugin::FPS)
            .and_then(|d| d.smoothed())
            .unwrap_or(0.0);
        let m = s.mirror.as_ref();
        eprintln!(
            "t={now:.1} {:?} tick={:?} players={:?} drones={:?} fps={fps:.0}",
            s.status,
            m.map(|m| m.tick),
            m.map(|m| m.players.len()),
            m.map(|m| m.drones.len())
        );
    }
    if s.mirror.as_ref().is_none_or(|m| m.players.is_empty()) {
        return;
    }
    let started = *shot.started.get_or_insert(now);
    if shot.taken || now - started < shot.after {
        return;
    }
    shot.taken = true;
    let fps = diags
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.average())
        .unwrap_or(0.0);
    let drones = s.mirror.as_ref().map_or(0, |m| m.drones.len());
    eprintln!("{fps:.0} fps (average of recent frames), {drones} drones");
    let Some(image) = shot.image.clone() else {
        return;
    };
    let path = shot.path.clone();
    commands
        .spawn(Screenshot::image(image))
        .observe(save_to_disk(path.clone()))
        .observe(
            move |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                eprintln!("saved {}", path.display());
                exit.write(AppExit::Success);
            },
        );
}
