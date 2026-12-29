// SPDX-License-Identifier: GPL-3.0-or-later
//! The main menu and the in-match menu. The main menu is drawn over a live
//! board: an AI match on autoplay, seen from a slow orbit.
//!
//! Every page is a list of items. Mouse, keyboard and gamepad all move the
//! same focus: Up/Down (D-pad, left stick) choose, Left/Right change a
//! setting, Enter (A) selects, Esc (B) goes back.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};

use crate::camera::Rig;
use crate::hud::UiCamera;
use crate::input::{Pointer, Preview, Tool};
use crate::palette;
use crate::scene::{self, OnBoard, SceneState};
use crate::session::{self, Mode, Options, Session, Status};
use crate::settings::{BOARD_SIZES, NAME_MAX, Settings, Victory};
use crate::{TOUCH_TARGET, touch_ui};

/// Which screen the app is on.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Menu,
    Game,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    Skirmish,
    Host,
    Join,
    Settings,
    /// Over a match: resume, leave or quit.
    Paused,
    /// Over a finished or lost match.
    Result,
}

impl Page {
    pub fn parse(s: &str) -> Option<Page> {
        Some(match s {
            "main" => Page::Main,
            "skirmish" => Page::Skirmish,
            "host" => Page::Host,
            "join" => Page::Join,
            "settings" => Page::Settings,
            "paused" => Page::Paused,
            "result" => Page::Result,
            _ => return None,
        })
    }
    fn overlay(self) -> bool {
        matches!(self, Page::Paused | Page::Result)
    }
    fn heading(self) -> &'static str {
        match self {
            Page::Main | Page::Result => "",
            Page::Skirmish => "Skirmish",
            Page::Host => "Host a LAN game",
            Page::Join => "Join a LAN game",
            Page::Settings => "Settings",
            Page::Paused => "Match menu",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Skirmish,
    Host,
    Join,
    Settings,
    Quit,
    Opponents,
    Board,
    Victory,
    Difficulty,
    Humans,
    AiSeats,
    Name,
    Shadows,
    Bloom,
    Msaa,
    Vsync,
    Fullscreen,
    Volume,
    Address,
    JoinAddress,
    RefreshJoin,
    JoinPage,
    Found(usize),
    StartSkirmish,
    StartHost,
    Back,
    Resume,
    PlayAgain,
    MainMenu,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Action,
    Stepper,
    Toggle,
    Field,
}

impl Item {
    fn kind(self) -> Kind {
        use Item::*;
        match self {
            Opponents | Board | Victory | Difficulty | Humans | AiSeats | Volume | JoinPage => {
                Kind::Stepper
            }
            Shadows | Bloom | Msaa | Vsync | Fullscreen => Kind::Toggle,
            Name | Address => Kind::Field,
            _ => Kind::Action,
        }
    }
}

/// Starts a new session on the next frame, clearing the old board.
#[derive(Resource, Default)]
pub struct Switch(pub Option<(Options, Screen)>);

#[derive(Resource)]
pub struct Menu {
    pub page: Option<Page>,
    focus: usize,
    items: Vec<Item>,
    /// What the panel currently shows, to know when to rebuild it.
    drawn: Option<(Option<Page>, Vec<Item>)>,
    /// A text field is taking keystrokes.
    editing: bool,
    /// Clicks and key presses waiting to be acted on: (item, -1/+1 step or 0 = select).
    queue: Vec<(Item, i32)>,
    browser: Option<net::discovery::Browser>,
    found: Vec<net::discovery::Found>,
    /// Current page of discovered LAN games when `found.len() > join_list_cap()`.
    join_page: usize,
    /// When the current Join LAN scan started (menu elapsed seconds).
    join_scan_since: Option<f64>,
    /// This machine's LAN addresses, looked up when the Host page opens.
    lan: Vec<std::net::IpAddr>,
    /// A problem to show under the items (bad address, discovery failed).
    note: Option<String>,
    /// The setup of the last match started from the menu, for "Play again".
    pub last_game: Option<Options>,
    over_since: Option<f64>,
    stick_wait: f32,
    backdrop_since: f64,
}

impl Menu {
    /// A text field is taking typing.
    pub fn editing(&self) -> bool {
        self.editing
    }

    /// The Join page is looking for games on the LAN.
    pub fn browsing(&self) -> bool {
        self.browser.is_some()
    }

    /// The Host setup page is open (about to host on the LAN).
    pub fn hosting_setup(&self) -> bool {
        self.page == Some(Page::Host)
    }

    /// Show or clear a short status note under the current menu items.
    #[cfg(target_os = "android")]
    pub fn set_note(&mut self, note: Option<String>) {
        self.note = note;
    }

    /// The row with the focus.
    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn new(page: Option<Page>) -> Menu {
        let mut m = Menu {
            page: None,
            focus: 0,
            items: Vec::new(),
            drawn: None,
            editing: false,
            queue: Vec::new(),
            browser: None,
            found: Vec::new(),
            join_page: 0,
            join_scan_since: None,
            lan: Vec::new(),
            note: None,
            last_game: None,
            over_since: None,
            stick_wait: 0.0,
            backdrop_since: 0.0,
        };
        if let Some(p) = page {
            m.open(p);
        }
        m
    }

    /// Re-query the LAN for open games (Refresh button, or after Android
    /// acquires the Wi-Fi multicast lock).
    pub fn refresh_browser(&mut self) {
        self.found.clear();
        self.join_page = 0;
        self.join_scan_since = None;
        self.note = None;
        if let Some(b) = self.browser.as_mut() {
            b.refresh();
        } else if self.page == Some(Page::Join) {
            match net::discovery::Browser::new() {
                Ok(b) => {
                    if let Some(w) = b.warning() {
                        warn!("{w}");
                    }
                    self.browser = Some(b);
                }
                Err(e) => self.note = Some(format!("LAN discovery isn't available: {e}")),
            }
        }
    }

    /// Recreate the LAN browser from scratch (after Android grants
    /// `ACCESS_LOCAL_NETWORK`, so any mDNS daemon started before the grant
    /// opens fresh multicast sockets).
    #[cfg(target_os = "android")]
    pub fn restart_browser(&mut self) {
        self.browser = None;
        self.refresh_browser();
    }

    pub fn open(&mut self, page: Page) {
        self.page = Some(page);
        self.focus = 0;
        self.editing = false;
        self.note = None;
        if page == Page::Host {
            self.lan = net::discovery::lan_addrs()
                .into_iter()
                .filter(std::net::IpAddr::is_ipv4)
                .collect();
        }
        if page == Page::Join {
            self.join_page = 0;
            self.join_scan_since = None;
            if self.browser.is_none() {
                match net::discovery::Browser::new() {
                    Ok(b) => {
                        if let Some(w) = b.warning() {
                            warn!("{w}");
                        }
                        self.browser = Some(b);
                    }
                    Err(e) => self.note = Some(format!("LAN discovery isn't available: {e}")),
                }
            } else if let Some(b) = self.browser.as_mut() {
                b.refresh();
                self.found.clear();
            }
        } else {
            self.browser = None;
            self.found.clear();
            self.join_page = 0;
            self.join_scan_since = None;
        }
    }

    fn close(&mut self) {
        self.page = None;
        self.editing = false;
        self.browser = None;
        self.found.clear();
        self.join_page = 0;
        self.join_scan_since = None;
    }

    /// Back from a sub-page to the main menu, with the item that led there in focus.
    fn back(&mut self) {
        let from = match self.page {
            Some(Page::Skirmish) => Item::Skirmish,
            Some(Page::Host) => Item::Host,
            Some(Page::Join) => Item::Join,
            Some(Page::Settings) => Item::Settings,
            Some(Page::Paused) => return self.close(),
            _ => return,
        };
        self.open(Page::Main);
        self.items = items(Page::Main, self);
        self.focus = self.items.iter().position(|&i| i == from).unwrap_or(0);
    }
}

/// Discovered LAN games shown on the Join page before capping, so a crowded
/// network never overflows a phone's screen.
fn join_list_cap() -> usize {
    if touch_ui() { 2 } else { 6 }
}

/// How long the Join page shows "Searching..." before reporting none found.
const JOIN_SCAN_SECS: f64 = 4.0;

fn join_pages(total: usize, cap: usize) -> usize {
    total.div_ceil(cap.max(1)).max(1)
}

fn join_page_slice(total: usize, page: usize, cap: usize) -> std::ops::Range<usize> {
    let cap = cap.max(1);
    let pages = join_pages(total, cap);
    let p = page.min(pages - 1);
    let start = p * cap;
    start..(start + cap).min(total)
}

fn items(page: Page, m: &Menu) -> Vec<Item> {
    use Item::*;
    match page {
        Page::Main => vec![Skirmish, Host, Join, Settings, Quit],
        Page::Skirmish => vec![Opponents, Difficulty, Board, Victory, StartSkirmish, Back],
        Page::Host => vec![Humans, AiSeats, Difficulty, Board, Victory, StartHost, Back],
        Page::Join => {
            let cap = join_list_cap();
            let slice = join_page_slice(m.found.len(), m.join_page, cap);
            let mut out: Vec<Item> = slice.map(Found).collect();
            if m.found.len() > cap {
                out.push(JoinPage);
            }
            out.extend([RefreshJoin, Address, JoinAddress, Back]);
            out
        }
        // Phones are always full screen, and where Android has windows,
        // Alt+Enter asks it (lib.rs): it keeps no setting to show here.
        Page::Settings if cfg!(target_os = "android") => {
            vec![Name, Volume, Shadows, Bloom, Msaa, Vsync, Back]
        }
        Page::Settings => vec![Name, Volume, Shadows, Bloom, Msaa, Vsync, Fullscreen, Back],
        Page::Paused => vec![Resume, MainMenu, Quit],
        Page::Result => {
            if m.last_game.as_ref().is_some_and(Options::hosts) {
                vec![PlayAgain, MainMenu, Quit]
            } else {
                vec![MainMenu, Quit]
            }
        }
    }
}

fn label(item: Item, m: &Menu, screen: Screen) -> String {
    use Item::*;
    match item {
        Skirmish => "Skirmish".into(),
        Host => "Host LAN game".into(),
        Join => "Join LAN game".into(),
        Settings => "Settings".into(),
        Quit => "Quit".into(),
        Opponents => "AI opponents".into(),
        Board => "Board".into(),
        Victory => "Victory".into(),
        Difficulty => "AI difficulty".into(),
        Humans => "Players".into(),
        AiSeats => "AI players".into(),
        Name => "Your name".into(),
        Shadows => "Shadows".into(),
        Bloom => "Glow".into(),
        Msaa => "Anti-aliasing".into(),
        Vsync => "VSync".into(),
        Fullscreen => "Fullscreen".into(),
        Volume => "Sound".into(),
        Address => "Address".into(),
        JoinAddress => "Join this address".into(),
        RefreshJoin => "Refresh".into(),
        JoinPage => "More games".into(),
        Found(i) => m
            .found
            .get(i)
            .map_or_else(|| "...".into(), |g| g.info.name.clone()),
        StartSkirmish => "Start".into(),
        StartHost => "Start hosting".into(),
        Back => "Back".into(),
        Resume => "Resume".into(),
        PlayAgain => {
            if m.last_game
                .as_ref()
                .is_some_and(|o| matches!(o.mode, Mode::Host { .. }))
            {
                "Host again".into()
            } else {
                "Play again".into()
            }
        }
        MainMenu => {
            if screen == Screen::Game && m.page == Some(Page::Paused) {
                "Leave match".into()
            } else {
                "Main menu".into()
            }
        }
    }
}

/// A phone hosting a match (or playing one alone) runs the whole
/// simulation, so past these it may struggle (ADR 0007). They're where
/// the settings warn, not hard limits.
pub const PHONE_PLAYERS: usize = 8;
pub const PHONE_BOARD: u16 = 64;

/// The warning for a match set up past what suits a phone, if it is.
fn heavy_for_a_phone(page: Page, s: &Settings) -> Option<String> {
    let players = match page {
        Page::Skirmish => 1 + s.opponents,
        Page::Host => s.humans + s.host_ais,
        _ => return None,
    };
    (players > PHONE_PLAYERS || s.size > PHONE_BOARD).then(|| {
        format!(
            "A phone may run slowly with more than {PHONE_PLAYERS} players or a board over {PHONE_BOARD} x {PHONE_BOARD}."
        )
    })
}

// Touch screens get their own wording for the controls.
fn done_typing() -> &'static str {
    if touch_ui() {
        "tap it again"
    } else {
        "press Enter"
    }
}
fn change() -> &'static str {
    if touch_ui() { "Tap" } else { "Select" }
}
fn keys_hint() -> &'static str {
    if touch_ui() {
        "Tap to choose    < > change    Back: back"
    } else {
        "Up/Down choose    Left/Right change    Enter select    Esc back"
    }
}

/// The value shown at the right of a row. `editing` is true for the field
/// taking keystrokes.
fn value(item: Item, s: &Settings, m: &Menu, editing: bool, blink: bool) -> Option<String> {
    let on = |b: bool| if b { "On" } else { "Off" }.to_string();
    let caret = if editing && blink { "_" } else { " " };
    Some(match item {
        Item::Opponents => s.opponents.to_string(),
        Item::Board => format!("{0} x {0}", s.size),
        Item::Victory => s.victory.name().into(),
        Item::Difficulty => s.level.name().into(),
        Item::Humans => s.humans.to_string(),
        Item::AiSeats => s.host_ais.to_string(),
        Item::Shadows => on(s.shadows),
        Item::Bloom => on(s.bloom),
        Item::Msaa => on(s.msaa),
        Item::Vsync => on(s.vsync),
        Item::Fullscreen => on(s.fullscreen),
        Item::Volume if s.volume == 0 => "Off".into(),
        Item::Volume => format!("{} / 10", s.volume),
        Item::Name => format!("{}{caret}", s.name),
        Item::Address if s.address.is_empty() && !editing => "host or host:port".into(),
        Item::Address => format!("{}{caret}", s.address),
        Item::JoinPage => {
            let pages = join_pages(m.found.len(), join_list_cap());
            let page = m.join_page.min(pages - 1) + 1;
            format!("{page} / {pages}")
        }
        Item::Found(i) => {
            let g = m.found.get(i)?;
            match g.addrs.first() {
                Some(&addr) => format!(
                    "{} open  {}",
                    g.info.free,
                    net::discovery::address_text(addr)
                ),
                None => format!("{} seats", g.info.seats),
            }
        }
        _ => return None,
    })
}

fn help(item: Item, s: &Settings, m: &Menu, session: &Session) -> String {
    use Item::*;
    match item {
        Skirmish => "Play against the AI on this computer.".into(),
        Host => "Open a game on your local network. Friends join from their Join LAN game screen; seats you don't fill can go to the AI.".into(),
        Join => "Find games on your local network, or join one by address.".into(),
        Settings => "Your name and graphics options.".into(),
        Quit => "Close Nodewright.".into(),
        Opponents => "How many AI players you face.".into(),
        Board => "Board size in cells. Bigger boards suit more players.".into(),
        Victory => s.victory.describe(),
        Difficulty => match s.level {
            ai::Level::Easy => "Slow to react, and spends on impulse.",
            ai::Level::Normal => "Keeps up with you in drones and saves for what it needs.",
            ai::Level::Hard => "Quick, and shores up its defences as soon as you attack.",
        }
        .to_string()
            + " Each AI also has its own style: builder, raider, turtle or balanced.",
        Humans => "Human seats, including yours. The match starts when they are all filled.".into(),
        AiSeats => "Extra seats played by the AI.".into(),
        Name if m.editing => format!("Type your name, then {}.", done_typing()),
        Name => format!("Shown to the other players. {} it to change it.", change()),
        Shadows => "Shadows from the key light. Turn them off for speed on older hardware.".into(),
        Bloom => "The glow around lights and walls. Turn it off for speed.".into(),
        Msaa => "Smooths jagged edges (4x MSAA). Turn it off for speed on high-resolution or integrated GPUs.".into(),
        Vsync => "Match the display's refresh rate. Off shows the highest frame rate, with some tearing.".into(),
        Fullscreen if touch_ui() => "Borderless fullscreen on the current display.".into(),
        Fullscreen => format!(
            "Borderless fullscreen on the current display. {} switches it anywhere.",
            crate::FULLSCREEN_KEY_LABEL
        ),
        Volume => "How loud the game's sounds are.".into(),
        Address if m.editing => format!("Type the host's address, then {}.", done_typing()),
        Address => format!(
            "The host's address, like 192.168.1.20. Port {} is assumed if you leave it out.",
            net::DEFAULT_PORT
        ),
        JoinAddress => "Connect to the address above.".into(),
        RefreshJoin => "Search the local network again for open games.".into(),
        JoinPage => "Browse more games found on this network.".into(),
        Found(i) => m.found.get(i).map_or_else(String::new, |g| {
            let at = g
                .addrs
                .first()
                .map_or_else(String::new, |&a| format!(" at {}", net::discovery::address_text(a)));
            format!(
                "Join this game ({} of {} seats open){at}.",
                g.info.free, g.info.seats
            )
        }),
        StartSkirmish => format!(
            "{} AI opponents on a {1} x {1} board.",
            s.opponents, s.size
        ),
        StartHost => format!(
            "Open the lobby: {} players and {} AI on a {2} x {2} board. Others pick it from Join LAN game{3}.",
            s.humans,
            s.host_ais,
            s.size,
            match m.lan.first() {
                Some(ip) => format!(", or type {ip}"),
                None => String::new(),
            }
        ),
        Back => "Back to the main menu.".into(),
        Resume => "Back to the match.".into(),
        PlayAgain => "A new match with the same setup.".into(),
        MainMenu if session.hosting.is_some() && session.status != Status::Over => {
            "Leave this match. You are the host, so it ends for everyone.".into()
        }
        MainMenu => "Leave this match.".into(),
    }
}

/// The backdrop looks lower than the zoom curve's pitch, for a tabletop angle.
pub const BACKDROP_TILT: f32 = -0.32;

/// The backdrop camera: a slow orbit, with the board shifted right of the
/// menu column.
pub fn backdrop_view(board: Vec2, t: f32) -> (Vec2, f32, f32) {
    let yaw = 0.6 + t * 0.035;
    let right = Vec2::new(yaw.cos(), -yaw.sin());
    let focus = board / 2.0 - right * board.x * 0.2;
    (focus, 0.86, yaw)
}

// ---------- drawing ----------

#[derive(Component)]
pub struct MenuRoot;
#[derive(Component)]
pub struct MenuRow(usize);
#[derive(Component)]
pub struct RowMark(usize);
#[derive(Component)]
pub struct RowLabel(usize);
#[derive(Component)]
pub struct RowValue(usize);
#[derive(Component)]
pub struct HelpText;
#[derive(Component)]
pub struct NoteText;
#[derive(Component)]
pub struct HeadingText;
#[derive(Component)]
pub struct SubText;
#[derive(Component)]
pub struct JoinStatusText;
#[derive(Component)]
pub struct JoinEmptyText;

fn join_status_line(m: &Menu, now: f64) -> String {
    if m.browser.is_none() {
        return "LOCAL NETWORK  -  Unavailable".into();
    }
    let total = m.found.len();
    if total > 0 {
        let cap = join_list_cap();
        if total > cap {
            let pages = join_pages(total, cap);
            let page = m.join_page.min(pages - 1) + 1;
            format!("LOCAL NETWORK  -  {total} games found (page {page}/{pages})")
        } else if total == 1 {
            "LOCAL NETWORK  -  1 game found".into()
        } else {
            format!("LOCAL NETWORK  -  {total} games found")
        }
    } else if m.join_scan_since.is_none_or(|t| now - t < JOIN_SCAN_SECS) {
        "LOCAL NETWORK  -  Searching...".into()
    } else {
        "LOCAL NETWORK  -  No games found".into()
    }
}

fn join_empty_line(m: &Menu, now: f64) -> String {
    if m.browser.is_none() {
        "LAN discovery is unavailable. Enter an address below.".into()
    } else if m.join_scan_since.is_none_or(|t| now - t < JOIN_SCAN_SECS) {
        "Searching for games on this network...".into()
    } else {
        "No LAN games found yet. Press Refresh or enter an address below.".into()
    }
}

fn next_focus_after_rebuild(
    page: Option<Page>,
    old_items: &[Item],
    old_focus: usize,
    new_items: &[Item],
    editing: bool,
) -> usize {
    let was = old_items.get(old_focus).copied();
    let had_found = old_items.iter().any(|i| matches!(i, Item::Found(_)));
    let has_found = new_items.iter().any(|i| matches!(i, Item::Found(_)));
    if page == Some(Page::Join)
        && !had_found
        && has_found
        && !editing
        && matches!(was, None | Some(Item::RefreshJoin))
    {
        return 0;
    }
    was.and_then(|w| new_items.iter().position(|&i| i == w))
        .unwrap_or(old_focus)
        .min(new_items.len().saturating_sub(1))
}

const ACCENT: Color = palette::ICE;
const SHADE: Color = Color::srgba(0.039, 0.059, 0.118, 0.94);
const PANEL: Color = Color::srgba(0.04, 0.06, 0.12, 0.9);
const EDGE: Color = Color::srgba(0.30, 0.38, 0.58, 0.55);

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

pub fn setup(mut commands: Commands, cam: Res<UiCamera>) {
    commands.spawn((
        // Inset to the screen's safe area by `fit_ui` (lib.rs).
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            ..default()
        },
        UiTargetCamera(cam.0),
        GlobalZIndex(10),
        Pickable::IGNORE,
        MenuRoot,
    ));
}

/// Rebuild the panel when the page or its items change.
pub fn build(mut commands: Commands, mut menu: ResMut<Menu>, root: Query<Entity, With<MenuRoot>>) {
    let want = menu.page.map(|p| items(p, &menu)).unwrap_or_default();
    let key = (menu.page, want.clone());
    if menu.drawn.as_ref() == Some(&key) {
        return;
    }
    // Keep the focus on the same item if it's still there; on the Join page,
    // automatically focus the first discovered game when the list fills unless
    // the player has already moved into Direct Connect.
    menu.focus = next_focus_after_rebuild(menu.page, &menu.items, menu.focus, &want, menu.editing);
    menu.items = want;
    menu.drawn = Some(key);
    let Ok(root) = root.single() else { return };
    commands.entity(root).despawn_children();
    let Some(page) = menu.page else { return };

    let touch = touch_ui();
    // On a touch screen a sub-page's Back sits beside its heading, not at
    // the foot of the list, so a long page still fits a phone's height.
    let header_back = touch && !page.overlay() && page != Page::Main;
    let join_empty = page == Page::Join && menu.found.is_empty();
    let rows = |p: &mut ChildSpawnerCommands| {
        if page == Page::Join {
            spawn_section(p, "LOCAL NETWORK", true, false, touch);
            if join_empty {
                p.spawn((
                    Text::new("Searching for games on this network..."),
                    font(if touch { 14.0 } else { 15.0 }),
                    TextColor(palette::MUTED),
                    Node {
                        margin: UiRect::new(
                            px(12),
                            px(0),
                            px(2),
                            px(if touch { 2.0 } else { 4.0 }),
                        ),
                        max_width: px(if touch { 420.0 } else { 440.0 }),
                        ..default()
                    },
                    JoinEmptyText,
                ));
            }
        }
        for (i, &item) in menu.items.iter().enumerate() {
            if page == Page::Join && item == Item::Address {
                spawn_section(p, "DIRECT CONNECT", false, true, touch);
            }
            if !(header_back && item == Item::Back) {
                spawn_row(p, i, item);
            }
        }
    };
    if page.overlay() {
        let panel = (
            Node {
                width: px(500),
                padding: UiRect::all(px(if touch { 20.0 } else { 28.0 })),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(12)),
                flex_direction: FlexDirection::Column,
                row_gap: px(if touch { 0.0 } else { 4.0 }),
                ..default()
            },
            BackgroundColor(PANEL),
            BorderColor::all(EDGE),
            Hovered::default(),
        );
        let fill = |p: &mut ChildSpawnerCommands| {
            p.spawn((
                Text::new(page.heading()),
                font(28.0),
                TextColor(palette::TEXT),
                HeadingText,
            ));
            p.spawn((
                Text::new(""),
                font(15.0),
                TextColor(palette::MUTED),
                SubText,
                Node {
                    margin: UiRect::bottom(px(14)),
                    ..default()
                },
            ));
            rows(p);
            help_texts(p, touch);
        };
        commands.entity(root).with_children(|r| {
            r.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
                BackgroundColor(palette::BG.with_alpha(0.55)),
            ));
            if touch {
                // Centred: a phone has little height to spare.
                r.spawn(Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|c| {
                    c.spawn(panel).with_children(fill);
                });
            } else {
                let (mut node, colour, border, hovered) = panel;
                node.position_type = PositionType::Absolute;
                node.left = percent(50);
                node.top = percent(24);
                node.margin = UiRect::left(px(-250));
                r.spawn((node, colour, border, hovered)).with_children(fill);
            }
        });
        return;
    }

    commands.entity(root).with_children(|r| {
        // A shade over the left of the board so the menu reads.
        r.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(64),
                height: percent(100),
                ..default()
            },
            BackgroundGradient::from(LinearGradient::to_right(vec![
                ColorStop::percent(SHADE, 0.0),
                ColorStop::percent(SHADE.with_alpha(0.82), 50.0),
                ColorStop::percent(SHADE.with_alpha(0.0), 100.0),
            ])),
            Pickable::IGNORE,
        ));
        r.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(7),
                height: percent(100),
                width: px(500),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|c| {
            // The title, in full on a desktop. A phone shows it smaller on
            // the main page only, to leave room for the rows.
            if !touch {
                c.spawn((
                    Text::new("OPEN-SOURCE LATTICE STRATEGY"),
                    font(13.0),
                    TextColor(ACCENT.with_alpha(0.65)),
                ));
            }
            if !touch || page == Page::Main {
                c.spawn((
                    Text::new("NODEWRIGHT"),
                    font(match (page == Page::Main, touch) {
                        (true, false) => 72.0,
                        (false, _) => 48.0,
                        (true, true) => 44.0,
                    }),
                    TextColor(ACCENT),
                    TextShadow {
                        offset: Vec2::new(0.0, 3.0),
                        color: Color::srgba(0.2, 0.45, 1.0, 0.55),
                    },
                ));
                title_wire(c);
            }
            if page == Page::Main {
                if !touch {
                    c.spawn((
                        Text::new("Wire the grid. Hold your ground."),
                        font(18.0),
                        TextColor(palette::MUTED),
                        Node {
                            margin: UiRect::bottom(px(30)),
                            ..default()
                        },
                    ));
                }
            } else if header_back {
                // Back, then the page's heading, on one line.
                c.spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: px(12),
                    ..default()
                })
                .with_children(|h| {
                    if let Some(i) = menu.items.iter().position(|&i| i == Item::Back) {
                        spawn_back(h, i);
                    }
                    h.spawn((
                        Text::new(page.heading()),
                        font(24.0),
                        TextColor(palette::TEXT),
                    ));
                });
            } else {
                c.spawn((
                    Text::new(page.heading()),
                    font(24.0),
                    TextColor(palette::TEXT),
                    Node {
                        margin: UiRect::new(px(0), px(0), px(14), px(18)),
                        ..default()
                    },
                ));
            }
            c.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(if touch { 0.0 } else { 4.0 }),
                    ..default()
                },
                Hovered::default(),
            ))
            .with_children(rows);
            if !touch {
                help_texts(c, false);
            }
        });
        if touch {
            // The help beside the rows: a landscape phone has width to
            // spare. A shade from the right edge keeps it readable over the
            // board. (Not a panel: Bevy keeps a text node at the height it
            // first had, so a panel wouldn't grow with the help.)
            r.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: px(0),
                    width: percent(42),
                    height: percent(100),
                    ..default()
                },
                BackgroundGradient::from(LinearGradient::to_left(vec![
                    ColorStop::percent(SHADE.with_alpha(0.9), 0.0),
                    ColorStop::percent(SHADE.with_alpha(0.75), 60.0),
                    ColorStop::percent(SHADE.with_alpha(0.0), 100.0),
                ])),
                Pickable::IGNORE,
            ));
            r.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    right: px(24),
                    top: px(56),
                    width: px(220),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|c| help_texts(c, true));
        }
        // A shade along the bottom for the footer lines.
        r.spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(0),
                width: percent(100),
                height: px(64),
                ..default()
            },
            BackgroundGradient::from(LinearGradient::to_top(vec![
                ColorStop::percent(SHADE.with_alpha(0.85), 0.0),
                ColorStop::percent(SHADE.with_alpha(0.0), 100.0),
            ])),
            Pickable::IGNORE,
        ));
        // The version, and on a desktop the keys. A phone shows only the
        // version, at the right, clear of the rows.
        r.spawn((
            Text::new(format!(
                "v{}    Free software: GPL 3.0 or later",
                env!("CARGO_PKG_VERSION")
            )),
            font(12.0),
            TextColor(palette::MUTED),
            Node {
                position_type: PositionType::Absolute,
                left: if touch { auto() } else { percent(7) },
                right: if touch { px(24) } else { auto() },
                bottom: px(if touch { 10.0 } else { 16.0 }),
                ..default()
            },
        ));
        if !touch {
            r.spawn((
                Text::new(keys_hint()),
                font(12.0),
                TextColor(palette::MUTED),
                Node {
                    position_type: PositionType::Absolute,
                    right: px(24),
                    bottom: px(16),
                    ..default()
                },
            ));
        }
    });
}

/// A lattice wire under the title: a lit node and a fading line.
fn title_wire(c: &mut ChildSpawnerCommands) {
    c.spawn(Node {
        align_items: AlignItems::Center,
        column_gap: px(0),
        margin: UiRect::vertical(px(8)),
        ..default()
    })
    .with_children(|w| {
        w.spawn((
            Node {
                width: px(11),
                height: px(11),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            BackgroundColor(ACCENT),
        ));
        w.spawn((
            Node {
                width: px(380),
                height: px(2),
                ..default()
            },
            BackgroundGradient::from(LinearGradient::to_right(vec![
                ColorStop::percent(ACCENT.with_alpha(0.9), 0.0),
                ColorStop::percent(ACCENT.with_alpha(0.0), 100.0),
            ])),
        ));
    });
}

/// The help for the focused row, then any problem or warning in its own
/// colour. They're one block of text, so a note can't land on top of help
/// that wraps further than it was measured to. On a touch screen it sits
/// in its own column, so it takes no height. (The minimum height also
/// keeps it from collapsing while it's empty.)
fn help_texts(p: &mut ChildSpawnerCommands, touch: bool) {
    p.spawn((
        Text::new(""),
        font(15.0),
        TextColor(palette::MUTED),
        Node {
            margin: UiRect::top(px(if touch { 10.0 } else { 18.0 })),
            min_height: px(44.0),
            max_width: px(460),
            ..default()
        },
        HelpText,
    ))
    .with_child((
        TextSpan::new(""),
        font(15.0),
        TextColor(Color::srgb(1.0, 0.72, 0.55)),
        NoteText,
    ));
}

/// A touch screen's Back button, beside the page heading. It's the page's
/// Back item, so focus and the keys treat it as any other row.
fn spawn_back(p: &mut ChildSpawnerCommands, i: usize) {
    p.spawn((
        Button,
        observe(move |_: On<Activate>, mut m: ResMut<Menu>| m.queue.push((Item::Back, 0))),
        Node {
            height: px(TOUCH_TARGET),
            min_width: px(TOUCH_TARGET),
            padding: UiRect::horizontal(px(12)),
            column_gap: px(8),
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundGradient::default(),
        Hovered::default(),
        MenuRow(i),
    ))
    .with_children(|b| {
        b.spawn((Text::new("<"), font(21.0), TextColor(palette::MUTED)));
        b.spawn((
            Text::new(""),
            font(21.0),
            TextColor(palette::TEXT),
            RowLabel(i),
        ));
    });
}

fn spawn_section(
    p: &mut ChildSpawnerCommands,
    title: &str,
    live_status: bool,
    top_gap: bool,
    touch: bool,
) {
    let node = Node {
        margin: UiRect::new(
            px(12),
            px(0),
            px(if top_gap {
                if touch { 6.0 } else { 12.0 }
            } else {
                0.0
            }),
            px(if touch { 2.0 } else { 4.0 }),
        ),
        ..default()
    };
    if live_status {
        p.spawn((
            Text::new(title),
            font(12.0),
            TextColor(ACCENT.with_alpha(0.75)),
            node,
            JoinStatusText,
        ));
    } else {
        p.spawn((
            Text::new(title),
            font(12.0),
            TextColor(ACCENT.with_alpha(0.75)),
            node,
        ));
    }
}

fn spawn_row(p: &mut ChildSpawnerCommands, i: usize, item: Item) {
    let kind = item.kind();
    let act =
        move |d: i32| observe(move |_: On<Activate>, mut m: ResMut<Menu>| m.queue.push((item, d)));
    // Fingers need taller rows and wider arrows; the type shrinks a step
    // so the longest values still fit.
    let touch = touch_ui();
    let (label_size, value_size) = if touch { (19.0, 17.0) } else { (21.0, 19.0) };
    p.spawn((
        Node {
            width: px(if touch { 440.0 } else { 460.0 }),
            height: px(if touch { TOUCH_TARGET } else { 42.0 }),
            align_items: AlignItems::Center,
            padding: UiRect::horizontal(px(12)),
            column_gap: px(if touch { 10.0 } else { 14.0 }),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundGradient::default(),
        Hovered::default(),
        MenuRow(i),
    ))
    .with_children(|r| {
        r.spawn((
            Node {
                width: px(10),
                height: px(10),
                border: UiRect::all(px(2)),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            BorderColor::all(palette::MUTED),
            BackgroundColor(Color::NONE),
            RowMark(i),
        ));
        r.spawn((
            Button,
            act(0),
            Node {
                flex_grow: 1.0,
                height: percent(100),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_child((
            Text::new(""),
            font(label_size),
            TextColor(palette::TEXT),
            RowLabel(i),
        ));
        let value = (
            Text::new(""),
            font(value_size),
            TextColor(palette::MUTED),
            RowValue(i),
        );
        match kind {
            Kind::Stepper => {
                let arrow = |d: i32| {
                    (
                        Button,
                        act(d),
                        Node {
                            width: px(if touch { TOUCH_TARGET } else { 26.0 }),
                            height: if touch { percent(100) } else { px(30) },
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    )
                };
                r.spawn(arrow(-1)).with_child((
                    Text::new("<"),
                    font(value_size),
                    TextColor(palette::MUTED),
                ));
                r.spawn(value);
                r.spawn(arrow(1)).with_child((
                    Text::new(">"),
                    font(value_size),
                    TextColor(palette::MUTED),
                ));
            }
            Kind::Toggle | Kind::Field => {
                r.spawn((Button, act(0), Node::default())).with_child(value);
            }
            Kind::Action => {
                if matches!(item, Item::Found(_)) {
                    r.spawn(value);
                }
            }
        }
    });
}

/// Texts and focus highlight, every frame.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn refresh(
    mut menu: ResMut<Menu>,
    settings: Res<Settings>,
    session: Res<Session>,
    screen: Res<Screen>,
    time: Res<Time>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    rows: Query<(&MenuRow, &Hovered)>,
    mut row_bg: Query<(&MenuRow, &mut BackgroundGradient)>,
    mut marks: Query<(&RowMark, &mut BorderColor, &mut BackgroundColor), Without<MenuRow>>,
    mut texts: ParamSet<(
        Query<(&RowLabel, &mut Text, &mut TextColor)>,
        Query<(&RowValue, &mut Text, &mut TextColor)>,
        Query<&mut Text, With<HelpText>>,
        Query<&mut TextSpan, With<NoteText>>,
        Query<&mut Text, With<HeadingText>>,
        Query<&mut Text, With<SubText>>,
        Query<&mut Text, With<JoinStatusText>>,
        Query<&mut Text, With<JoinEmptyText>>,
    )>,
) {
    if menu.page.is_none() {
        return;
    }
    // A moving mouse takes the focus to the row under it. A still one
    // doesn't, so a page that opens under the cursor keeps its first item.
    let over = rows.iter().find(|(_, h)| h.get()).map(|(r, _)| r.0);
    if motion.delta != Vec2::ZERO
        && !menu.editing
        && let Some(i) = over
    {
        menu.focus = i;
    }
    let focus = menu.focus;
    let blink = time.elapsed_secs().fract() < 0.55;
    for (r, mut bg) in &mut row_bg {
        let lit = !bg.0.is_empty();
        if (r.0 == focus) != lit {
            // The focused row is lit like a powered wire, fading to the right.
            bg.0 = if r.0 == focus {
                vec![
                    LinearGradient::to_right(vec![
                        ColorStop::percent(ACCENT.with_alpha(0.22), 0.0),
                        ColorStop::percent(ACCENT.with_alpha(0.06), 70.0),
                        ColorStop::percent(ACCENT.with_alpha(0.0), 100.0),
                    ])
                    .into(),
                ]
            } else {
                Vec::new()
            };
        }
    }
    for (m, mut border, mut bg) in &mut marks {
        let on = m.0 == focus;
        *border = BorderColor::all(if on { ACCENT } else { palette::MUTED });
        bg.0 = if on { ACCENT } else { Color::NONE };
    }
    for (l, mut t, mut c) in &mut texts.p0() {
        if let Some(&item) = menu.items.get(l.0) {
            let s = label(item, &menu, *screen);
            if t.0 != s {
                t.0 = s;
            }
        }
        c.0 = if l.0 == focus {
            Color::WHITE
        } else {
            palette::TEXT.with_alpha(0.8)
        };
    }
    for (v, mut t, mut c) in &mut texts.p1() {
        if let Some(&item) = menu.items.get(v.0) {
            let editing = menu.editing && v.0 == focus;
            let s = value(item, &settings, &menu, editing, blink).unwrap_or_default();
            if t.0 != s {
                t.0 = s;
            }
        }
        c.0 = if v.0 == focus { ACCENT } else { palette::MUTED };
    }
    let help_line = menu
        .items
        .get(focus)
        .map(|&i| help(i, &settings, &menu, &session))
        .unwrap_or_default();
    if let Ok(mut t) = texts.p2().single_mut()
        && t.0 != help_line
    {
        t.0 = help_line;
    }
    let note = menu
        .note
        .clone()
        .or_else(|| {
            let page = menu.page?;
            touch_ui().then(|| heavy_for_a_phone(page, &settings))?
        })
        .map_or(String::new(), |n| format!("\n\n{n}"));
    if let Ok(mut t) = texts.p3().single_mut()
        && t.0 != note
    {
        t.0 = note;
    }
    if menu.page == Some(Page::Result) {
        let (head, sub) = crate::hud::result_text(&session);
        if let Ok(mut t) = texts.p4().single_mut() {
            t.0 = head;
        }
        if let Ok(mut t) = texts.p5().single_mut() {
            t.0 = sub;
        }
    }
    if menu.page == Some(Page::Join) {
        let now = time.elapsed_secs_f64();
        let status = join_status_line(&menu, now);
        if let Ok(mut t) = texts.p6().single_mut()
            && t.0 != status
        {
            t.0 = status;
        }
        let empty = join_empty_line(&menu, now);
        if let Ok(mut t) = texts.p7().single_mut()
            && t.0 != empty
        {
            t.0 = empty;
        }
    }
}

// ---------- input and actions ----------

/// Append filtered characters to a Name or Address text field up to its cap.
fn append_field_text(dst: &mut String, src: &str, is_name: bool) {
    let max = if is_name { NAME_MAX } else { 64 };
    let mut len = dst.chars().count();
    for c in src.chars() {
        let ok = if is_name {
            !c.is_control()
        } else {
            c.is_ascii_alphanumeric() || ".:-[]%".contains(c)
        };
        if ok && len < max {
            dst.push(c);
            len += 1;
        }
    }
}

/// Keyboard and gamepad navigation, text entry, and opening the match menu.
#[allow(clippy::too_many_arguments)]
pub fn navigate(
    mut menu: ResMut<Menu>,
    mut settings: ResMut<Settings>,
    screen: Res<Screen>,
    keys: Res<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    gamepads: Query<&Gamepad>,
    mut ptr: ResMut<Pointer>,
    time: Res<Time>,
) {
    let typed: Vec<KeyboardInput> = typed.read().cloned().collect();
    let pad = |b: GamepadButton| gamepads.iter().any(|g| g.just_pressed(b));
    // NW_TRACE=1 prints the menu state on each key (debugging aid).
    if std::env::var_os("NW_TRACE").is_some() && typed.iter().any(|k| k.state.is_pressed()) {
        eprintln!(
            "menu {:?} focus {} {:?} editing {} keys {:?} name {:?}",
            menu.page,
            menu.focus,
            menu.items.get(menu.focus),
            menu.editing,
            typed
                .iter()
                .filter(|k| k.state.is_pressed())
                .map(|k| &k.logical_key)
                .collect::<Vec<_>>(),
            settings.name
        );
    }
    let Some(page) = menu.page else {
        // In a match, Esc with no tool to drop (or Start) opens the match menu.
        let esc = !crate::has_non_shift_modifier(&keys)
            && keys.just_pressed(KeyCode::Escape)
            && ptr.tool == Tool::Select;
        if *screen == Screen::Game && (esc || pad(GamepadButton::Start)) {
            menu.open(Page::Paused);
        }
        return;
    };
    ptr.target = None;

    if menu.editing {
        let field = menu.items.get(menu.focus).copied();
        let mut done = pad(GamepadButton::South) || pad(GamepadButton::East);
        // Paste (Command+V on macOS, Ctrl+V elsewhere).
        if crate::paste_chord(&keys)
            && let Some(raw) = crate::clipboard::read_text()
        {
            let cleaned = crate::clipboard::first_line_trimmed(&raw);
            match field {
                Some(Item::Name) => append_field_text(&mut settings.name, cleaned, true),
                Some(Item::Address) => append_field_text(&mut settings.address, cleaned, false),
                _ => {}
            }
        }
        // The fullscreen chord (Command+Enter on macOS, Alt+Enter elsewhere) is
        // not the end of typing, and Command/Control chords must not insert text
        // (on macOS winit still fills `k.text` for Command+<letter>).
        let fs_mod = crate::fullscreen_mod_pressed(&keys);
        let cmd_or_ctrl = crate::has_command_or_control(&keys);
        for k in typed.iter().filter(|k| k.state.is_pressed()) {
            if fs_mod && k.logical_key == Key::Enter {
                continue;
            }
            if cmd_or_ctrl {
                continue;
            }
            let text = match field {
                Some(Item::Name) => &mut settings.name,
                Some(Item::Address) => &mut settings.address,
                _ => {
                    done = true;
                    break;
                }
            };
            match &k.logical_key {
                Key::Enter | Key::Escape | Key::Tab | Key::BrowserBack => done = true,
                Key::Backspace => {
                    text.pop();
                }
                _ => {
                    let is_name = field == Some(Item::Name);
                    if let Some(t) = &k.text {
                        append_field_text(text, t, is_name);
                    }
                }
            }
        }
        if done {
            finish_editing(&mut menu, &mut settings);
        }
        return;
    }

    // Left stick, with a repeat delay.
    let stick = gamepads
        .iter()
        .map(|g| {
            Vec2::new(
                g.get(GamepadAxis::LeftStickX).unwrap_or(0.0),
                g.get(GamepadAxis::LeftStickY).unwrap_or(0.0),
            )
        })
        .find(|v| v.length() > 0.5);
    let mut stick_dir = None;
    match stick {
        Some(v) => {
            menu.stick_wait -= time.delta_secs();
            if menu.stick_wait <= 0.0 {
                menu.stick_wait = 0.22;
                stick_dir = Some(if v.y.abs() > v.x.abs() {
                    IVec2::new(0, v.y.signum() as i32)
                } else {
                    IVec2::new(v.x.signum() as i32, 0)
                });
            }
        }
        None => menu.stick_wait = 0.0,
    }
    let blocked_mod = crate::has_non_shift_modifier(&keys);
    let key = |codes: &[KeyCode]| !blocked_mod && codes.iter().any(|&c| keys.just_pressed(c));
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let up = key(&[KeyCode::ArrowUp, KeyCode::KeyW])
        || (key(&[KeyCode::Tab]) && shift)
        || pad(GamepadButton::DPadUp)
        || stick_dir == Some(IVec2::Y);
    let down = key(&[KeyCode::ArrowDown, KeyCode::KeyS])
        || (key(&[KeyCode::Tab]) && !shift)
        || pad(GamepadButton::DPadDown)
        || stick_dir == Some(IVec2::NEG_Y);
    let left = key(&[KeyCode::ArrowLeft, KeyCode::KeyA])
        || pad(GamepadButton::DPadLeft)
        || stick_dir == Some(IVec2::NEG_X);
    let right = key(&[KeyCode::ArrowRight, KeyCode::KeyD])
        || pad(GamepadButton::DPadRight)
        || stick_dir == Some(IVec2::X);
    let ok =
        key(&[KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space]) || pad(GamepadButton::South);
    let back = key(&[KeyCode::Escape]) || pad(GamepadButton::East);

    let n = menu.items.len().max(1);
    if up {
        menu.focus = (menu.focus + n - 1) % n;
    }
    if down {
        menu.focus = (menu.focus + 1) % n;
    }
    if let Some(&item) = menu.items.get(menu.focus) {
        let steps = matches!(item.kind(), Kind::Stepper | Kind::Toggle);
        if steps && left {
            menu.queue.push((item, -1));
        }
        if steps && right {
            menu.queue.push((item, 1));
        }
        if ok {
            menu.queue.push((item, 0));
        }
    }
    if back && page != Page::Result {
        menu.back();
    }
}

fn step(v: usize, d: i32, lo: usize, hi: usize) -> usize {
    match d {
        0 => {
            if v >= hi {
                lo
            } else {
                v + 1
            }
        }
        d => (v as i64 + i64::from(d)).clamp(lo as i64, hi as i64) as usize,
    }
}

/// Leaves a text field, keeping what was typed.
fn finish_editing(menu: &mut Menu, settings: &mut Settings) {
    menu.editing = false;
    let trimmed = settings.name.trim().to_string();
    if trimmed.is_empty() {
        settings.name = Settings::default().name;
    } else if trimmed != settings.name {
        settings.name = trimmed;
    }
    settings.save();
}

/// Act on queued selections.
#[allow(clippy::too_many_arguments)]
pub fn act(
    mut menu: ResMut<Menu>,
    mut settings: ResMut<Settings>,
    mut switch: ResMut<Switch>,
    mut exit: MessageWriter<AppExit>,
) {
    let queue = std::mem::take(&mut menu.queue);
    if queue.is_empty() {
        return;
    }
    let before = settings.clone();
    for (item, d) in queue {
        // A tap while typing (touch screens) finishes the field first; a
        // tap on that same field just finishes it.
        if menu.editing {
            let field = menu.items.get(menu.focus).copied();
            finish_editing(&mut menu, &mut settings);
            if field == Some(item) {
                continue;
            }
        }
        if let Some(i) = menu.items.iter().position(|&x| x == item) {
            menu.focus = i;
        }
        let s = &mut *settings;
        match item {
            Item::Skirmish => menu.open(Page::Skirmish),
            Item::Host => menu.open(Page::Host),
            Item::Join => menu.open(Page::Join),
            Item::Settings => menu.open(Page::Settings),
            Item::Quit => {
                exit.write(AppExit::Success);
            }
            Item::Opponents => s.opponents = step(s.opponents, d, 1, 15),
            Item::Humans => s.humans = step(s.humans, d, 2, 16),
            Item::AiSeats => s.host_ais = step(s.host_ais, d, 0, 14),
            Item::Board => {
                let i = BOARD_SIZES.iter().position(|&b| b == s.size).unwrap_or(3);
                s.size = BOARD_SIZES[step(i, d, 0, BOARD_SIZES.len() - 1)];
            }
            Item::Difficulty => {
                let all = ai::Level::ALL;
                let i = all.iter().position(|&l| l == s.level).unwrap_or(1);
                s.level = all[step(i, d, 0, all.len() - 1)];
            }
            Item::Victory => {
                let all = Victory::ALL;
                let i = all.iter().position(|&v| v == s.victory).unwrap_or(0);
                let n = all.len() as i32;
                s.victory = all[(i as i32 + if d == 0 { 1 } else { d }).rem_euclid(n) as usize];
            }
            Item::Shadows => s.shadows = !s.shadows,
            Item::Bloom => s.bloom = !s.bloom,
            Item::Msaa => s.msaa = !s.msaa,
            Item::Vsync => s.vsync = !s.vsync,
            Item::Fullscreen => s.fullscreen = !s.fullscreen,
            Item::Volume => s.volume = step(usize::from(s.volume), d, 0, 10) as u8,
            Item::Name | Item::Address => menu.editing = true,
            Item::StartSkirmish => {
                let opts = Options {
                    mode: Mode::Solo { ais: s.opponents },
                    name: s.name.clone(),
                    size: s.size,
                    seed: session::time_seed(),
                    snapshot_hz: 30,
                    autoplay: false,
                    win: s.victory.rules(),
                    level: s.level,
                };
                start(&mut menu, &mut switch, opts);
            }
            Item::StartHost => {
                let opts = Options {
                    mode: Mode::Host {
                        humans: s.humans,
                        ais: s.host_ais,
                        port: net::DEFAULT_PORT,
                    },
                    name: s.name.clone(),
                    size: s.size,
                    seed: session::time_seed(),
                    snapshot_hz: 30,
                    autoplay: false,
                    win: s.victory.rules(),
                    level: s.level,
                };
                start(&mut menu, &mut switch, opts);
            }
            Item::JoinAddress => match parse_addr(&s.address) {
                Some(addr) => {
                    let opts = join_options(s, Mode::Join { addr, pin: None });
                    start(&mut menu, &mut switch, opts);
                }
                None => {
                    menu.note = Some(format!(
                        "\"{}\" isn't an address. Try 192.168.1.20 or 192.168.1.20:{}.",
                        s.address,
                        net::DEFAULT_PORT
                    ))
                }
            },
            Item::RefreshJoin => menu.refresh_browser(),
            Item::JoinPage => {
                let pages = join_pages(menu.found.len(), join_list_cap());
                menu.join_page = step(menu.join_page.min(pages - 1), d, 0, pages - 1);
            }
            Item::Found(i) => {
                let target = menu.found.get(i).and_then(|g| {
                    let addr = *g.addrs.first()?;
                    Some(Mode::Join {
                        addr,
                        pin: g.info.fingerprint,
                    })
                });
                if let Some(mode) = target {
                    let opts = join_options(s, mode);
                    start(&mut menu, &mut switch, opts);
                }
            }
            Item::Back => menu.back(),
            Item::Resume => menu.close(),
            Item::PlayAgain => {
                if let Some(mut opts) = menu.last_game.clone() {
                    opts.seed = session::time_seed();
                    start(&mut menu, &mut switch, opts);
                }
            }
            Item::MainMenu => {
                switch.0 = Some((Options::backdrop(session::time_seed()), Screen::Menu));
                menu.open(Page::Main);
            }
        }
    }
    if *settings != before {
        settings.save();
    }
}

fn join_options(s: &Settings, mode: Mode) -> Options {
    Options {
        mode,
        name: s.name.clone(),
        size: s.size,
        seed: 0,
        snapshot_hz: 30,
        autoplay: false,
        win: s.victory.rules(),
        level: s.level,
    }
}

fn start(menu: &mut Menu, switch: &mut Switch, opts: Options) {
    menu.last_game = Some(opts.clone());
    menu.close();
    switch.0 = Some((opts, Screen::Game));
}

/// `host`, `host:port`, `[v6]:port` or a bare IPv6 address.
pub fn parse_addr(s: &str) -> Option<std::net::SocketAddr> {
    use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(a) = s.parse::<SocketAddr>() {
        return Some(a);
    }
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Some(SocketAddr::new(ip, net::DEFAULT_PORT));
    }
    let with_port = if s.contains(':') {
        s.to_string()
    } else {
        format!("{s}:{}", net::DEFAULT_PORT)
    };
    with_port.to_socket_addrs().ok()?.next()
}

// ---------- sessions ----------

/// Swap in a new session: the old one (and any server it hosts) stops
/// first, so a new host can take the same port.
#[allow(clippy::too_many_arguments)]
pub fn switch_session(
    mut commands: Commands,
    mut switch: ResMut<Switch>,
    mut session: ResMut<Session>,
    board: Query<Entity, With<OnBoard>>,
    mut st: ResMut<SceneState>,
    mut images: ResMut<Assets<Image>>,
    mut ptr: ResMut<Pointer>,
    mut pv: ResMut<Preview>,
    mut screen: ResMut<Screen>,
    mut menu: ResMut<Menu>,
    time: Res<Time>,
) {
    let Some((opts, to)) = switch.0.take() else {
        return;
    };
    scene::clear_board(&mut commands, &mut st, &board, &mut images);
    *ptr = Pointer::default();
    *pv = Preview::default();
    *screen = to;
    menu.over_since = None;
    menu.backdrop_since = time.elapsed_secs_f64();
    *session = Session::empty(opts.clone());
    *session = Session::start(opts);
}

/// Match-over and disconnect pages, the backdrop's lifecycle and camera,
/// and LAN discovery on the join page.
pub fn watch(
    mut menu: ResMut<Menu>,
    mut switch: ResMut<Switch>,
    session: Res<Session>,
    screen: Res<Screen>,
    st: Res<SceneState>,
    mut rig: ResMut<Rig>,
    time: Res<Time>,
) {
    let now = time.elapsed_secs_f64();
    let ended = matches!(session.status, Status::Over | Status::Closed(_));
    if ended {
        menu.over_since.get_or_insert(now);
    } else {
        menu.over_since = None;
    }
    match *screen {
        Screen::Game => {
            let wait = if session.status == Status::Over {
                3.0
            } else {
                0.0
            };
            if ended
                && menu.over_since.is_some_and(|t| now - t >= wait)
                && menu.page != Some(Page::Result)
            {
                menu.open(Page::Result);
            } else if !ended && menu.page == Some(Page::Result) {
                menu.close();
            }
        }
        Screen::Menu => {
            let stale =
                menu.over_since.is_some_and(|t| now - t > 6.0) || now - menu.backdrop_since > 600.0;
            if stale && switch.0.is_none() {
                switch.0 = Some((Options::backdrop(session::time_seed()), Screen::Menu));
            }
            if st.is_built() {
                let t = (now - menu.backdrop_since) as f32;
                let (f, z, y) = backdrop_view(rig.board(), t);
                rig.aim(f, z, y);
                rig.tilt = BACKDROP_TILT;
                rig.glide(time.delta_secs(), 1.5);
            }
        }
    }
    if menu.page == Some(Page::Join) {
        menu.join_scan_since.get_or_insert(now);
    }
    if let Some(b) = menu.browser.as_mut() {
        let found: Vec<_> = b
            .poll()
            .into_iter()
            .filter(|g| {
                g.info.major == proto::PROTOCOL_MAJOR && g.info.free > 0 && !g.addrs.is_empty()
            })
            .collect();
        let blocked = b.permission_blocked();
        menu.found = found;
        let pages = join_pages(menu.found.len(), join_list_cap());
        menu.join_page = menu.join_page.min(pages - 1);
        const DISCOVERY_BLOCKED_NOTE: &str = if cfg!(target_os = "macos") {
            "Local network access is blocked. Enable Nodewright in System Settings > Privacy & Security > Local Network, then quit and reopen."
        } else {
            "LAN discovery appears blocked by the system firewall or permissions. Enter an address below."
        };
        if blocked && menu.found.is_empty() && menu.note.is_none() {
            menu.note = Some(DISCOVERY_BLOCKED_NOTE.into());
        } else if (!blocked || !menu.found.is_empty())
            && menu.note.as_deref() == Some(DISCOVERY_BLOCKED_NOTE)
        {
            menu.note = None;
        }
    }
}

/// Run condition: a match is on screen with no menu over it.
pub fn playing(screen: Res<Screen>, menu: Res<Menu>) -> bool {
    *screen == Screen::Game && menu.page.is_none()
}

/// Run condition: a match is on screen (menu or not).
pub fn in_game(screen: Res<Screen>) -> bool {
    *screen == Screen::Game
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_warn_past_eight_players_or_64_cells() {
        let s = Settings {
            opponents: 7,
            humans: 4,
            host_ais: 4,
            size: 64,
            ..Settings::default()
        };
        assert_eq!(heavy_for_a_phone(Page::Skirmish, &s), None);
        assert_eq!(heavy_for_a_phone(Page::Host, &s), None);
        assert_eq!(heavy_for_a_phone(Page::Settings, &s), None);
        let more = Settings {
            opponents: 8,
            host_ais: 5,
            ..s.clone()
        };
        assert!(heavy_for_a_phone(Page::Skirmish, &more).is_some());
        assert!(heavy_for_a_phone(Page::Host, &more).is_some());
        let big = Settings { size: 96, ..s };
        assert!(heavy_for_a_phone(Page::Skirmish, &big).is_some());
    }

    #[test]
    fn addresses_get_the_default_port() {
        let p = net::DEFAULT_PORT;
        assert_eq!(parse_addr("10.0.0.5").unwrap().port(), p);
        assert_eq!(parse_addr(" 10.0.0.5:9000 ").unwrap().port(), 9000);
        assert_eq!(parse_addr("::1").unwrap().port(), p);
        assert_eq!(parse_addr("[::1]:9001").unwrap().port(), 9001);
        assert!(parse_addr("").is_none());
        assert!(parse_addr("not an address").is_none());
    }

    #[test]
    fn steppers_clamp_and_selecting_wraps() {
        assert_eq!(step(1, -1, 1, 15), 1);
        assert_eq!(step(15, 1, 1, 15), 15);
        assert_eq!(step(15, 0, 1, 15), 1);
        assert_eq!(step(3, 0, 1, 15), 4);
    }

    #[test]
    fn every_page_has_a_way_out() {
        let m = Menu::new(None);
        for p in [
            Page::Main,
            Page::Skirmish,
            Page::Host,
            Page::Join,
            Page::Settings,
            Page::Paused,
            Page::Result,
        ] {
            let it = items(p, &m);
            assert!(
                it.iter()
                    .any(|i| matches!(i, Item::Back | Item::Quit | Item::Resume | Item::MainMenu)),
                "{p:?}"
            );
        }
    }

    #[test]
    fn join_page_focuses_first_found_game_without_stealing_address_focus() {
        let empty = vec![
            Item::RefreshJoin,
            Item::Address,
            Item::JoinAddress,
            Item::Back,
        ];
        let with_game = vec![
            Item::Found(0),
            Item::RefreshJoin,
            Item::Address,
            Item::JoinAddress,
            Item::Back,
        ];
        // Waiting on Refresh (default index 0): jumps onto Found(0).
        assert_eq!(
            next_focus_after_rebuild(Some(Page::Join), &empty, 0, &with_game, false),
            0
        );
        // Already moved to Address (index 1 -> now index 2): stays on Address.
        assert_eq!(
            next_focus_after_rebuild(Some(Page::Join), &empty, 1, &with_game, false),
            2
        );
        // Actively typing in Address: stays on Address.
        assert_eq!(
            next_focus_after_rebuild(Some(Page::Join), &empty, 1, &with_game, true),
            2
        );
    }

    #[test]
    fn join_pagination_reaches_every_discovered_game() {
        assert_eq!(join_pages(0, 2), 1);
        assert_eq!(join_pages(2, 2), 1);
        assert_eq!(join_pages(5, 2), 3);
        assert_eq!(join_page_slice(5, 0, 2), 0..2);
        assert_eq!(join_page_slice(5, 1, 2), 2..4);
        assert_eq!(join_page_slice(5, 2, 2), 4..5);
        // Out-of-range page clamps to the last valid page.
        assert_eq!(join_page_slice(5, 9, 2), 4..5);
    }

    #[test]
    fn append_field_text_filters_and_caps_pasted_values() {
        let mut addr = String::new();
        append_field_text(&mut addr, "192.168.1.20:47420!?\n", false);
        assert_eq!(addr, "192.168.1.20:47420");

        let mut name = String::new();
        append_field_text(&mut name, "Alice\t\nBob", true);
        assert_eq!(name, "AliceBob");
    }
}
