// SPDX-License-Identifier: GPL-3.0-or-later
//! The heads-up display: resources, standings, the tool tray, status and
//! messages. Our own layout: a slim resource strip top-left, standings
//! top-right, the tool tray bottom-centre.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button, observe};

use crate::input::{Pointer, Tool};
use crate::menu::{Menu, Page, Screen};
use crate::palette;
use crate::session::{Session, Status, clock_text};
use crate::touch::Gestures;
use crate::{TOUCH_TARGET, touch_ui};

#[derive(Resource)]
pub struct UiCamera(pub Entity);

#[derive(Component)]
pub struct Resources;
#[derive(Component)]
pub struct Banner;
#[derive(Component)]
pub struct Toasts;
#[derive(Component)]
pub struct Fps;
#[derive(Component)]
pub struct Row(usize);
#[derive(Component)]
pub struct RowSwatch(usize);
#[derive(Component)]
pub struct RowText(usize);
#[derive(Component)]
pub struct TrayButton(usize);
#[derive(Component)]
pub struct TrayText(usize);
/// Lit on a drone's tray button while that kind has a standing order.
#[derive(Component)]
pub struct OrderDot(usize);
/// The controls hint in the bottom-left corner.
#[derive(Component)]
pub struct HelpLine;
#[derive(Component)]
pub struct LobbyPanel;
#[derive(Component)]
pub struct LobbyText;
#[derive(Component)]
pub struct HudRoot;
#[derive(Component)]
pub struct ClockText;

const PANEL: Color = Color::srgba(0.04, 0.06, 0.12, 0.78);
const EDGE: Color = Color::srgba(0.30, 0.38, 0.58, 0.55);
const ROWS: usize = 16;

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn panel() -> (BackgroundColor, BorderColor) {
    (BackgroundColor(PANEL), BorderColor::all(EDGE))
}

pub fn setup(mut commands: Commands, cam: Res<UiCamera>) {
    let root = commands
        .spawn((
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
            Pickable::IGNORE,
            HudRoot,
        ))
        .id();

    // Resource strip.
    let res = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(14),
                top: px(12),
                padding: UiRect::axes(px(14), px(8)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            panel(),
            Hovered::default(),
        ))
        .with_child((
            Text::new(""),
            font(17.0),
            TextColor(palette::TEXT),
            Resources,
        ))
        .id();

    // Standings.
    let standings = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: px(14),
                top: px(12),
                flex_direction: FlexDirection::Column,
                row_gap: px(3),
                padding: UiRect::axes(px(12), px(8)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(8)),
                min_width: px(210),
                ..default()
            },
            panel(),
            Hovered::default(),
        ))
        .with_children(|p| {
            p.spawn((
                Text::new("Standings"),
                font(13.0),
                TextColor(palette::MUTED),
            ));
            for i in 0..ROWS {
                p.spawn((
                    Node {
                        column_gap: px(8),
                        align_items: AlignItems::Center,
                        display: Display::None,
                        ..default()
                    },
                    Row(i),
                ))
                .with_children(|r| {
                    r.spawn((
                        Node {
                            width: px(12),
                            height: px(12),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(palette::team(i as u16)),
                        RowSwatch(i),
                    ));
                    r.spawn((
                        Text::new(""),
                        font(15.0),
                        TextColor(palette::TEXT),
                        RowText(i),
                    ));
                });
            }
        })
        .id();

    // Tool tray.
    let tray = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                bottom: px(14),
                left: percent(50),
                margin: UiRect::left(px(-285)),
                width: px(570),
                column_gap: px(6),
                padding: UiRect::all(px(6)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                justify_content: JustifyContent::Center,
                ..default()
            },
            panel(),
            Hovered::default(),
        ))
        .with_children(|p| {
            for (i, &(tool, key, name)) in Tool::TRAY.iter().enumerate() {
                p.spawn((
                    Button,
                    Hovered::default(),
                    observe(move |_: On<Activate>, mut ptr: ResMut<Pointer>| ptr.tool = tool),
                    Node {
                        width: px(106),
                        height: px(54),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(px(2)),
                        border_radius: BorderRadius::all(px(7)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.09, 0.12, 0.2, 0.9)),
                    BorderColor::all(Color::NONE),
                    TrayButton(i),
                ))
                .with_children(|b| {
                    b.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            top: px(5),
                            right: px(6),
                            width: px(8),
                            height: px(8),
                            border_radius: BorderRadius::all(px(4)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        OrderDot(i),
                    ));
                    b.spawn((Text::new(name), font(15.0), TextColor(palette::TEXT)));
                    b.spawn((
                        Text::new(format!("[{key}]")),
                        font(12.0),
                        TextColor(palette::MUTED),
                        TrayText(i),
                    ));
                });
            }
        })
        .id();

    // Status banner and toasts, centred.
    let centre = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            top: px(14),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            ..default()
        })
        .with_children(|c| {
            c.spawn((
                Text::new(""),
                font(22.0),
                TextColor(palette::TEXT),
                TextShadow::default(),
                Banner,
            ));
            c.spawn((
                Text::new(""),
                font(17.0),
                TextColor(palette::TEXT),
                TextShadow::default(),
                ClockText,
            ));
        })
        .id();
    let toasts = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: px(84),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_child((
            Text::new(""),
            font(16.0),
            TextColor(palette::TEXT),
            TextShadow::default(),
            TextLayout::justify(Justify::Center),
            Toasts,
        ))
        .id();

    // Lobby panel.
    let lobby = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(50),
                top: percent(28),
                margin: UiRect::left(px(-220)),
                width: px(440),
                padding: UiRect::all(px(18)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(10)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                ..default()
            },
            panel(),
            LobbyPanel,
        ))
        .with_child((
            Text::new(""),
            font(16.0),
            TextColor(palette::TEXT),
            LobbyText,
        ))
        .id();

    // The minimap, then the frame rate and control hints, under the
    // resource strip (clear of the tool tray however narrow the screen).
    let minimap = crate::minimap::spawn(&mut commands);
    let hints = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(14),
            top: px(58),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            ..default()
        })
        .add_child(minimap)
        .with_children(|p| {
            p.spawn((Text::new(""), font(12.0), TextColor(palette::MUTED), Fps));
            p.spawn((
                Text::new(CAMERA_HELP),
                font(12.0),
                TextColor(palette::MUTED),
                HelpLine,
            ));
        })
        .id();

    // The match menu, for the mouse (Esc and Start open it too).
    let menu_button = commands
        .spawn((
            Button,
            Hovered::default(),
            observe(|_: On<Activate>, mut m: ResMut<Menu>| m.open(Page::Paused)),
            Node {
                position_type: PositionType::Absolute,
                right: px(14),
                bottom: px(14),
                padding: UiRect::axes(px(14), px(8)),
                // As tall as the tool buttons on a touch screen.
                min_height: px(if touch_ui() { TOUCH_TARGET } else { 0.0 }),
                align_items: AlignItems::Center,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(7)),
                ..default()
            },
            panel(),
        ))
        .with_child((Text::new("Menu"), font(14.0), TextColor(palette::TEXT)))
        .id();
    // Alert badges go over everything else.
    let badges = crate::alerts::spawn(&mut commands);

    commands.entity(root).add_children(&[
        res,
        standings,
        tray,
        centre,
        toasts,
        lobby,
        hints,
        menu_button,
        badges,
    ]);
}

/// The HUD only shows during a match.
pub fn show(screen: Res<Screen>, mut q: Query<&mut Node, With<HudRoot>>) {
    if !screen.is_changed() {
        return;
    }
    for mut n in &mut q {
        n.display = if *screen == Screen::Game {
            Display::Flex
        } else {
            Display::None
        };
    }
}

/// How a finished (or lost) match ended: a headline and a detail line.
pub fn result_text(s: &Session) -> (String, String) {
    let me = s.you();
    let m = s.mirror.as_ref();
    let hz = s.welcome.as_ref().map_or(60, |w| w.tick_hz).max(1);
    let length = m.map_or(String::new(), |m| {
        format!("after {}", clock_text(m.tick / hz))
    });
    match (&s.status, m.and_then(|m| m.result)) {
        (Status::Closed(why), _) => ("Disconnected".into(), why.clone()),
        (_, Some((winner, by))) => {
            let how = match by {
                0 => "Last core standing",
                1 => "Dominion",
                2 => "Time limit: largest territory",
                3 => "Sudden death: largest territory",
                _ => "",
            };
            let head = match winner {
                Some(p) if Some(p) == me => "You win!".to_string(),
                Some(p) => format!("{} wins", s.seat_name(p)),
                None => "A draw".to_string(),
            };
            (head, format!("{how}, {length}"))
        }
        _ => ("The match is over".into(), length),
    }
}

/// The countdown that matters most right now, if any.
fn clock_line(s: &Session) -> Option<(String, bool)> {
    let m = s.mirror.as_ref()?;
    let hz = s.welcome.as_ref().map_or(60, |w| w.tick_hz).max(1);
    let left = |at: u32| at.saturating_sub(m.tick).div_ceil(hz);
    let c = m.clock;
    if let Some(end) = c.sudden_death_ends {
        return Some((
            format!(
                "SUDDEN DEATH  {}  largest territory wins",
                clock_text(left(end))
            ),
            true,
        ));
    }
    if let Some((p, at)) = c.dominion {
        let who = if Some(p) == s.you() {
            "You hold".to_string()
        } else {
            format!("{} holds", s.seat_name(p))
        };
        return Some((
            format!("{who} dominion: wins in {}", clock_text(left(at))),
            true,
        ));
    }
    if let Some(at) = c.time_limit_at {
        return Some((
            format!("Time left {}", clock_text(left(at))),
            left(at) <= 60,
        ));
    }
    if let Some(at) = c.stall_at
        && left(at) <= 60
    {
        return Some((
            format!(
                "Stalemate: sudden death in {} unless someone gains ground",
                clock_text(left(at))
            ),
            false,
        ));
    }
    None
}

fn cost(tool: Tool) -> Option<i64> {
    let r = sim::Ruleset::default();
    match tool {
        Tool::Select => None,
        Tool::Node => Some(r.node_cost),
        Tool::Drone(k) => Some(r.spec(k).cost),
    }
}

fn energy_text(milli: i64) -> String {
    format!("{}", milli.div_euclid(1000))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update(
    s: Res<Session>,
    ptr: Res<Pointer>,
    time: Res<Time>,
    diags: Res<DiagnosticsStore>,
    mut texts: ParamSet<(
        Query<&mut Text, With<Resources>>,
        Query<&mut Text, With<Banner>>,
        Query<(&mut Text, &mut TextColor), With<Toasts>>,
        Query<&mut Text, With<Fps>>,
        Query<(&mut Text, &RowText)>,
        Query<&mut Text, With<LobbyText>>,
        Query<(&mut Text, &TrayText)>,
        Query<(&mut Text, &mut TextColor), With<ClockText>>,
    )>,
    mut rows: Query<(&mut Node, &Row), Without<LobbyPanel>>,
    mut lobby: Query<&mut Node, With<LobbyPanel>>,
    mut buttons: Query<(
        &TrayButton,
        &Hovered,
        Has<Pressed>,
        &mut BorderColor,
        &mut BackgroundColor,
    )>,
) {
    let me = s.you();
    let mirror = s.mirror.as_ref();
    let total = mirror.map_or(1, |m| u32::from(m.w) * u32::from(m.h)).max(1);
    let my = me.and_then(|p| mirror.and_then(|m| m.players.get(usize::from(p))));
    let energy = my.map_or(0, |p| p.energy);

    if let Ok(mut t) = texts.p0().single_mut() {
        t.0 = match my {
            Some(p) => format!(
                "Energy {}    Territory {:.1}%    Shards {}",
                energy_text(p.energy),
                f64::from(p.cells_owned) * 100.0 / f64::from(total),
                p.shards
            ),
            None => "Nodewright".into(),
        };
    }

    // Standings, largest territory first.
    let mut order: Vec<_> = mirror
        .map(|m| m.players.iter().collect())
        .unwrap_or_default();
    order.sort_by_key(|p| (!p.alive, std::cmp::Reverse(p.cells_owned), p.id));
    for (mut node, row) in &mut rows {
        node.display = if row.0 < order.len() {
            Display::Flex
        } else {
            Display::None
        };
    }
    let lines: Vec<String> = order
        .iter()
        .map(|p| {
            let you = match (Some(p.id) == me, s.seat_note(p.id)) {
                (true, _) => "  (you)".to_string(),
                (false, "") => String::new(),
                (false, note) => format!("  ({note})"),
            };
            let share = f64::from(p.cells_owned) * 100.0 / f64::from(total);
            if p.alive {
                format!("{:<14} {share:>5.1}%{you}", s.seat_name(p.id))
            } else {
                format!("{:<14}   out{you}", s.seat_name(p.id))
            }
        })
        .collect();
    for (mut t, row) in &mut texts.p4() {
        if let Some(l) = lines.get(row.0) {
            t.0.clone_from(l);
        }
    }

    // Banner.
    let banner = match &s.status {
        Status::Finding => "Looking for a game on this network...".to_string(),
        Status::Connecting => "Connecting...".to_string(),
        Status::Lobby => match &s.lobby {
            Some(proto::Lobby {
                starts_in_ms: Some(ms),
                ..
            }) => format!("Starting in {}...", ms.div_ceil(1000)),
            _ => "Waiting for players...".to_string(),
        },
        Status::Playing if s.paused() => {
            "Paused while the host's app is in the background".to_string()
        }
        Status::Playing => String::new(),
        Status::Reconnecting => {
            let secs = s
                .retry
                .as_ref()
                .map_or(0.0, |r| time.elapsed_secs_f64() - r.since);
            format!("Lost the connection. Reconnecting... {secs:.0}s")
        }
        Status::Over => result_text(&s).0,
        Status::Closed(why) => format!("Disconnected: {why}"),
    };
    if let Ok(mut t) = texts.p1().single_mut() {
        t.0 = banner;
    }
    let clock = if s.status == Status::Playing {
        clock_line(&s)
    } else {
        None
    };
    if let Ok((mut t, mut colour)) = texts.p7().single_mut() {
        let (line, urgent) = clock.unwrap_or_default();
        t.0 = line;
        colour.0 = if urgent {
            Color::srgb(1.0, 0.72, 0.55)
        } else {
            palette::TEXT
        };
    }
    if let Ok((mut t, mut colour)) = texts.p2().single_mut() {
        t.0 = s
            .toasts
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let warn = s.toasts.last().is_some_and(|t| t.warn);
        colour.0 = if warn {
            Color::srgb(1.0, 0.72, 0.55)
        } else {
            palette::TEXT
        };
    }
    if let Ok(mut t) = texts.p3().single_mut()
        && let Some(fps) = diags
            .get(&FrameTimeDiagnosticsPlugin::FPS)
            .and_then(|d| d.smoothed())
    {
        t.0 = format!("{fps:.0} fps");
    }

    // Lobby.
    let show_lobby = matches!(s.status, Status::Lobby | Status::Connecting) && s.lobby.is_some();
    if let Ok(mut n) = lobby.single_mut() {
        n.display = if show_lobby {
            Display::Flex
        } else {
            Display::None
        };
    }
    if show_lobby && let Ok(mut t) = texts.p5().single_mut() {
        let mut out = String::from("Players\n");
        if let Some(l) = &s.lobby {
            for (i, seat) in l.seats.iter().enumerate() {
                let who = if seat.ai {
                    "AI".to_string()
                } else if seat.taken {
                    seat.name.clone()
                } else {
                    "open".to_string()
                };
                let you = if Some(i as u16) == me { "  (you)" } else { "" };
                out.push_str(&format!("  {}. {who}{you}\n", i + 1));
            }
        }
        if let Some((addr, fp)) = &s.hosting {
            out.push_str(&format!(
                "{}\nCertificate {}",
                join_hint(&s.reach, addr.port()),
                fp.short()
            ));
            if s.discovery_blocked() {
                if cfg!(target_os = "macos") {
                    out.push_str(
                        "\nLocal network access blocked — enable Nodewright in System Settings > Privacy & Security > Local Network, then quit and reopen.",
                    );
                } else {
                    out.push_str(
                        "\nLAN discovery blocked by firewall or permissions — join by address.",
                    );
                }
            }
        }
        t.0 = out;
    }

    // Tool tray.
    let you_colour = palette::team(me.unwrap_or(0));
    for (b, hovered, pressed, mut border, mut bg) in &mut buttons {
        let tool = Tool::TRAY[b.0].0;
        let affordable = cost(tool).is_none_or(|c| energy >= c);
        *border = BorderColor::all(if ptr.tool == tool {
            you_colour
        } else {
            Color::NONE
        });
        let base = if pressed {
            0.22
        } else if hovered.get() {
            0.16
        } else {
            0.09
        };
        bg.0 = Color::srgba(
            base,
            base + 0.03,
            base + 0.1,
            if affordable { 0.92 } else { 0.45 },
        );
    }
    // The key for each tool, and its cost; a touch screen has no keys.
    let keys = !touch_ui();
    for (mut t, tt) in &mut texts.p6() {
        let (tool, key, _) = Tool::TRAY[tt.0];
        t.0 = match (cost(tool), keys) {
            (Some(c), true) => format!("[{key}]  {}", energy_text(c)),
            (Some(c), false) => energy_text(c),
            (None, true) => format!("[{key}]"),
            (None, false) => String::new(),
        };
    }
}

// Short lines, so they clear the tool tray on a 1280-wide window.
const CAMERA_HELP: &str = "Wheel zoom   Q/E rotate   WASD pan\nTab overview   Home reset";
const ORDER_HELP: &str = "Click your territory: launch one\nClick elsewhere or Shift-click: send them\nX: cancel the order";
const TOUCH_CAMERA_HELP: &str = "Drag to move   Pinch to zoom\nTwist two fingers to turn";
const TOUCH_ORDER_HELP: &str = "Tap your territory: launch one\nTap elsewhere or long-press: send them\nTap the order again to cancel it";

/// Standing orders in the HUD: a dot on each drone button with an order,
/// and the controls hint while a drone tool is held.
pub fn show_orders(
    s: Res<Session>,
    ptr: Res<Pointer>,
    touch: Res<Gestures>,
    mut dots: Query<(&mut BackgroundColor, &OrderDot)>,
    mut help: Query<&mut Text, With<HelpLine>>,
) {
    let me = s.you();
    let focus = me
        .and_then(|p| {
            s.mirror
                .as_ref()
                .and_then(|m| m.players.get(usize::from(p)))
        })
        .map_or([None; 3], |p| p.focus);
    let colour = palette::team(me.unwrap_or(0));
    for (mut bg, dot) in &mut dots {
        let lit = match Tool::TRAY[dot.0].0 {
            Tool::Drone(k) => focus[k.index()].is_some(),
            _ => false,
        };
        let want = if lit { colour } else { Color::NONE };
        if bg.0 != want {
            bg.0 = want;
        }
    }
    let fingers = touch.seen || touch_ui();
    let line = match (matches!(ptr.tool, Tool::Drone(_)), fingers) {
        (true, false) => ORDER_HELP,
        (false, false) => CAMERA_HELP,
        (true, true) => TOUCH_ORDER_HELP,
        (false, true) => TOUCH_CAMERA_HELP,
    };
    for mut t in &mut help {
        if t.0 != line {
            t.0 = line.into();
        }
    }
}

/// Swatch colours follow the sorted standings.
pub fn recolour_swatches(s: Res<Session>, mut q: Query<(&mut BackgroundColor, &RowSwatch)>) {
    let Some(m) = s.mirror.as_ref() else { return };
    let mut order: Vec<_> = m.players.iter().collect();
    order.sort_by_key(|p| (!p.alive, std::cmp::Reverse(p.cells_owned), p.id));
    for (mut bg, sw) in &mut q {
        if let Some(p) = order.get(sw.0) {
            let c = palette::team(p.id);
            bg.0 = if p.alive { c } else { c.with_alpha(0.3) };
        }
    }
}

/// How others reach a game this machine hosts: from their Join page, or by
/// typing one of this host's LAN addresses (the best two, when there are
/// several networks).
fn join_hint(reach: &[std::net::SocketAddr], port: u16) -> String {
    let typed: Vec<String> = reach
        .iter()
        .take(2)
        .map(|&a| net::discovery::address_text(a))
        .collect();
    if typed.is_empty() {
        format!(
            "\nOthers can join from Join LAN game,\nor by this computer's address, port {port}."
        )
    } else {
        format!(
            "\nOthers can join from Join LAN game,\nor by address: {} (UDP {port}).",
            typed.join(" or ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lobby_says_where_to_join() {
        let a = |s: &str| s.parse::<std::net::SocketAddr>().unwrap();
        assert!(join_hint(&[], 47420).contains("port 47420."));
        let two = join_hint(
            &[
                a("192.168.1.20:47420"),
                a("10.0.0.7:47420"),
                a("10.1.0.1:47420"),
            ],
            47420,
        );
        assert!(
            two.contains("by address: 192.168.1.20 or 10.0.0.7 (UDP 47420)."),
            "{two}"
        );
    }
}
