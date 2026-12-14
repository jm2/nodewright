// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright, the game client.
//!
//! ```text
//! nodewright                          the main menu
//! nodewright --ai N                   straight into a game against N AI
//! nodewright --host [--humans N]      host on the LAN (others join you)
//! nodewright --join ADDR [--fp HEX]   join a host by address
//! nodewright --find                   join the first open game on the LAN
//! ```
//!
//! Every mode talks to an authoritative server (in-process for solo and
//! host) through the same protocol (ADR 0004).

// Release builds on Windows open no console window next to the game. Output
// can still be redirected (`nodewright.exe --help > help.txt`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod camera;
mod hud;
mod input;
mod menu;
mod palette;
mod playback;
mod scene;
mod session;
mod settings;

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
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
use bevy::winit::WinitPlugin;

use menu::{Menu, Page, Screen};
use session::{Mode, Options, Session};
use settings::Settings;

const USAGE: &str = "usage: nodewright [--ai N] [--size N] [--seed N] [--name NAME]
                  [--host [--humans N] [--port P]] [--join ADDR [--fp HEX]] [--find]
                  [--mode last|dominion|timed|endless] [--level easy|normal|hard]
                  [--no-vsync] [--no-shadows] [--no-bloom] [--autoplay]
                  [--screenshot PATH --after SECS [--res WxH] [--view X,Y,ZOOM,YAW]
                   [--cursor PX,PY] [--tool 0-4] [--menu [--page NAME]]]
With no game options it opens the main menu.";

struct Cli {
    opts: Options,
    /// Start in a match rather than the menu.
    direct: bool,
    page: Option<Page>,
    settings: Settings,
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
    let mut settings = Settings::load();
    let mut name = settings.name.clone();
    let mut size = 24u16;
    let mut seed = 0u64;
    let mut win = sim::WinRules::default();
    let mut level = settings.level;
    let mut autoplay = false;
    let mut direct = false;
    let mut force_menu = false;
    let mut page = None;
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
        if matches!(
            a.as_str(),
            "--ai" | "--humans" | "--host" | "--join" | "--find" | "--autoplay" | "--screenshot"
        ) {
            direct = true;
        }
        match a.as_str() {
            "--ai" => ais = num(args.next(), "--ai")?,
            "--humans" => humans = num(args.next(), "--humans")?,
            "--level" => {
                let v = args.next().unwrap_or_default();
                level = ai::Level::ALL
                    .into_iter()
                    .find(|l| l.name().eq_ignore_ascii_case(&v))
                    .ok_or("--level needs easy, normal or hard")?;
            }
            "--mode" => {
                win = match args.next().as_deref() {
                    Some("last") => sim::WinRules::LAST_STANDING,
                    Some("dominion") => sim::WinRules::DOMINION,
                    Some("timed") => sim::WinRules::TIMED,
                    Some("endless") => sim::WinRules::ENDLESS,
                    _ => return Err("--mode needs last, dominion, timed or endless".into()),
                }
            }
            "--menu" => force_menu = true,
            "--page" => {
                let v = args.next().ok_or("--page needs a name")?;
                let p = Page::parse(&v).ok_or_else(|| format!("--page: no page {v}"))?;
                // The match menus show over a match; the rest over the backdrop.
                force_menu |= !matches!(p, Page::Paused | Page::Result);
                page = Some(p);
            }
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
            "--no-vsync" => settings.vsync = false,
            "--no-shadows" => settings.shadows = false,
            "--no-bloom" => settings.bloom = false,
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
        seed = session::time_seed();
    }
    if force_menu {
        direct = false;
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
    let opts = if direct {
        Options {
            mode,
            name,
            size: size.clamp(8, 512),
            seed,
            snapshot_hz: 30,
            autoplay: autoplay || shot.is_some(),
            win,
            level,
        }
    } else {
        Options::backdrop(seed)
    };
    Ok(Cli {
        opts,
        direct,
        page,
        settings,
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
                present_mode: present_mode(&cli.settings),
                mode: window_mode(&cli.settings),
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
    let (screen, menu) = if cli.direct {
        let mut m = Menu::new(cli.page);
        m.last_game = Some(cli.opts.clone());
        (Screen::Game, m)
    } else {
        (
            Screen::Menu,
            Menu::new(Some(cli.page.unwrap_or(Page::Main))),
        )
    };
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .insert_resource(ClearColor(palette::BG))
        .insert_resource(cli.settings)
        .insert_resource(screen)
        .insert_resource(menu)
        .init_resource::<menu::Switch>()
        .insert_resource(Session::start(cli.opts.clone()))
        .insert_resource(camera::Rig::new(Vec2::splat(f32::from(cli.opts.size))))
        .insert_resource(scene::StartView(cli.view))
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
                menu::setup.after(hud::setup),
            ),
        )
        .add_systems(
            Update,
            (
                menu::switch_session,
                session::pump,
                menu::watch,
                scene::build_board,
                scene::sync_structure,
                input::refresh_preview,
                menu::navigate,
                menu::act,
                camera::control.run_if(menu::playing),
                camera::apply,
                input::pick_and_act.run_if(menu::playing),
                input::show_ghost,
                scene::sync_drones,
                scene::sync_orders,
                scene::animate,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                hud::show,
                hud::update.run_if(menu::in_game),
                hud::show_orders.run_if(menu::in_game),
                hud::recolour_swatches,
                menu::build,
                menu::refresh,
                apply_settings,
            )
                .chain()
                .after(scene::animate),
        );
    if let Some(shot) = cli.shot {
        app.insert_resource(shot)
            .add_systems(Update, take_screenshot.after(hud::update));
    }
    app.run();
    ExitCode::SUCCESS
}

fn present_mode(s: &Settings) -> PresentMode {
    if s.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}

fn window_mode(s: &Settings) -> WindowMode {
    if s.fullscreen {
        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
    } else {
        WindowMode::Windowed
    }
}

/// Settings changed in the menu take effect at once.
fn apply_settings(
    mut commands: Commands,
    settings: Res<Settings>,
    mut lights: Query<&mut DirectionalLight, With<scene::KeyLight>>,
    cams: Query<(Entity, Has<Bloom>), With<camera::MainCamera>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !settings.is_changed() {
        return;
    }
    for mut l in &mut lights {
        if l.shadow_maps_enabled != settings.shadows {
            l.shadow_maps_enabled = settings.shadows;
        }
    }
    for (e, has) in &cams {
        if settings.bloom && !has {
            commands.entity(e).insert(scene::bloom());
        } else if !settings.bloom && has {
            commands.entity(e).remove::<Bloom>();
        }
    }
    for mut w in &mut windows {
        let (p, m) = (present_mode(&settings), window_mode(&settings));
        if w.present_mode != p {
            w.present_mode = p;
        }
        if w.mode != m {
            w.mode = m;
        }
    }
}

fn spawn_camera(
    mut commands: Commands,
    rig: Res<camera::Rig>,
    settings: Res<Settings>,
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
        scene::bloom(),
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
    if !settings.bloom {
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
