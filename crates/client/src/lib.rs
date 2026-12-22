// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright, the game client: everything but the command line, which is
//! in main.rs (desktop). The Android build starts it from crates/android.

mod alerts;
#[cfg(target_os = "android")]
mod android;
mod camera;
mod claims;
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

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::DiagnosticsStore;
use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::input::InputSystems;
use bevy::input::keyboard::Key;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::settings::{InstanceFlags, WgpuSettings};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::window::{AppLifecycle, ExitCondition, PresentMode, WindowResolution};
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};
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
                  [--no-vsync] [--no-shadows] [--no-bloom] [--autoplay]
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
    let plugins = DefaultPlugins.set(window).set(render_plugin());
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
            (back_is_escape, fullscreen_key).after(InputSystems),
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
    app.run();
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

/// Hold the multicast lock while the Join page or `--find` looks for
/// games, or a game hosted here advertises itself, and only then: it costs
/// a phone battery.
fn multicast_lock(menu: Res<Menu>, s: Res<Session>, mut lock: Local<Multicast>) {
    let want = menu.browsing() || s.on_lan();
    match (&*lock, want) {
        (Multicast::Off, true) => {
            *lock = match MulticastLock::acquire() {
                Ok(l) => Multicast::Held { _lock: l },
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

/// A phone stops a game in the background, so a match this app hosts
/// pauses while it's there, for everyone in it (ADR 0007). Bevy gives the
/// app one more frame after `WillSuspend`, which is enough to tell the
/// server thread. Desktops don't send these.
fn pause_in_background(mut life: MessageReader<AppLifecycle>, s: Res<Session>) {
    for e in life.read() {
        match e {
            AppLifecycle::WillSuspend | AppLifecycle::Suspended => s.set_paused(true),
            AppLifecycle::WillResume | AppLifecycle::Running => s.set_paused(false),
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

/// Alt+Enter turns fullscreen on and off, anywhere in the game, and
/// remembers it as the menu's Fullscreen setting does. (A phone app is
/// always fullscreen.)
fn fullscreen_key(mut keys: ResMut<ButtonInput<KeyCode>>, mut settings: ResMut<Settings>) {
    if !cfg!(target_os = "android") && toggle_fullscreen(&mut keys, &mut settings) {
        settings.save();
    }
}

/// Whether Alt+Enter was just pressed, and if so, flip the setting and use
/// up the Enter press, so the menu doesn't also act on it. Runs before the
/// menu reads the keys.
fn toggle_fullscreen(keys: &mut ButtonInput<KeyCode>, settings: &mut Settings) -> bool {
    let enter = [KeyCode::Enter, KeyCode::NumpadEnter];
    if !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) || !keys.any_just_pressed(enter) {
        return false;
    }
    for k in enter {
        keys.clear_just_pressed(k);
    }
    settings.fullscreen = !settings.fullscreen;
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

/// Bevy's renderer settings, less wgpu's checks on indirect draws where a
/// GPU loses good draws to them. Bevy draws alpha-blended meshes that way
/// (the claimed cells' fills, the lattice, the glows), and means to drop
/// the checks from release builds, but keeps them wherever its list of
/// backends names DX12, which by default is everywhere
/// (bevyengine/bevy#26405). Other GPUs keep Bevy's choice.
fn render_plugin() -> RenderPlugin {
    let mut wgpu = WgpuSettings::default();
    if gpu_names().iter().any(|gpu| loses_checked_draws(gpu)) {
        wgpu.instance_flags
            .remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    RenderPlugin {
        render_creation: wgpu.into(),
        ..default()
    }
}

/// Whether wgpu's checks on indirect draws make this GPU, by its Vulkan
/// device name, lose good ones. Seen on a OnePlus 15's Adreno 840
/// (LineageOS 24), and not on a Googlebook, so it isn't every Adreno or
/// all of Android: add a GPU here once it's seen to.
fn loses_checked_draws(gpu: &str) -> bool {
    gpu == "Adreno (TM) 840"
}

/// The Vulkan GPUs' names, for what has to be settled before Bevy picks
/// one. Only Android needs them.
#[cfg(target_os = "android")]
fn gpu_names() -> Vec<String> {
    let vulkan = wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: vulkan,
        flags: InstanceFlags::empty(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let gpus = bevy::tasks::block_on(instance.enumerate_adapters(vulkan));
    gpus.iter().map(|gpu| gpu.get_info().name).collect()
}

#[cfg(not(target_os = "android"))]
fn gpu_names() -> Vec<String> {
    Vec::new()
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

    /// Only the GPU seen to lose them: not its predecessors, nor the
    /// laptops' Adrenos, under Qualcomm's driver or Mesa's.
    #[test]
    fn only_the_adreno_840_goes_without_indirect_draw_checks() {
        assert!(loses_checked_draws("Adreno (TM) 840"));
        for gpu in [
            "Adreno (TM) 740",
            "Adreno (TM) X1-85",
            "Turnip Adreno (TM) X1-85",
            "Mali-G715",
            "llvmpipe (LLVM 20.1.2, 256 bits)",
        ] {
            assert!(!loses_checked_draws(gpu), "{gpu}");
        }
    }

    /// Alt+Enter flips fullscreen and takes the Enter press, so a menu row
    /// isn't chosen as well; Enter or Alt alone does neither.
    #[test]
    fn alt_enter_toggles_fullscreen_and_uses_up_the_enter() {
        let mut s = Settings::default();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::Enter);
        assert!(!toggle_fullscreen(&mut keys, &mut s));
        assert!(keys.just_pressed(KeyCode::Enter) && !s.fullscreen);

        for (alt, enter) in [
            (KeyCode::AltLeft, KeyCode::Enter),
            (KeyCode::AltRight, KeyCode::NumpadEnter),
        ] {
            let was = s.fullscreen;
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(alt);
            assert!(!toggle_fullscreen(&mut keys, &mut s));
            keys.clear(); // the next frame: Alt still held
            keys.press(enter);
            assert!(toggle_fullscreen(&mut keys, &mut s));
            assert_eq!(s.fullscreen, !was);
            assert!(!keys.just_pressed(enter) && keys.pressed(enter));
            // Held down, it doesn't flip again.
            keys.clear();
            assert!(!toggle_fullscreen(&mut keys, &mut s));
        }
    }

    /// A solo match runs on this app's own server, so it pauses when the
    /// app is sent to the background, and carries on when it's back.
    #[test]
    fn a_hosted_match_pauses_in_the_background() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<AppLifecycle>()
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
            .add_systems(Update, (session::pump, pause_in_background).chain());
        let until = |app: &mut App, what: &str, cond: &dyn Fn(&Session) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !cond(app.world().resource::<Session>()) {
                assert!(std::time::Instant::now() < end, "timed out: {what}");
                app.update();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        until(&mut app, "start", &|s| s.status == session::Status::Playing);
        app.world_mut().write_message(AppLifecycle::WillSuspend);
        until(&mut app, "pause", &|s| s.paused());
        app.world_mut().write_message(AppLifecycle::Running);
        until(&mut app, "resume", &|s| !s.paused());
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
}
