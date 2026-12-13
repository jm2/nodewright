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
use crate::palette;
use crate::session::{Session, Status};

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
#[derive(Component)]
pub struct LobbyPanel;
#[derive(Component)]
pub struct LobbyText;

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
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            UiTargetCamera(cam.0),
            Pickable::IGNORE,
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
        .with_child((
            Text::new(""),
            font(22.0),
            TextColor(palette::TEXT),
            TextShadow::default(),
            Banner,
        ))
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

    // Frame rate and key hints, bottom-left.
    let hints = commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(14),
            bottom: px(12),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|p| {
            p.spawn((Text::new(""), font(12.0), TextColor(palette::MUTED), Fps));
            p.spawn((
                Text::new("Wheel zoom   Q/E rotate   WASD pan   Tab overview   Home reset"),
                font(12.0),
                TextColor(palette::MUTED),
            ));
        })
        .id();

    commands
        .entity(root)
        .add_children(&[res, standings, tray, centre, toasts, lobby, hints]);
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
    diags: Res<DiagnosticsStore>,
    mut texts: ParamSet<(
        Query<&mut Text, With<Resources>>,
        Query<&mut Text, With<Banner>>,
        Query<(&mut Text, &mut TextColor), With<Toasts>>,
        Query<&mut Text, With<Fps>>,
        Query<(&mut Text, &RowText)>,
        Query<&mut Text, With<LobbyText>>,
        Query<(&mut Text, &TrayText)>,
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
            let you = if Some(p.id) == me { "  (you)" } else { "" };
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
        Status::Playing => String::new(),
        Status::Over => match mirror.and_then(|m| m.result) {
            Some((Some(p), by)) => {
                let how = match by {
                    1 => " by dominion",
                    2 => " on time",
                    _ => "",
                };
                if Some(p) == me {
                    format!("You win{how}!")
                } else {
                    format!("{} wins{how}.", s.seat_name(p))
                }
            }
            Some((None, _)) => "A draw.".to_string(),
            None => "The match is over.".to_string(),
        },
        Status::Closed(why) => format!("Disconnected: {why}"),
    };
    if let Ok(mut t) = texts.p1().single_mut() {
        t.0 = banner;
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
            out.push_str(&format!("\nOthers can join with\n  nodewright --join <this machine's IP>:{}\n  certificate {}", addr.port(), fp.short()));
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
    for (mut t, tt) in &mut texts.p6() {
        let (tool, key, _) = Tool::TRAY[tt.0];
        t.0 = match cost(tool) {
            Some(c) => format!("[{key}]  {}", energy_text(c)),
            None => format!("[{key}]"),
        };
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
