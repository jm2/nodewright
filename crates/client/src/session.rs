// SPDX-License-Identifier: GPL-3.0-or-later
//! The connection to a game, local or remote, and the client's view of it.

use std::net::SocketAddr;
use std::sync::Mutex;

use bevy::prelude::*;
use net::{Fingerprint, Link, LinkEvent, SeatKind, ServerConfig, ServerHandle};
use proto::{ClientMsg, Cmd, EventView, Lobby, Mirror, ServerMsg, Welcome};
use sim::PlayerId;

/// How this client got into a game (from the command line).
#[derive(Clone, Debug)]
pub enum Mode {
    /// A local game against AI only; nothing on the network.
    Solo { ais: usize },
    /// Host on the LAN: this player, `humans - 1` more, and `ais` AI seats.
    Host {
        humans: usize,
        ais: usize,
        port: u16,
    },
    /// Join a host by address, optionally pinning its certificate.
    Join {
        addr: SocketAddr,
        pin: Option<Fingerprint>,
    },
    /// Find a game on the LAN and join the first one with a free seat.
    Discover,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub mode: Mode,
    pub name: String,
    pub size: u16,
    pub seed: u64,
    pub snapshot_hz: u32,
    /// Let the AI play this client's seat (demos and unattended tests).
    pub autoplay: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Finding,
    Connecting,
    Lobby,
    Playing,
    Over,
    Closed(String),
}

/// A message for the player, shown for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub at: f64,
    pub warn: bool,
}

#[derive(Resource)]
pub struct Session {
    link: Option<Mutex<Box<dyn Link>>>,
    // Kept alive for the game's lifetime; dropping it stops a hosted game.
    _server: Option<Mutex<ServerHandle>>,
    browser: Option<Mutex<net::discovery::Browser>>,
    pub opts: Options,
    pub status: Status,
    pub welcome: Option<Welcome>,
    pub lobby: Option<Lobby>,
    pub mirror: Option<Mirror>,
    /// The host certificate's fingerprint (manual joins show it).
    pub fingerprint: Option<Fingerprint>,
    /// Address and fingerprint others can use to join a game hosted here.
    pub hosting: Option<(SocketAddr, Fingerprint)>,
    pub toasts: Vec<Toast>,
    /// Events not yet turned into effects.
    pub events: Vec<EventView>,
    /// Bumped whenever board structure changes, so the scene knows to sync.
    pub structure_rev: u64,
    /// When (app seconds) and at which tick the latest drone frame arrived.
    drone_clock: Option<(f64, u32)>,
    bot: Option<(ai::Expander, f64)>,
}

impl Session {
    pub fn start(opts: Options) -> Session {
        let mut s = Session {
            link: None,
            _server: None,
            browser: None,
            opts: opts.clone(),
            status: Status::Connecting,
            welcome: None,
            lobby: None,
            mirror: None,
            fingerprint: None,
            hosting: None,
            toasts: Vec::new(),
            events: Vec::new(),
            structure_rev: 0,
            drone_clock: None,
            bot: None,
        };
        let local = |humans: usize, ais: usize, bind: Option<SocketAddr>| ServerConfig {
            name: format!("{}'s game", opts.name),
            w: opts.size,
            h: opts.size,
            seed: opts.seed,
            snapshot_hz: opts.snapshot_hz,
            seats: std::iter::repeat_n(SeatKind::Human, humans.max(1))
                .chain(std::iter::repeat_n(SeatKind::Ai, ais))
                .collect(),
            bind,
            advertise: bind.is_some(),
            start_delay_ms: if humans > 1 { 3000 } else { 500 },
            ..ServerConfig::default()
        };
        match opts.mode {
            Mode::Solo { ais } => s.host(local(1, ais, None)),
            Mode::Host { humans, ais, port } => s.host(local(
                humans,
                ais,
                Some(SocketAddr::from(([0, 0, 0, 0], port))),
            )),
            Mode::Join { addr, pin } => {
                s.link = Some(Mutex::new(Box::new(net::connect(addr, pin, &opts.name))))
            }
            Mode::Discover => match net::discovery::Browser::new() {
                Ok(b) => {
                    s.browser = Some(Mutex::new(b));
                    s.status = Status::Finding;
                }
                Err(e) => s.status = Status::Closed(format!("LAN discovery failed: {e}")),
            },
        }
        s
    }

    fn host(&mut self, cfg: ServerConfig) {
        match net::start(cfg) {
            Ok(server) => {
                if let (Some(a), Some(f)) = (server.addr, server.fingerprint) {
                    self.hosting = Some((a, f));
                }
                self.link = Some(Mutex::new(Box::new(server.join_local(&self.opts.name))));
                self._server = Some(Mutex::new(server));
            }
            Err(e) => self.status = Status::Closed(format!("Couldn't start the game: {e}")),
        }
    }

    pub fn you(&self) -> Option<PlayerId> {
        self.welcome.as_ref().map(|w| w.you)
    }

    pub fn send(&mut self, cmd: Cmd) {
        if let Some(l) = &self.link {
            l.lock().expect("link lock").send(ClientMsg::Command(cmd));
        }
    }

    pub fn toast(&mut self, now: f64, text: impl Into<String>, warn: bool) {
        self.toasts.push(Toast {
            text: text.into(),
            at: now,
            warn,
        });
        if self.toasts.len() > 6 {
            self.toasts.remove(0);
        }
    }

    /// The fractional tick to draw drones at: the newest sample minus one
    /// snapshot interval, so there's always a pair to interpolate between
    /// (ADR 0011).
    pub fn render_tick(&self, now: f64) -> f64 {
        let (Some((at, tick)), Some(w)) = (self.drone_clock, &self.welcome) else {
            return 0.0;
        };
        let hz = f64::from(w.tick_hz);
        let delay = f64::from(w.tick_hz) / f64::from(w.snapshot_hz.max(1));
        f64::from(tick) + (now - at) * hz - delay
    }

    /// Display name for a seat.
    pub fn seat_name(&self, p: PlayerId) -> String {
        self.lobby
            .as_ref()
            .and_then(|l| l.seats.get(usize::from(p)))
            .map(|s| {
                if s.name.is_empty() {
                    format!("Seat {}", p + 1)
                } else {
                    s.name.clone()
                }
            })
            .unwrap_or_else(|| format!("Seat {}", p + 1))
    }

    fn handle(&mut self, e: LinkEvent, now: f64) {
        match e {
            LinkEvent::Connected { fingerprint } => self.fingerprint = fingerprint,
            LinkEvent::Msg(m) => match m {
                ServerMsg::Welcome(w) => {
                    self.mirror = Some(Mirror::new(w.w, w.h));
                    if w.ruleset_hash != sim::Ruleset::default().hash() {
                        self.toast(
                            now,
                            "The host uses a different ruleset; previews may be off.",
                            true,
                        );
                    }
                    self.welcome = Some(w);
                    self.status = Status::Lobby;
                }
                ServerMsg::Refused { reason } => self.status = Status::Closed(reason),
                ServerMsg::Lobby(l) => {
                    if l.started && self.status == Status::Lobby {
                        self.status = Status::Playing;
                        self.toast(now, "The match has started.", false);
                    }
                    self.lobby = Some(l);
                }
                ServerMsg::Keyframe(k) => {
                    if let Some(m) = self.mirror.as_mut() {
                        m.apply_keyframe(&k);
                        self.structure_rev += 1;
                    }
                }
                ServerMsg::Delta(d) => {
                    if let Some(m) = self.mirror.as_mut() {
                        m.apply_delta(&d);
                        self.structure_rev += 1;
                        self.events.append(&mut m.events);
                        if m.result.is_some() && self.status != Status::Over {
                            self.status = Status::Over;
                        }
                    }
                }
                ServerMsg::Rejected { reason, .. } => {
                    use sim::Reject as R;
                    let why = [
                        R::NotAlive,
                        R::OutOfBoard,
                        R::Occupied,
                        R::NotAdjacent,
                        R::InsideRivalClaim,
                        R::NotOwnCell,
                        R::CantAfford,
                        R::MatchOver,
                    ]
                    .into_iter()
                    .find(|r| format!("{r:?}") == reason);
                    let text = why.map_or("That move was refused.", crate::input::reject_text);
                    self.toast(now, text, true);
                }
            },
            LinkEvent::Drones(f) => {
                if let Some(m) = self.mirror.as_mut() {
                    let t = f.tick;
                    m.apply_drones(f);
                    if self.drone_clock.is_none_or(|(_, last)| t > last) {
                        self.drone_clock = Some((now, t));
                    }
                }
            }
            LinkEvent::Closed(reason) => {
                if self.status != Status::Over {
                    self.status = Status::Closed(reason);
                }
            }
        }
    }
}

/// Pump the link every frame.
pub fn pump(mut s: ResMut<Session>, time: Res<Time>) {
    let now = time.elapsed_secs_f64();
    if let Some(b) = &s.browser {
        let found = b.lock().expect("browser lock").poll();
        if let Some(g) = found
            .into_iter()
            .find(|g| g.info.major == proto::PROTOCOL_MAJOR && g.info.free > 0)
            && let Some(&addr) = g.addrs.first()
        {
            let link = net::connect(addr, g.info.fingerprint, &s.opts.name);
            s.link = Some(Mutex::new(Box::new(link)));
            s.browser = None;
            s.status = Status::Connecting;
            let msg = format!("Joining \"{}\" at {addr}", g.info.name);
            s.toast(now, msg, false);
        }
    }
    let mut events = Vec::new();
    if let Some(l) = &s.link {
        let mut l = l.lock().expect("link lock");
        while let Some(e) = l.try_recv() {
            events.push(e);
        }
    }
    for e in events {
        s.handle(e, now);
    }
    s.toasts.retain(|t| now - t.at < 6.0);

    // Autoplay: the scripted AI plays this seat from the mirror's view.
    if s.opts.autoplay && s.status == Status::Playing {
        let me = s.you().unwrap_or(0);
        let seed = s.opts.seed;
        let bot = s
            .bot
            .get_or_insert_with(|| (ai::Expander::new(me, seed ^ 0xa070), 0.0));
        if now >= bot.1 {
            bot.1 = now + 0.25;
            let world = s
                .mirror
                .as_ref()
                .and_then(|m| m.preview_world(sim::Ruleset::default()));
            if let Some(mut w) = world {
                // The bot paces itself by tick; give it the mirror's.
                w.tick = s.mirror.as_ref().map_or(0, |m| m.tick);
                let cmds = s.bot.as_mut().map(|b| b.0.think(&w)).unwrap_or_default();
                for c in cmds {
                    s.send(Cmd::from_sim(c));
                }
            }
        }
    }
}
