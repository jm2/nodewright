// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright, the game client: everything but the command line, which is
//! in main.rs (desktop). The Android build starts it from crates/android.

mod alerts;
#[cfg(target_os = "android")]
mod android;
mod camera;
mod claims;
mod clipboard;
mod hud;
mod input;
mod menu;
mod minimap;
mod palette;
mod playback;
mod scene;
mod session;
mod settings;
mod sound;
mod touch;
#[cfg(target_os = "windows")]
mod windows;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::DiagnosticsStore;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::ecs::schedule::MainThreadExecutor;
use bevy::input::InputSystems;
use bevy::input::keyboard::Key;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::pbr::PbrPlugin;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::{GpuPreprocessingMode, GpuPreprocessingSupport};
#[cfg(target_os = "android")]
use bevy::render::error_handler::{RenderError, RenderErrorHandler, RenderErrorPolicy};
use bevy::render::pipelined_rendering::RenderExtractApp;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::settings::{Backends, InstanceFlags, WgpuSettings};
use bevy::render::view::NoIndirectDrawing;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::render::{RenderApp, RenderPlugin, RenderStartup, init_gpu_resource};
use bevy::window::{AppLifecycle, ExitCondition, PresentMode, WindowResolution};
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
#[cfg(target_os = "android")]
use bevy::window::{WindowFocused, WindowResized};
use bevy::winit::WinitPlugin;

use menu::{Menu, Page, Screen};
use session::{Mode, Options, Session};
use settings::Settings;

pub use sound::write_all as write_sounds;

/// The app's ID: the Linux packages' desktop entry, metainfo and icons, the
/// Flatpak, and the macOS bundle identifier are named for it.
pub const APP_ID: &str = "io.github.jm2.Nodewright";

/// Command-line usage (desktop).
pub const USAGE: &str = "usage: nodewright [--ai N] [--size N] [--seed N] [--name NAME]
                  [--host [--humans N] [--port P]] [--join ADDR [--fp HEX]] [--find]
                  [--mode last|dominion|timed|endless] [--level easy|normal|hard]
                  [--no-vsync] [--no-shadows] [--no-bloom] [--no-msaa] [--autoplay]
                  [--screenshot PATH --after SECS [--res WxH] [--view X,Y,ZOOM,YAW]
                   [--iso PATH [--iso-view X,Y,CELLS]]...
                   [--cursor PX,PY] [--tool 0-4] [--menu [--page NAME]]
                   [--density D]] [--touch]
       nodewright --write-sounds DIR    (save the game's sounds as WAV files)
With no game options it opens the main menu.";

/// How to start: the menu, or straight into a match, and the options for it.
pub struct Launch {
    opts: Options,
    /// Start in a match rather than the menu.
    direct: bool,
    page: Option<Page>,
    settings: Settings,
    shot: Option<Shot>,
    view: Option<(Vec2, f32, f32)>,
    cursor: Option<Vec2>,
    tool: usize,
    /// Lay the interface out for fingers (always on Android).
    touch: bool,
}

/// The interface is laid out for fingers: bigger targets, touch wording.
/// Set once at start (Android, or `--touch` to try it on a desktop).
static TOUCH_UI: AtomicBool = AtomicBool::new(cfg!(target_os = "android"));

/// Whether the interface is laid out for a touch screen.
pub(crate) fn touch_ui() -> bool {
    TOUCH_UI.load(Ordering::Relaxed)
}

/// The smallest thing a finger should have to hit, in logical px: Android's
/// 48 dp guideline, about 9 mm (design.md §6).
pub(crate) const TOUCH_TARGET: f32 = 48.0;

/// Render offscreen, save one frame after `after` seconds of play, exit.
#[derive(Resource, Clone)]
struct Shot {
    path: PathBuf,
    /// Isometric views of the same moment to save as well.
    iso: Vec<IsoView>,
    after: f64,
    res: (u32, u32),
    /// Physical pixels per logical pixel, as a phone's screen density
    /// (`--density 2.625` for a 420 dpi phone). Without it, the interface
    /// is sized as a desktop screen of this height would be.
    density: Option<f32>,
    image: Option<Handle<Image>>,
    started: Option<f64>,
    taken: bool,
    /// Isometric views saved so far, and when the next one is due.
    done: usize,
    due: Option<f64>,
}

/// An isometric picture: where to save it, and what it shows (a centre and
/// a width in cells, or the whole board).
#[derive(Clone)]
struct IsoView {
    path: PathBuf,
    close: Option<(Vec2, f32)>,
}

impl Launch {
    /// Start at the main menu with the saved settings.
    pub fn menu() -> Launch {
        Launch::from_args(std::iter::empty()).expect("no arguments always parse")
    }

    /// From command-line arguments (without the program name).
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Result<Launch, ArgError> {
        parse(args.into_iter())
    }
}

/// Why a command line launches no game.
#[derive(Debug)]
pub enum ArgError {
    /// `-h` or `--help`: print [`USAGE`] and exit successfully.
    Help,
    /// A mistake in the arguments, explained.
    Bad(String),
}

impl From<String> for ArgError {
    fn from(why: String) -> ArgError {
        ArgError::Bad(why)
    }
}

impl From<&str> for ArgError {
    fn from(why: &str) -> ArgError {
        ArgError::Bad(why.into())
    }
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Launch, ArgError> {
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
    let mut iso = Vec::new();
    let mut after = 20.0;
    let mut res = (1600, 900);
    let mut view = None;
    let mut cursor = None;
    let mut tool = 0;
    let mut touch = false;
    let mut density = None;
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
            "--no-msaa" => settings.msaa = false,
            "--autoplay" => autoplay = true,
            "--screenshot" => {
                shot_path = Some(PathBuf::from(
                    args.next().ok_or("--screenshot needs a path")?,
                ))
            }
            "--iso" => iso.push(IsoView {
                path: PathBuf::from(args.next().ok_or("--iso needs a path")?),
                close: None,
            }),
            "--iso-view" => {
                let v = args.next().ok_or("--iso-view needs X,Y,CELLS")?;
                let f: Vec<f32> = v.split(',').filter_map(|s| s.parse().ok()).collect();
                let [x, y, cells] = f[..] else {
                    return Err("--iso-view needs X,Y,CELLS".into());
                };
                iso.last_mut().ok_or("--iso-view goes after --iso")?.close =
                    Some((Vec2::new(x, y), cells.max(1.0)));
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
            "--touch" => touch = true,
            "--density" => {
                let d: f32 = num(args.next(), "--density")?;
                if !(0.5..=8.0).contains(&d) {
                    return Err("--density needs a number from 0.5 to 8".into());
                }
                density = Some(d);
            }
            "-h" | "--help" => return Err(ArgError::Help),
            other => return Err(format!("unknown option {other}\n{USAGE}").into()),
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
    if !iso.is_empty() && shot_path.is_none() {
        return Err("--iso goes with --screenshot".into());
    }
    if density.is_some() && shot_path.is_none() {
        return Err("--density goes with --screenshot".into());
    }
    let shot = shot_path.map(|path| Shot {
        path,
        iso,
        after,
        res,
        density,
        image: None,
        started: None,
        taken: false,
        done: 0,
        due: None,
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
    Ok(Launch {
        opts,
        direct,
        page,
        settings,
        shot,
        view,
        cursor,
        tool,
        touch,
    })
}

/// Run the game until it quits.
pub fn run(cli: Launch) {
    #[cfg(target_os = "android")]
    let mut exit_guard = {
        android::install_crash_reporting();
        android::ExitGuard::new()
    };
    if cli.touch {
        TOUCH_UI.store(true, Ordering::Relaxed);
    }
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
                // The Wayland app ID and X11 window class: desktops match it to
                // the installed io.github.jm2.Nodewright.desktop for the icon.
                name: Some(APP_ID.into()),
                resolution: WindowResolution::new(1600, 900),
                present_mode: present_mode(&cli.settings),
                mode: window_mode(&cli.settings),
                ..default()
            }),
            ..default()
        }
    };
    let plugins = DefaultPlugins
        .set(window)
        .set(RenderPlugin {
            render_creation: wgpu_settings().into(),
            ..default()
        })
        .add_before::<PbrPlugin>(GpuWorkarounds);
    if cli.shot.is_some() {
        // Offscreen: no display server needed, and the loop runs flat out so
        // the printed frame rate measures the renderer, not a window cap.
        // Silent too: test renders shouldn't make noise.
        app.add_plugins((
            plugins
                .disable::<WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
            ScheduleRunnerPlugin::run_loop(std::time::Duration::ZERO),
        ));
    } else if cfg!(target_os = "android") {
        // No gamepad support there yet (gilrs only logs an error).
        app.add_plugins(plugins.disable::<bevy::gilrs::GilrsPlugin>());
    } else {
        app.add_plugins(plugins);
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
    app.add_plugins((FrameTimeDiagnosticsPlugin::default(), claims::ClaimsPlugin))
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
        .init_resource::<touch::Gestures>()
        .init_resource::<alerts::Alerts>()
        .init_resource::<sound::SoundQueue>()
        .init_resource::<Suspended>()
        // Sharper shadow edges than the default 2048; phones keep the default.
        .insert_resource(bevy::light::DirectionalLightShadowMap {
            size: if cfg!(target_os = "android") {
                2048
            } else {
                4096
            },
        })
        .add_systems(
            PreUpdate,
            (back_is_escape, fullscreen_key, macos_window_shortcuts).after(InputSystems),
        )
        .add_systems(
            Startup,
            (
                spawn_camera,
                scene::setup_kit,
                sound::setup,
                input::setup_ghost,
                hud::setup.after(spawn_camera),
                menu::setup.after(hud::setup),
            ),
        )
        .add_systems(
            Update,
            (
                menu::switch_session,
                // Once a picture is taken the board holds still, so a second
                // view shows the same moment.
                session::pump.run_if(|s: Option<Res<Shot>>| s.is_none_or(|s| !s.taken)),
                menu::watch,
                scene::build_board,
                scene::sync_structure,
                input::refresh_preview,
                menu::navigate,
                menu::act,
                touch::read,
                minimap::steer.run_if(menu::playing),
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
                (
                    alerts::watch,
                    (alerts::show, minimap::draw).run_if(menu::in_game),
                )
                    .chain(),
                hud::recolour_swatches,
                menu::build,
                menu::refresh,
                apply_settings,
                fit_ui,
                soft_keyboard,
                pause_in_background,
                multicast_lock,
                sound::listen,
                sound::play,
                sound::volume,
            )
                .chain()
                .after(scene::animate),
        );
    if let Some(shot) = cli.shot {
        app.insert_resource(shot).add_systems(
            Update,
            (take_screenshot, take_isometric).chain().after(hud::update),
        );
    }
    #[cfg(target_os = "android")]
    app.insert_resource(RenderErrorHandler(android_render_error))
        .init_resource::<SystemBarRecheck>()
        .add_systems(
            Update,
            (
                sync_system_bars,
                exit_if_finishing,
                local_network_permission.after(multicast_lock),
            ),
        );
    let exit = app.run();
    #[cfg(target_os = "android")]
    exit_guard.record_exit(exit);
    #[cfg(not(target_os = "android"))]
    let _ = exit;
}

#[cfg(target_os = "android")]
fn android_render_error(
    error: &RenderError,
    main_world: &mut World,
    _: &mut World,
) -> RenderErrorPolicy {
    let detail = if error.description.is_empty() {
        error
            .source
            .as_ref()
            .map(|s| format!("{s:?}"))
            .unwrap_or_default()
    } else {
        error.description.clone()
    };
    let msg = format!("RenderError ({:?}): {detail}", error.ty);
    android::record_fatal(&msg);
    bevy::log::error!("Quitting due to {msg}");
    main_world.write_message(AppExit::error());
    RenderErrorPolicy::StopRendering
}

/// The interface is laid out for at least this much room (logical px).
/// A touch layout is made for a landscape phone, where a logical pixel is
/// a dp: hit targets of 48 or more come out at Android's 48 dp, and the
/// interface only shrinks on screens smaller than about 760 x 360 dp.
fn ui_room(touch: bool) -> Vec2 {
    if touch {
        Vec2::new(760.0, 360.0)
    } else {
        Vec2::new(1280.0, 720.0)
    }
}

/// How much to shrink the interface to fit a room of `room` logical px.
fn fit_scale(room: Vec2, touch: bool) -> f32 {
    let want = ui_room(touch);
    (room.x / want.x).min(room.y / want.y).clamp(0.4, 1.0)
}

type UiRoots = Or<(With<hud::HudRoot>, With<menu::MenuRoot>)>;

/// Keeps the interface inside the part of the screen the system's bars
/// don't cover, and shrinks it to fit smaller windows and screens (phones).
fn fit_ui(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
    mut roots: Query<&mut Node, UiRoots>,
) {
    let Ok(w) = windows.single() else {
        return;
    };
    // Insets in physical pixels: left, top, right, bottom.
    let inset = safe_insets(w).unwrap_or([0.0; 4]);
    let sf = w.scale_factor();
    let room = Vec2::new(
        w.width() - (inset[0] + inset[2]) / sf,
        w.height() - (inset[1] + inset[3]) / sf,
    );
    let fit = fit_scale(room, touch_ui());
    if (scale.0 - fit).abs() > 0.01 {
        scale.0 = fit;
    }
    // UI lengths are logical pixels before the UI scale.
    let val = |p: f32| Val::Px((p / (sf * scale.0)).round());
    let want = inset.map(val);
    for mut n in &mut roots {
        if [n.left, n.top, n.right, n.bottom] != want {
            [n.left, n.top, n.right, n.bottom] = want;
        }
    }
}

/// How far the system's bars reach into the window on each side (physical
/// px: left, top, right, bottom). Only Android tells us.
#[cfg(target_os = "android")]
fn safe_insets(w: &Window) -> Option<[f32; 4]> {
    let r = bevy::android::ANDROID_APP.get()?.content_rect();
    let (pw, ph) = (w.physical_width() as i32, w.physical_height() as i32);
    if r.right <= r.left || r.bottom <= r.top {
        return None;
    }
    let side = |v: i32| v.max(0) as f32;
    Some([
        side(r.left),
        side(r.top),
        side(pw - r.right),
        side(ph - r.bottom),
    ])
}

#[cfg(not(target_os = "android"))]
fn safe_insets(_: &Window) -> Option<[f32; 4]> {
    None
}

/// Whether this app holds the platform's multicast lock: Android drops
/// multicast on Wi-Fi unless an app holds one, and mDNS is multicast
/// (ADR 0008). Elsewhere the lock is nothing.
#[derive(Default)]
enum Multicast {
    #[default]
    Off,
    /// Never read: dropping it lets the lock go.
    Held { _lock: MulticastLock },
    /// Asked for and refused; not asked again until it's no longer wanted.
    Failed,
}

#[cfg(target_os = "android")]
use android::MulticastLock;

#[cfg(not(target_os = "android"))]
struct MulticastLock;

#[cfg(not(target_os = "android"))]
impl MulticastLock {
    fn acquire() -> Result<MulticastLock, String> {
        Ok(MulticastLock)
    }
}

/// Hold the multicast lock while the Join/Host page or `--find` looks for
/// games, or a game hosted here advertises itself, and only then: it costs
/// a phone battery.
fn multicast_lock(mut menu: ResMut<Menu>, mut s: ResMut<Session>, mut lock: Local<Multicast>) {
    let want = menu.browsing() || menu.hosting_setup() || s.on_lan();
    match (&*lock, want) {
        (Multicast::Off, true) => {
            *lock = match MulticastLock::acquire() {
                Ok(l) => {
                    // On Android, opening Join or starting a Host may send its
                    // first discovery packets before this system runs; re-probe
                    // and re-announce once the Wi-Fi multicast filter is lifted.
                    if cfg!(target_os = "android") {
                        if menu.browsing() {
                            menu.refresh_browser();
                        }
                        if s.on_lan() {
                            s.refresh_lan();
                        }
                    }
                    Multicast::Held { _lock: l }
                }
                Err(e) => {
                    warn!("No Wi-Fi multicast lock, so LAN discovery may not work: {e}");
                    Multicast::Failed
                }
            }
        }
        (Multicast::Held { .. } | Multicast::Failed, false) => *lock = Multicast::Off,
        _ => {}
    }
}

/// Tracks Android 17's runtime `ACCESS_LOCAL_NETWORK` permission while the
/// user is in a LAN menu or session so we request it once per entry and
/// immediately re-probe / re-announce once granted.
#[cfg(target_os = "android")]
#[derive(Default)]
struct LocalNetPerm {
    was_wanted: bool,
    was_in_session: bool,
    was_denied: bool,
    last_check: Option<std::time::Instant>,
}

#[cfg(target_os = "android")]
fn local_network_permission(
    mut menu: ResMut<Menu>,
    mut s: ResMut<Session>,
    time: Res<Time>,
    mut state: Local<LocalNetPerm>,
) {
    let in_session = s.uses_local_network();
    let want = menu.browsing() || menu.hosting_setup() || in_session;
    if !want {
        state.was_wanted = false;
        state.was_in_session = false;
        state.was_denied = false;
        state.last_check = None;
        return;
    }

    let now = std::time::Instant::now();
    let entered = !state.was_wanted;
    let entered_session = in_session && !state.was_in_session;
    state.was_wanted = true;
    state.was_in_session = in_session;

    if entered || entered_session {
        state.last_check = Some(now);
        if android::has_local_network_permission() {
            if state.was_denied {
                state.was_denied = false;
                if menu.browsing() {
                    menu.restart_browser();
                }
                if in_session {
                    s.refresh_lan();
                }
            }
        } else {
            state.was_denied = true;
            android::request_local_network_permission();
            if menu.browsing() {
                menu.set_note(Some("Allow local network access to find LAN games".into()));
            }
            if entered_session {
                s.toast(
                    time.elapsed_secs_f64(),
                    "Allow Local network access in Android settings for LAN play",
                    true,
                );
            }
        }
        return;
    }

    if state.was_denied
        && state
            .last_check
            .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_millis(250))
    {
        state.last_check = Some(now);
        if android::has_local_network_permission() {
            state.was_denied = false;
            if menu.browsing() {
                menu.restart_browser();
            }
            if in_session {
                s.refresh_lan();
            }
        }
    }
}

/// Whether the app is currently suspended in the background (Android).
#[derive(Resource, Default)]
pub(crate) struct Suspended(pub bool);

/// A phone stops a game in the background, so a match this app hosts
/// pauses while it's there, for everyone in it (ADR 0007), and audio mutes
/// until it returns. Bevy gives the app one more frame after `WillSuspend`,
/// which is enough to tell the server thread. Desktops don't send these.
fn pause_in_background(
    mut life: MessageReader<AppLifecycle>,
    s: Res<Session>,
    mut suspended: ResMut<Suspended>,
) {
    for e in life.read() {
        match e {
            AppLifecycle::WillSuspend | AppLifecycle::Suspended => {
                s.set_paused(true);
                if !suspended.0 {
                    suspended.0 = true;
                }
            }
            AppLifecycle::WillResume | AppLifecycle::Running => {
                s.set_paused(false);
                if suspended.0 {
                    suspended.0 = false;
                }
            }
            AppLifecycle::Idle => {}
        }
    }
}

/// Android's Back button does what Esc does.
fn back_is_escape(logical: Res<ButtonInput<Key>>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if logical.just_pressed(Key::BrowserBack) {
        keys.press(KeyCode::Escape);
    }
    if logical.just_released(Key::BrowserBack) {
        keys.release(KeyCode::Escape);
    }
}

/// Platform shortcut convention: macOS uses Command (`Super`) for fullscreen
/// (`Command+Enter`), paste (`Command+V`), close (`Command+W`), and minimize
/// (`Command+M`); other desktop/windowed platforms use `Alt+Enter` and `Ctrl+V`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShortcutStyle {
    MacOs,
    Standard,
}

pub(crate) const SHORTCUT_STYLE: ShortcutStyle = if cfg!(target_os = "macos") {
    ShortcutStyle::MacOs
} else {
    ShortcutStyle::Standard
};

pub(crate) const FULLSCREEN_KEY_LABEL: &str = if cfg!(target_os = "macos") {
    "Command+Enter"
} else {
    "Alt+Enter"
};

pub(crate) fn fullscreen_mod_for(keys: &ButtonInput<KeyCode>, style: ShortcutStyle) -> bool {
    match style {
        ShortcutStyle::MacOs => keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight]),
        ShortcutStyle::Standard => keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
    }
}

pub(crate) fn fullscreen_mod_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    fullscreen_mod_for(keys, SHORTCUT_STYLE)
}

pub(crate) fn has_command_or_control(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
    ])
}

pub(crate) fn has_non_shift_modifier(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_pressed([
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
    ])
}

pub(crate) fn paste_chord_for(keys: &ButtonInput<KeyCode>, style: ShortcutStyle) -> bool {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let cmd = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight]);
    let mods_ok = match style {
        ShortcutStyle::MacOs => cmd && !ctrl && !alt && !shift,
        ShortcutStyle::Standard => ctrl && !cmd && !alt && !shift,
    };
    mods_ok && keys.just_pressed(KeyCode::KeyV)
}

pub(crate) fn paste_chord(keys: &ButtonInput<KeyCode>) -> bool {
    paste_chord_for(keys, SHORTCUT_STYLE)
}

/// Command+Enter (macOS) or Alt+Enter (other platforms) turns fullscreen on
/// and off, anywhere in the game.
#[cfg(not(target_os = "android"))]
fn fullscreen_key(mut keys: ResMut<ButtonInput<KeyCode>>, mut settings: ResMut<Settings>) {
    if fullscreen_chord_for(&mut keys, SHORTCUT_STYLE) {
        settings.fullscreen = !settings.fullscreen;
        settings.save();
    }
}

/// Where Android runs the game in a window, as on a laptop, how it's shown
/// is the system's to keep, not a setting of ours.
#[cfg(target_os = "android")]
fn fullscreen_key(mut keys: ResMut<ButtonInput<KeyCode>>, mut recheck: ResMut<SystemBarRecheck>) {
    if fullscreen_chord_for(&mut keys, SHORTCUT_STYLE) {
        if let Err(e) = android::toggle_fullscreen() {
            warn!("Couldn't switch fullscreen: {e}");
        } else {
            recheck.0 = Some(0.35);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowAction {
    Close,
    Minimize,
}

fn macos_window_action_for(
    keys: &mut ButtonInput<KeyCode>,
    style: ShortcutStyle,
) -> Option<WindowAction> {
    if style != ShortcutStyle::MacOs {
        return None;
    }
    let cmd = keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight]);
    let other = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::ShiftLeft,
        KeyCode::ShiftRight,
    ]);
    if !cmd || other {
        return None;
    }
    if keys.just_pressed(KeyCode::KeyW) {
        keys.clear_just_pressed(KeyCode::KeyW);
        return Some(WindowAction::Close);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        keys.clear_just_pressed(KeyCode::KeyM);
        return Some(WindowAction::Minimize);
    }
    None
}

/// Standard macOS window shortcuts (`Command+W` to close, `Command+M` to
/// minimize), matching `Command+Q` and `Command+H` from winit's app menu.
fn macos_window_shortcuts(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut exit: MessageWriter<AppExit>,
) {
    match macos_window_action_for(&mut keys, SHORTCUT_STYLE) {
        Some(WindowAction::Close) => {
            exit.write(AppExit::Success);
        }
        Some(WindowAction::Minimize) => {
            for mut w in &mut windows {
                w.set_minimized(true);
            }
        }
        None => {}
    }
}

/// Re-sync Android system bars shortly after an Alt+Enter request, in case the
/// window manager finishes the transition without emitting a resize event.
#[cfg(target_os = "android")]
#[derive(Resource, Default)]
struct SystemBarRecheck(Option<f32>);

#[cfg(target_os = "android")]
fn sync_system_bars(
    time: Res<Time<Real>>,
    mut init: Local<bool>,
    mut recheck: ResMut<SystemBarRecheck>,
    mut resized: MessageReader<WindowResized>,
    mut focused: MessageReader<WindowFocused>,
    mut life: MessageReader<AppLifecycle>,
) {
    let mut dirty = !*init;
    *init = true;
    for _ in resized.read() {
        dirty = true;
    }
    for e in focused.read() {
        dirty |= e.focused;
    }
    for e in life.read() {
        dirty |= *e == AppLifecycle::Running;
    }
    if let Some(left) = recheck.0.as_mut() {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            recheck.0 = None;
            dirty = true;
        }
    }
    if dirty {
        android::sync_system_bars();
    }
}

/// Exit Bevy cleanly when Android is finishing the activity (e.g. window close
/// button or taskbar close), since winit ignores `MainEvent::Destroy`.
#[cfg(target_os = "android")]
fn exit_if_finishing(mut life: MessageReader<AppLifecycle>, mut exit: MessageWriter<AppExit>) {
    for e in life.read() {
        if matches!(e, AppLifecycle::WillSuspend | AppLifecycle::Suspended)
            && android::is_finishing()
        {
            exit.write(AppExit::Success);
            return;
        }
    }
}

/// Whether the platform fullscreen chord (`Command+Enter` on macOS,
/// `Alt+Enter` elsewhere) was just pressed, and if so, consume the Enter press
/// so the menu doesn't also act on it. Runs in `PreUpdate` before the menu.
fn fullscreen_chord_for(keys: &mut ButtonInput<KeyCode>, style: ShortcutStyle) -> bool {
    let enter = [KeyCode::Enter, KeyCode::NumpadEnter];
    if !fullscreen_mod_for(keys, style) || !keys.any_just_pressed(enter) {
        return false;
    }
    for k in enter {
        keys.clear_just_pressed(k);
    }
    true
}

/// On Android, the on-screen keyboard shows while a text field is edited.
/// (Desktops type into fields without it.)
fn soft_keyboard(menu: Res<menu::Menu>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if !cfg!(target_os = "android") || !menu.is_changed() {
        return;
    }
    for mut w in &mut windows {
        if w.ime_enabled != menu.editing() {
            w.ime_enabled = menu.editing();
        }
    }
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

fn msaa(s: &Settings) -> Msaa {
    if s.msaa { Msaa::Sample4 } else { Msaa::Off }
}

/// Settings changed in the menu take effect at once.
fn apply_settings(
    mut commands: Commands,
    settings: Res<Settings>,
    mut lights: Query<&mut DirectionalLight, With<scene::KeyLight>>,
    mut cams: Query<(Entity, Has<Bloom>, &mut Msaa), With<camera::MainCamera>>,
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
    let want_msaa = msaa(&settings);
    for (e, has, mut cam_msaa) in &mut cams {
        if settings.bloom && !has {
            commands.entity(e).insert(scene::bloom());
        } else if !settings.bloom && has {
            commands.entity(e).remove::<Bloom>();
        }
        if *cam_msaa != want_msaa {
            *cam_msaa = want_msaa;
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

const INTEL_VENDOR_ID: u32 = 0x8086;
const QUALCOMM_VENDOR_ID: u32 = 0x5143;
/// ACPI vendor ID `"QCOM"` reported by Qualcomm GPUs on Windows DX12.
const QUALCOMM_ACPI_VENDOR_ID: u32 = 0x4D4F_4351;

/// Removes `VALIDATION_INDIRECT_CALL` in release builds outside Windows.
///
/// Bevy 0.20's `WgpuSettings::default()` checks
/// `Backends::all().contains(Backends::DX12)`, which stays true on Linux,
/// macOS, and Android even though DX12 isn't compiled there, keeping wgpu's
/// indirect-call validation compute pass enabled in release builds
/// (bevyengine/bevy#26405).
fn strip_unused_indirect_validation(
    mut flags: InstanceFlags,
    release: bool,
    windows: bool,
) -> InstanceFlags {
    if release && !windows {
        flags.remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    flags
}

fn wgpu_settings() -> WgpuSettings {
    let mut settings = WgpuSettings::default();
    settings.instance_flags = strip_unused_indirect_validation(
        settings.instance_flags,
        !cfg!(debug_assertions),
        cfg!(target_os = "windows"),
    )
    .with_env();
    settings
}

fn is_mesa(driver: &str, driver_info: &str) -> bool {
    driver.contains("Mesa") || driver_info.contains("Mesa")
}

/// Whether this adapter is running on Qualcomm's proprietary Adreno driver
/// (Android or Windows ARM64, Vulkan or DX12) rather than Mesa's Turnip.
///
/// On Qualcomm's proprietary driver under Bevy 0.20 / wgpu 30.0.2:
/// - `VALIDATION_INDIRECT_CALL` (kept on in Windows release builds because
///   `Backends::all()` includes DX12) makes `draw_indexed_indirect` /
///   `multi_draw_indexed_indirect` draw nothing, hiding sorted alpha-blended
///   meshes such as the lattice, claimed cells, and glows
///   (bevyengine/bevy#26405, gfx-rs/wgpu#11388).
/// - `multi_draw_indexed_indirect_count` reads a stale zero count across
///   wgpu's "Pre Pass" command-buffer boundary, making opaque meshes and
///   shadows flicker or vanish (bevyengine/bevy#24777 on Windows ARM64
///   Adreno X1-45, bevyengine/bevy#26928, gfx-rs/wgpu#11387).
/// - GPU mesh preprocessing + GPU-generated indirect draws trigger GPU hangs /
///   freezes in `vkQueueSubmit` / `vkQueuePresentKHR` (bevyengine/bevy#26691),
///   which disappear with CPU preprocessing and direct draws.
fn is_qualcomm_proprietary(vendor: u32, name: &str, driver: &str, driver_info: &str) -> bool {
    let qualcomm =
        matches!(vendor, QUALCOMM_VENDOR_ID | QUALCOMM_ACPI_VENDOR_ID) || name.contains("Adreno");
    qualcomm && !is_mesa(driver, driver_info) && !driver.eq_ignore_ascii_case("turnip")
}

/// Whether this GPU/driver needs Bevy's GPU mesh preprocessing disabled:
///
/// - Android (all GPUs): mobile Vulkan drivers hit severe startup/runtime bugs
///   in Bevy 0.20 / wgpu 30's GPU culling & preprocessing compute pipelines —
///   Mali-G715 r54 segfaults in the SPIR-V compiler on `OpImageQueryLevels`
///   (`gfx-rs/wgpu#10290`), PowerVR C-Series (Pixel 11) misses Bevy's literal
///   Pixel 10 adapter-name match and aborts in `libufwriter.so`
///   (`bevyengine/bevy#25788`), Qualcomm Adreno drops/hangs indirect draws
///   (`bevyengine/bevy#26405`, `#26691`, `#26928`), and smaller mobile drivers
///   (Samsung Xclipse, Maleoon, emulators) are even less tested.
/// - Desktop Intel GPUs on Mesa's ANV driver (seen on an Alder Lake-U Iris Xe,
///   Mesa 26.2.6) flicker opaque 3D meshes and territory borders with GPU
///   preprocessing on (`bevyengine/bevy#22202`).
/// - Qualcomm Adreno GPUs on Qualcomm's proprietary driver off Android
///   (Windows ARM64 Snapdragon X1-45/X1-85): avoids dropped indirect draws,
///   stale indirect counts, and GPU hangs (`bevyengine/bevy#24777`, `#26405`,
///   `#26691`, `#26928`).
///
/// Our scenes have at most a few hundred meshes, so CPU mesh preprocessing has
/// negligible cost while keeping these drivers off those compute/indirect paths.
fn disables_gpu_preprocessing(
    android: bool,
    vendor: u32,
    name: &str,
    driver: &str,
    driver_info: &str,
) -> bool {
    let intel_mesa = vendor == INTEL_VENDOR_ID && is_mesa(driver, driver_info);
    let qualcomm = is_qualcomm_proprietary(vendor, name, driver, driver_info);
    android || intel_mesa || qualcomm
}

/// Whether the camera should draw meshes directly (`NoIndirectDrawing`).
fn disables_indirect_drawing(
    android: bool,
    vendor: u32,
    name: &str,
    driver: &str,
    driver_info: &str,
) -> bool {
    android || is_qualcomm_proprietary(vendor, name, driver, driver_info)
}

/// Whether this GPU/backend hits Qualcomm's Windows Vulkan DXGI swapchain bug.
///
/// Qualcomm's Windows Adreno Vulkan ICD (`qcvkarm64xum.dll`, verified through
/// driver 31.0.187.1) creates its DXGI swapchain without calling
/// `IDXGIFactory::MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)`.
/// `dxgi.dll` then intercepts `Alt+Enter` via a thread-local `WH_GETMESSAGE`
/// hook and puts the swapchain into DXGI exclusive fullscreen behind winit's
/// back; on a subsequent minimize or focus loss, `IDXGISwapChain4::Present1`
/// exits fullscreen by calling `SetWindowLongW` on the HWND. With Bevy's
/// pipelined rendering active, `Present1` runs on the render thread while the
/// HWND-owning main thread waits for the render thread in `renderer_extract`,
/// deadlocking the process.
fn needs_dxgi_alt_enter_workaround(
    windows: bool,
    backend: Backends,
    vendor: u32,
    name: &str,
    driver: &str,
    driver_info: &str,
) -> bool {
    windows
        && backend == Backends::VULKAN
        && is_qualcomm_proprietary(vendor, name, driver, driver_info)
}

/// Applies runtime GPU/driver workarounds once the adapter is known.
///
/// Must finish after `RenderPlugin` (so [`RenderAdapterInfo`] is present),
/// before [`PbrPlugin`] (so `MeshRenderPlugin` and `GpuMeshPreprocessPlugin`
/// see [`GpuPreprocessingMode::None`]), and before
/// `PipelinedRenderingPlugin::cleanup` (so removing [`RenderExtractApp`]
/// keeps rendering on the main thread when needed). Also re-applies
/// [`GpuPreprocessingMode::None`] in [`RenderStartup`] after
/// `BatchingPlugin`'s [`init_gpu_resource`] so startup and render-device
/// recovery don't restore GPU culling.
struct GpuWorkarounds;

impl Plugin for GpuWorkarounds {
    fn build(&self, _app: &mut App) {}

    fn finish(&self, app: &mut App) {
        let Some((disable_gpu_preprocess, dxgi_alt_enter, gpu_name, gpu_driver_info)) = app
            .get_sub_app(RenderApp)
            .and_then(|render_app| render_app.world().get_resource::<RenderAdapterInfo>())
            .map(|gpu| {
                (
                    disables_gpu_preprocessing(
                        cfg!(target_os = "android"),
                        gpu.vendor,
                        &gpu.name,
                        &gpu.driver,
                        &gpu.driver_info,
                    ),
                    needs_dxgi_alt_enter_workaround(
                        cfg!(target_os = "windows"),
                        Backends::from(gpu.backend),
                        gpu.vendor,
                        &gpu.name,
                        &gpu.driver,
                        &gpu.driver_info,
                    ),
                    gpu.name.clone(),
                    gpu.driver_info.clone(),
                )
            })
        else {
            return;
        };

        if disable_gpu_preprocess && let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            info!("{gpu_name} ({gpu_driver_info}): disabling GPU mesh preprocessing");
            render_app.insert_resource(GpuPreprocessingSupport {
                max_supported_mode: GpuPreprocessingMode::None,
            });
            render_app.add_systems(
                RenderStartup,
                (|mut support: ResMut<GpuPreprocessingSupport>| {
                    support.max_supported_mode = GpuPreprocessingMode::None;
                })
                .after(init_gpu_resource::<GpuPreprocessingSupport>),
            );
        }

        if dxgi_alt_enter {
            if app.remove_sub_app(RenderExtractApp).is_some() {
                app.world_mut().remove_resource::<MainThreadExecutor>();
                info!("{gpu_name}: disabling pipelined rendering on Windows Qualcomm Vulkan");
            }
            #[cfg(target_os = "windows")]
            if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
                windows::install_dxgi_alt_enter_guard(render_app);
            }
        }
    }
}

fn spawn_camera(
    mut commands: Commands,
    rig: Res<camera::Rig>,
    settings: Res<Settings>,
    gpu: Res<RenderAdapterInfo>,
    cluster_settings: Option<ResMut<GlobalClusterSettings>>,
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
        msaa(&settings),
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
        // There's no window to take a scale from: size the UI as a screen
        // of this density would, or else as one of this height usually
        // would (2x at 2160 lines).
        let scale = match shot.density {
            Some(d) => d * fit_scale(Vec2::new(w as f32, h as f32) / d, touch_ui()),
            None => (h as f32 / 1080.0).max(1.0),
        };
        cam.commands().insert_resource(UiScale(scale));
    }
    if !settings.bloom {
        cam.remove::<Bloom>();
    }
    // Nodewright only uses directional + ambient lighting (zero point/spot/rect
    // lights, probes, or decals). Disabling GPU light clustering unconditionally
    // avoids 5 unused GPU passes + per-frame `map_buffer_on_submit` readbacks,
    // sidestepping wgpu 30.0.2's dropped `map_async` callback bug on surface
    // reconfigure (gfx-rs/wgpu#11111) and Bevy 0.20's crash in
    // `prepare_clusters_for_gpu_clustering` on DeviceLost (bevyengine/bevy#25609).
    if let Some(mut cluster_settings) = cluster_settings {
        cluster_settings.gpu_clustering = None;
    }
    if disables_indirect_drawing(
        cfg!(target_os = "android"),
        gpu.vendor,
        &gpu.name,
        &gpu.driver,
        &gpu.driver_info,
    ) {
        info!(
            "{} ({:?}): disabling indirect drawing",
            gpu.name, gpu.backend
        );
        cam.insert(NoIndirectDrawing);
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
    save_frame(&mut commands, image, shot.path.clone(), shot.iso.is_empty());
}

/// Save the frame being drawn, and then quit if it's the `last` one.
fn save_frame(commands: &mut Commands, image: Handle<Image>, path: PathBuf, last: bool) {
    commands
        .spawn(Screenshot::image(image))
        .observe(save_to_disk(path.clone()))
        .observe(
            move |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                eprintln!("saved {}", path.display());
                if last {
                    exit.write(AppExit::Success);
                }
            },
        );
}

/// After the first picture, show the same moment in each isometric view in
/// turn, with the interface hidden, and save those too (`--iso`).
fn take_isometric(
    mut commands: Commands,
    mut shot: ResMut<Shot>,
    mut clock: ResMut<Time<Virtual>>,
    real: Res<Time<Real>>,
    mut rig: ResMut<camera::Rig>,
    mut cam: Query<(&mut Transform, &mut Projection), With<camera::MainCamera>>,
    mut ui: Query<&mut Visibility, (With<Node>, Without<ChildOf>)>,
) {
    /// Seconds for each view to settle: the first needs its own shader
    /// variants, which compile in the background and are skipped until then.
    const SETTLE: f64 = 3.0;
    if !shot.taken {
        return;
    }
    let Some(view) = shot.iso.get(shot.done).cloned() else {
        return;
    };
    clock.pause();
    let now = real.elapsed_secs_f64();
    let Some(due) = shot.due else {
        // The first picture is of this frame: move the camera from the next.
        shot.due = Some(now + SETTLE);
        return;
    };
    // Show the lattice as it looks at a middling zoom.
    let board = rig.board();
    rig.snap_to(board / 2.0, 0.5, 0.0);
    let (at, lens) = camera::isometric(board, view.close);
    if let Ok((mut t, mut p)) = cam.single_mut() {
        *t = at;
        *p = lens;
    }
    for mut v in &mut ui {
        *v = Visibility::Hidden;
    }
    if now >= due
        && let Some(image) = shot.image.clone()
    {
        shot.done += 1;
        shot.due = None;
        let last = shot.done == shot.iso.len();
        save_frame(&mut commands, image, view.path, last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Landscape phones (in dp, some less a navigation bar) show the touch
    /// layout at full size, so its 48 px targets are 48 dp; a shorter
    /// screen shrinks it only a little.
    #[test]
    fn phones_show_touch_targets_full_size() {
        for (w, h) in [
            (915.0, 412.0),
            (780.0, 360.0),
            (760.0, 360.0),
            (891.0, 387.0),
        ] {
            assert_eq!(fit_scale(Vec2::new(w, h), true), 1.0, "{w}x{h}");
        }
        let short = fit_scale(Vec2::new(732.0, 336.0), true);
        assert!(short * TOUCH_TARGET >= 44.0, "{short}");
        // The desktop layout is unchanged: full size from 1280x720.
        assert_eq!(fit_scale(Vec2::new(1280.0, 720.0), false), 1.0);
        assert!(fit_scale(Vec2::new(1024.0, 600.0), false) < 0.84);
    }

    #[test]
    fn qualcomm_proprietary_drivers_disable_indirect_and_gpu_clustering() {
        for (vendor, name, driver, info) in [
            (
                QUALCOMM_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "Qualcomm Technologies Inc. Adreno Vulkan Driver",
                "Driver Build: b3549aaa68, Compiler Version: E031.50.36.00",
            ),
            (
                QUALCOMM_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-45 GPU",
                "Qualcomm Technologies Inc. Adreno Vulkan Driver",
                "Driver Build: b3549aaa68",
            ),
            (
                QUALCOMM_ACPI_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "31.0.170.0",
                "",
            ),
            (
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 840",
                "Qualcomm Technologies Inc.",
                "512.762.0",
            ),
            (
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 830",
                "Qualcomm Adreno Vulkan Driver",
                "Driver Build: 0603ba43d2",
            ),
            (
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 740",
                "Qualcomm Technologies Inc.",
                "0837.0.9",
            ),
        ] {
            assert!(
                is_qualcomm_proprietary(vendor, name, driver, info),
                "qualcomm proprietary {vendor:#x} {name}"
            );
        }

        // Linux Mesa Turnip and non-Qualcomm GPUs keep indirect drawing.
        for (vendor, name, driver, info) in [
            (
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 740",
                "turnip",
                "Mesa 26.2.6",
            ),
            (QUALCOMM_VENDOR_ID, "Turnip Adreno (TM) X1-85", "Turnip", ""),
            (0x1002, "AMD Radeon RX 6400", "radv", "Mesa 26.2.6"),
            (INTEL_VENDOR_ID, "Intel(R) Iris(R) Xe Graphics", "Intel", ""),
            (0x1414, "Microsoft Basic Render Driver", "10.0.26100.0", ""),
        ] {
            assert!(
                !is_qualcomm_proprietary(vendor, name, driver, info),
                "should not match {vendor:#x} {name} {driver} ({info})"
            );
        }
    }

    #[test]
    fn qualcomm_windows_vulkan_enables_dxgi_alt_enter_workaround() {
        assert!(needs_dxgi_alt_enter_workaround(
            true,
            Backends::VULKAN,
            QUALCOMM_VENDOR_ID,
            "Qualcomm(R) Adreno(TM) X1-85 GPU",
            "Qualcomm Technologies Inc. Adreno Vulkan Driver",
            "Driver Build: 90468d5845",
        ));

        // DX12 calls MakeWindowAssociation itself; non-Windows, Mesa Turnip,
        // and other GPU vendors don't hit Qualcomm's Vulkan ICD bug.
        for (windows, backend, vendor, name, driver, info) in [
            (
                true,
                Backends::DX12,
                QUALCOMM_ACPI_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "31.0.187.1",
                "",
            ),
            (
                false,
                Backends::VULKAN,
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 840",
                "Qualcomm Technologies Inc.",
                "512.762.0",
            ),
            (
                true,
                Backends::VULKAN,
                QUALCOMM_VENDOR_ID,
                "Turnip Adreno (TM) X1-85",
                "turnip",
                "Mesa 26.2.6",
            ),
            (
                true,
                Backends::VULKAN,
                INTEL_VENDOR_ID,
                "Intel(R) Iris(R) Xe Graphics",
                "Intel Corporation",
                "101.6078",
            ),
            (
                true,
                Backends::VULKAN,
                0x10DE,
                "NVIDIA GeForce RTX 4070",
                "NVIDIA",
                "560.94",
            ),
        ] {
            assert!(
                !needs_dxgi_alt_enter_workaround(windows, backend, vendor, name, driver, info),
                "should not match windows={windows} {backend:?} {vendor:#x} {name}"
            );
        }
    }

    #[test]
    fn non_windows_release_strips_indirect_call_validation() {
        let with = InstanceFlags::VALIDATION_INDIRECT_CALL | InstanceFlags::DEBUG;
        let stripped = strip_unused_indirect_validation(with, true, false);
        assert!(!stripped.contains(InstanceFlags::VALIDATION_INDIRECT_CALL));
        assert!(stripped.contains(InstanceFlags::DEBUG));

        // Windows release (DX12 may be picked) and debug builds keep the flag.
        assert!(
            strip_unused_indirect_validation(with, true, true)
                .contains(InstanceFlags::VALIDATION_INDIRECT_CALL)
        );
        assert!(
            strip_unused_indirect_validation(with, false, false)
                .contains(InstanceFlags::VALIDATION_INDIRECT_CALL)
        );
    }

    #[test]
    fn affected_gpus_disable_gpu_preprocessing() {
        // Desktop Intel Mesa (ANV)
        assert!(disables_gpu_preprocessing(
            false,
            INTEL_VENDOR_ID,
            "Intel(R) Graphics (ADL GT2)",
            "Intel open-source Mesa driver",
            "Mesa 26.2.6 (git-9e05047537)",
        ));
        assert!(disables_gpu_preprocessing(
            false,
            INTEL_VENDOR_ID,
            "Intel(R) Graphics",
            "anv",
            "Mesa 25.0.0",
        ));
        assert!(!disables_gpu_preprocessing(
            false,
            INTEL_VENDOR_ID,
            "Intel(R) Iris(R) Xe Graphics",
            "Intel Corporation",
            "101.6078",
        ));

        // All Android GPUs (Mali, PowerVR, Adreno, Samsung Xclipse, emulators)
        // use CPU mesh preprocessing and direct drawing.
        for (vendor, name, driver, info) in [
            (0x13B5, "Mali-G715", "ARM", "v1.r54p2-00eac0"),
            (0x13B5, "Immortalis-G720 MC12", "ARM", "v1.r52p0"),
            (
                0x1010,
                "PowerVR C-Series CXTP-48-1536 MC1",
                "PowerVR C-Series Vulkan Driver",
                "25.3@6908880",
            ),
            (0x144D, "Xclipse 940", "Samsung", "24.0"),
            (0x10005, "llvmpipe", "llvmpipe", "Mesa 26.2.6 (LLVM 20.1.2)"),
        ] {
            assert!(
                disables_gpu_preprocessing(true, vendor, name, driver, info),
                "android {vendor:#x} {name}"
            );
            assert!(
                disables_indirect_drawing(true, vendor, name, driver, info),
                "android direct draw {vendor:#x} {name}"
            );
            // Off Android (e.g. desktop Linux PanVK / Lavapipe), keep GPU preprocessing.
            assert!(
                !disables_gpu_preprocessing(false, vendor, name, driver, info),
                "non-android {vendor:#x} {name}"
            );
            assert!(
                !disables_indirect_drawing(false, vendor, name, driver, info),
                "non-android indirect {vendor:#x} {name}"
            );
        }

        // Qualcomm proprietary Adreno (Windows ARM64 and Android)
        for (android, vendor, name, driver, info) in [
            (
                false,
                QUALCOMM_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "Qualcomm Technologies Inc. Adreno Vulkan Driver",
                "Driver Build: b3549aaa68",
            ),
            (
                false,
                QUALCOMM_ACPI_VENDOR_ID,
                "Qualcomm(R) Adreno(TM) X1-85 GPU",
                "31.0.170.0",
                "",
            ),
            (
                true,
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 840",
                "Qualcomm Technologies Inc.",
                "512.762.0",
            ),
        ] {
            assert!(
                disables_gpu_preprocessing(android, vendor, name, driver, info),
                "qualcomm android={android} {vendor:#x} {name}"
            );
            assert!(
                disables_indirect_drawing(android, vendor, name, driver, info),
                "qualcomm direct draw android={android} {vendor:#x} {name}"
            );
        }

        // Other desktop GPUs (Mesa Turnip, AMD, NVIDIA) stay enabled.
        for (vendor, name, driver, info) in [
            (
                QUALCOMM_VENDOR_ID,
                "Adreno (TM) 740",
                "turnip",
                "Mesa 26.2.6",
            ),
            (0x1002, "AMD Radeon RX 6400", "radv", "Mesa 26.2.6"),
            (0x10DE, "NVIDIA GeForce RTX 4070", "NVIDIA", "560.94"),
        ] {
            assert!(
                !disables_gpu_preprocessing(false, vendor, name, driver, info),
                "desktop {vendor:#x} {name} {driver} ({info})"
            );
            assert!(
                !disables_indirect_drawing(false, vendor, name, driver, info),
                "desktop indirect {vendor:#x} {name} {driver} ({info})"
            );
        }
    }

    /// Fullscreen chord is Command+Enter on macOS (Option+Enter ignored) and
    /// Alt+Enter elsewhere (Super+Enter ignored), consuming the Enter press.
    #[test]
    fn fullscreen_chord_respects_platform_and_consumes_enter() {
        for (style, want_mods, ignore_mod) in [
            (
                ShortcutStyle::Standard,
                [KeyCode::AltLeft, KeyCode::AltRight],
                KeyCode::SuperLeft,
            ),
            (
                ShortcutStyle::MacOs,
                [KeyCode::SuperLeft, KeyCode::SuperRight],
                KeyCode::AltLeft,
            ),
        ] {
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::Enter);
            assert!(!fullscreen_chord_for(&mut keys, style));
            assert!(keys.just_pressed(KeyCode::Enter));

            // The other platform's modifier must not toggle fullscreen.
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(ignore_mod);
            keys.clear();
            keys.press(KeyCode::Enter);
            assert!(!fullscreen_chord_for(&mut keys, style));
            assert!(keys.just_pressed(KeyCode::Enter));

            for (modifier, enter) in [
                (want_mods[0], KeyCode::Enter),
                (want_mods[1], KeyCode::NumpadEnter),
            ] {
                let mut keys = ButtonInput::<KeyCode>::default();
                keys.press(modifier);
                assert!(!fullscreen_chord_for(&mut keys, style));
                keys.clear(); // next frame: modifier still held
                keys.press(enter);
                assert!(fullscreen_chord_for(&mut keys, style));
                assert!(!keys.just_pressed(enter) && keys.pressed(enter));
                // Held down, it doesn't count again.
                keys.clear();
                assert!(!fullscreen_chord_for(&mut keys, style));
            }
        }
    }

    #[test]
    fn macos_window_and_paste_shortcuts_follow_platform_conventions() {
        // Command+W closes and Command+M minimizes on macOS only.
        for (key, expected) in [
            (KeyCode::KeyW, WindowAction::Close),
            (KeyCode::KeyM, WindowAction::Minimize),
        ] {
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::SuperLeft);
            keys.clear();
            keys.press(key);
            assert_eq!(
                macos_window_action_for(&mut keys, ShortcutStyle::Standard),
                None
            );
            assert_eq!(
                macos_window_action_for(&mut keys, ShortcutStyle::MacOs),
                Some(expected)
            );
            assert!(!keys.just_pressed(key));

            // Extra modifiers suppress Cmd+W / Cmd+M.
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(KeyCode::SuperLeft);
            keys.press(KeyCode::ShiftLeft);
            keys.clear();
            keys.press(key);
            assert_eq!(
                macos_window_action_for(&mut keys, ShortcutStyle::MacOs),
                None
            );
        }

        // Paste is Cmd+V on macOS and Ctrl+V elsewhere.
        let mut cmd_v = ButtonInput::<KeyCode>::default();
        cmd_v.press(KeyCode::SuperLeft);
        cmd_v.clear();
        cmd_v.press(KeyCode::KeyV);
        assert!(paste_chord_for(&cmd_v, ShortcutStyle::MacOs));
        assert!(!paste_chord_for(&cmd_v, ShortcutStyle::Standard));

        let mut ctrl_v = ButtonInput::<KeyCode>::default();
        ctrl_v.press(KeyCode::ControlLeft);
        ctrl_v.clear();
        ctrl_v.press(KeyCode::KeyV);
        assert!(paste_chord_for(&ctrl_v, ShortcutStyle::Standard));
        assert!(!paste_chord_for(&ctrl_v, ShortcutStyle::MacOs));
    }

    /// A solo match runs on this app's own server, so it pauses and mutes
    /// audio when the app is sent to the background, and carries on when it's back.
    #[test]
    fn a_hosted_match_pauses_in_the_background() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<AppLifecycle>()
            .insert_resource(Settings::default())
            .init_resource::<Suspended>()
            .insert_resource(bevy::audio::GlobalVolume::default())
            .insert_resource(Session::start(Options {
                mode: Mode::Solo { ais: 1 },
                name: "Test".into(),
                size: 12,
                seed: 1,
                snapshot_hz: 30,
                autoplay: false,
                win: sim::WinRules::default(),
                level: ai::Level::default(),
            }))
            .add_systems(
                Update,
                (session::pump, pause_in_background, sound::volume).chain(),
            );
        let until = |app: &mut App, what: &str, cond: &dyn Fn(&Session) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !cond(app.world().resource::<Session>()) {
                assert!(std::time::Instant::now() < end, "timed out: {what}");
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        until(&mut app, "start", &|s| s.status == session::Status::Playing);
        assert!(
            app.world()
                .resource::<bevy::audio::GlobalVolume>()
                .volume
                .to_linear()
                > 0.0
        );
        app.world_mut().write_message(AppLifecycle::WillSuspend);
        until(&mut app, "pause", &|s| s.paused());
        assert_eq!(
            app.world()
                .resource::<bevy::audio::GlobalVolume>()
                .volume
                .to_linear(),
            0.0
        );
        app.world_mut().write_message(AppLifecycle::Running);
        until(&mut app, "resume", &|s| !s.paused());
        assert!(
            app.world()
                .resource::<bevy::audio::GlobalVolume>()
                .volume
                .to_linear()
                > 0.0
        );
    }

    #[test]
    fn density_goes_with_a_screenshot() {
        let a = |v: &[&str]| Launch::from_args(v.iter().map(|s| s.to_string()));
        assert!(a(&["--density", "2.625"]).is_err());
        assert!(a(&["--screenshot", "x.png", "--density", "0"]).is_err());
        let l = a(&["--touch", "--screenshot", "x.png", "--density", "2.625"]).unwrap();
        assert!(l.touch);
        assert_eq!(l.shot.map(|s| s.density), Some(Some(2.625)));
    }

    #[test]
    fn no_msaa_flag_turns_off_msaa() {
        let l = Launch::from_args(["--no-msaa".to_string()]).unwrap();
        assert!(!l.settings.msaa);
        assert_eq!(msaa(&l.settings), Msaa::Off);
        assert_eq!(msaa(&Settings::default()), Msaa::Sample4);
    }
}
