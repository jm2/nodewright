// SPDX-License-Identifier: GPL-3.0-or-later
//! The connection to a game, local or remote, and the client's view of it.

use std::net::SocketAddr;
use std::sync::{Mutex, mpsc};

use bevy::prelude::*;
use net::{Fingerprint, Link, LinkEvent, SeatKind, ServerConfig, ServerHandle};
use proto::{
    ClientMsg, Cmd, EventView, Lobby, Mirror, Publisher, SeatToken, SeatView, ServerMsg, Welcome,
};

use crate::playback::Playback;
use sim::{PlayerId, World};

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
    /// AI only, simulated right here with no server or network: the menu's
    /// backdrop. The first `warmup_secs` are played out before it shows.
    Demo { players: u16, warmup_secs: u32 },
}

/// A match the client simulates itself (see [`Mode::Demo`]).
struct Demo {
    world: World,
    ais: Vec<ai::Expander>,
    publisher: Publisher,
    /// Ticks due but not yet simulated.
    owed: f64,
}

impl Demo {
    /// Set up and play the warm-up. Slow in debug builds, so it runs on a thread.
    fn warm(rules: sim::Ruleset, size: u16, players: u16, seed: u64, warmup_secs: u32) -> Demo {
        let starts = sim::maps::ring_starts(size, size, players, rules.core_size);
        let mut world = World::new(rules, size, size, seed, &starts);
        let mut ais: Vec<ai::Expander> =
            ai::Profile::mixed(ai::Level::Normal, seed, players.into())
                .enumerate()
                .map(|(p, prof)| ai::Expander::with(p as PlayerId, seed, prof))
                .collect();
        let ticks = warmup_secs * world.rules.tick_hz;
        for _ in 0..ticks {
            Demo::step(&mut world, &mut ais);
        }
        let publisher = Publisher::new(&world);
        Demo {
            world,
            ais,
            publisher,
            owed: 0.0,
        }
    }

    fn step(world: &mut World, ais: &mut [ai::Expander]) {
        let mut cmds = Vec::new();
        for a in ais.iter_mut() {
            for c in a.think(world) {
                cmds.push((a.me, c));
            }
        }
        world.step(&cmds);
    }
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
    /// How the match is won (for games this client hosts).
    pub win: sim::WinRules,
    /// How well the AI seats play (for games this client hosts).
    pub level: ai::Level,
}

impl Options {
    /// The match playing behind the main menu: AI only, on autoplay.
    pub fn backdrop(seed: u64) -> Options {
        Options {
            mode: Mode::Demo {
                players: 6,
                warmup_secs: 150,
            },
            name: String::new(),
            size: 28,
            seed,
            snapshot_hz: 30,
            autoplay: false,
            win: sim::WinRules::ENDLESS,
            level: ai::Level::Normal,
        }
    }

    /// Whether this client runs the server (so it can start a new match).
    pub fn hosts(&self) -> bool {
        matches!(self.mode, Mode::Solo { .. } | Mode::Host { .. })
    }
}

/// A seed from the clock, for matches that don't ask for one.
pub fn time_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Finding,
    Connecting,
    Lobby,
    Playing,
    /// The connection to the host dropped mid-match; trying to get back to
    /// the seat (ADR 0007).
    Reconnecting,
    Over,
    Closed(String),
}

/// How long to keep trying to get back into a match, and how long to wait
/// between tries (s). The host keeps the seat for longer (an AI plays it
/// after a minute), but a host that has been gone this long has likely
/// ended the game.
const RETRY_FOR: f64 = 120.0;
const RETRY_EVERY: f64 = 2.0;

/// Where a remote match is, and the token for this seat in it.
#[derive(Clone, Copy, Debug)]
struct Rejoin {
    addr: SocketAddr,
    fingerprint: Fingerprint,
    token: SeatToken,
}

/// Trying to reconnect: since when, when to try next, and why the last
/// try failed.
#[derive(Clone, Debug)]
pub struct Retry {
    pub since: f64,
    next: f64,
    pub why: String,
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
    server: Option<Mutex<ServerHandle>>,
    browser: Option<Mutex<net::discovery::Browser>>,
    /// The host this session connects to over the network, and the
    /// certificate it was told to expect, if any.
    remote: Option<(SocketAddr, Option<Fingerprint>)>,
    rejoin: Option<Rejoin>,
    pub retry: Option<Retry>,
    /// Back from a dropped connection: the match "starts" again quietly.
    rejoined: bool,
    pub opts: Options,
    pub status: Status,
    pub welcome: Option<Welcome>,
    pub lobby: Option<Lobby>,
    pub mirror: Option<Mirror>,
    /// The host certificate's fingerprint (manual joins show it).
    pub fingerprint: Option<Fingerprint>,
    /// Address and fingerprint others can use to join a game hosted here.
    pub hosting: Option<(SocketAddr, Fingerprint)>,
    /// While hosting: where others on the LAN can join, best first.
    pub reach: Vec<SocketAddr>,
    pub toasts: Vec<Toast>,
    /// Events not yet turned into effects.
    pub events: Vec<EventView>,
    /// The same events, not yet turned into sounds.
    pub heard: Vec<EventView>,
    /// Bumped whenever board structure changes, so the scene knows to sync.
    pub structure_rev: u64,
    /// The clock drones are drawn by, once the match's tick rate is known.
    playback: Option<Playback>,
    /// The fractional tick to draw drones at this frame.
    pub draw_tick: f64,
    bot: Option<(ai::Expander, f64)>,
    demo: Option<Demo>,
    demo_rx: Option<Mutex<mpsc::Receiver<Demo>>>,
}

impl Session {
    /// A session with nothing connected yet.
    pub fn empty(opts: Options) -> Session {
        Session {
            link: None,
            server: None,
            browser: None,
            remote: None,
            rejoin: None,
            retry: None,
            rejoined: false,
            opts: opts.clone(),
            status: Status::Connecting,
            welcome: None,
            lobby: None,
            mirror: None,
            fingerprint: None,
            hosting: None,
            reach: Vec::new(),
            toasts: Vec::new(),
            events: Vec::new(),
            heard: Vec::new(),
            structure_rev: 0,
            playback: None,
            draw_tick: 0.0,
            bot: None,
            demo: None,
            demo_rx: None,
        }
    }

    pub fn start(opts: Options) -> Session {
        let mut s = Session::empty(opts.clone());
        let local = |humans: usize, ais: usize, bind: Option<SocketAddr>| ServerConfig {
            name: format!("{}'s game", opts.name),
            w: opts.size,
            h: opts.size,
            seed: opts.seed,
            snapshot_hz: opts.snapshot_hz,
            seats: std::iter::repeat_n(SeatKind::Human, humans.max(1))
                .chain(ai::Profile::mixed(opts.level, opts.seed, ais).map(SeatKind::Ai))
                .collect(),
            bind,
            advertise: bind.is_some(),
            reserved_seats: 1,
            start_delay_ms: if humans > 1 { 3000 } else { 500 },
            rules: sim::Ruleset {
                win: opts.win,
                ..sim::Ruleset::default()
            },
            // Seats wait a minute for a dropped player, then an AI plays
            // them until they're back (ADR 0007).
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
                s.link = Some(Mutex::new(Box::new(net::connect(addr, pin, &opts.name))));
                s.remote = Some((addr, pin));
            }
            Mode::Demo {
                players,
                warmup_secs,
            } => {
                let (tx, rx) = mpsc::channel();
                let rules = sim::Ruleset {
                    win: opts.win,
                    ..sim::Ruleset::default()
                };
                let (size, seed) = (opts.size, opts.seed);
                std::thread::spawn(move || {
                    let _ = tx.send(Demo::warm(rules, size, players, seed, warmup_secs));
                });
                s.demo_rx = Some(Mutex::new(rx));
            }
            Mode::Discover => match net::discovery::Browser::new() {
                Ok(b) => {
                    if let Some(w) = b.warning() {
                        warn!("{w}");
                    }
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
                if let Some(w) = &server.discovery_warning {
                    warn!("{w}");
                }
                if let (Some(a), Some(f)) = (server.addr, server.fingerprint) {
                    self.hosting = Some((a, f));
                }
                self.reach = server.lan_addrs();
                self.link = Some(Mutex::new(Box::new(server.join_local(&self.opts.name))));
                self.server = Some(Mutex::new(server));
            }
            Err(e) => self.status = Status::Closed(format!("Couldn't start the game: {e}")),
        }
    }

    /// This session uses LAN discovery: it's looking for a game
    /// (`--find`) or hosting one others can find.
    pub fn on_lan(&self) -> bool {
        self.browser.is_some() || self.hosting.is_some()
    }

    /// Whether the OS appears to be blocking LAN discovery while hosting.
    pub fn discovery_blocked(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|s| s.lock().expect("server lock").discovery_blocked())
    }

    /// This session uses the local network (hosting, browsing, or joining).
    #[cfg(target_os = "android")]
    pub fn uses_local_network(&self) -> bool {
        self.on_lan() || self.remote.is_some()
    }

    /// Re-announce a hosted LAN advert or re-probe a `--find` browser (for
    /// example after Android acquires its Wi-Fi multicast lock or receives
    /// local-network permission), and retry a pending remote join if it was
    /// blocked before permission was granted.
    pub fn refresh_lan(&mut self) {
        if let Some(s) = &self.server {
            s.lock().expect("server lock").refresh_discovery();
        }
        if let Some(b) = &self.browser {
            b.lock().expect("browser lock").refresh();
        }
        if matches!(self.status, Status::Connecting | Status::Closed(_))
            && let Some((addr, pin)) = self.remote
        {
            self.link = Some(Mutex::new(Box::new(net::connect(
                addr,
                pin,
                &self.opts.name,
            ))));
            self.status = Status::Connecting;
        }
    }

    /// The rules in play: the default ruleset with the host's win settings.
    pub fn rules(&self) -> sim::Ruleset {
        let mut r = sim::Ruleset::default();
        if let Some(w) = &self.welcome {
            r.win = w.win.to_sim();
        }
        r
    }

    /// Pause or resume a match this app hosts (solo or LAN); a joined one
    /// is the host's to pause.
    pub fn set_paused(&self, paused: bool) {
        if let Some(s) = &self.server {
            s.lock().expect("server lock").set_paused(paused);
        }
    }

    /// The host has paused the match.
    pub fn paused(&self) -> bool {
        self.lobby.as_ref().is_some_and(|l| l.paused)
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

    /// Tell the playback clock about this frame's newest drone frame, and
    /// set the tick to draw drones at.
    fn update_playback(&mut self, now: f64) {
        let (Some(w), Some(m)) = (&self.welcome, &self.mirror) else {
            self.playback = None;
            return;
        };
        let p = self
            .playback
            .get_or_insert_with(|| Playback::new(w.tick_hz, w.snapshot_hz));
        if m.drone_tick > 0 {
            p.arrived(now, m.drone_tick);
        }
        self.draw_tick = p.tick_at(now);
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

    /// Run the self-simulated match: show it once warmed up, then advance it
    /// in real time and publish to the mirror as a server would.
    fn run_demo(&mut self, dt: f64) {
        let ready = self
            .demo_rx
            .as_ref()
            .and_then(|rx| rx.lock().expect("demo lock").try_recv().ok());
        if let Some(mut d) = ready {
            self.demo_rx = None;
            let w = &d.world;
            let n = w.players.len();
            self.welcome = Some(Welcome {
                major: proto::PROTOCOL_MAJOR,
                minor: proto::PROTOCOL_MINOR,
                you: 0,
                ruleset_id: w.rules.id.to_string(),
                ruleset_hash: w.rules.hash(),
                w: w.w,
                h: w.h,
                tick_hz: w.rules.tick_hz,
                snapshot_hz: self.opts.snapshot_hz,
                win: proto::WinView::from_sim(w.rules.win),
                token: [0; 16],
            });
            self.lobby = Some(Lobby {
                seats: (0..n)
                    .map(|i| SeatView {
                        name: format!("AI {}", i + 1),
                        ai: true,
                        taken: true,
                        away: false,
                        stand_in: false,
                    })
                    .collect(),
                starts_in_ms: None,
                started: true,
                paused: false,
            });
            let _ = d.publisher.delta(&d.world);
            let mut m = Mirror::new(d.world.w, d.world.h);
            m.apply_keyframe(&d.publisher.keyframe(&d.world));
            for f in Publisher::drone_frames(&d.world) {
                m.apply_drones(f);
            }
            self.mirror = Some(m);
            self.structure_rev += 1;
            self.status = Status::Playing;
            self.demo = Some(d);
        }
        let Some(d) = self.demo.as_mut() else { return };
        let hz = d.world.rules.tick_hz;
        let snap_every = (hz / self.opts.snapshot_hz.max(1)).max(1);
        // Never fall more than a few ticks behind (a slow frame skips time).
        d.owed = (d.owed + dt * f64::from(hz)).min(8.0);
        while d.owed >= 1.0 && d.world.result.is_none() {
            d.owed -= 1.0;
            Demo::step(&mut d.world, &mut d.ais);
            d.publisher.collect_events(&d.world);
            if d.world.tick.is_multiple_of(snap_every) || d.world.result.is_some() {
                let delta = d.publisher.delta(&d.world);
                if let Some(m) = self.mirror.as_mut() {
                    m.apply_delta(&delta);
                    self.heard.extend_from_slice(&m.events);
                    self.events.append(&mut m.events);
                    for f in Publisher::drone_frames(&d.world) {
                        m.apply_drones(f);
                    }
                    if m.result.is_some() {
                        self.status = Status::Over;
                    }
                }
                self.structure_rev += 1;
            }
        }
    }

    /// Toasts for the events everyone should hear about.
    fn announce(&mut self, events: &[EventView], now: f64) {
        let hz = self.welcome.as_ref().map_or(60, |w| w.tick_hz).max(1);
        let tick = self.mirror.as_ref().map_or(0, |m| m.tick);
        for e in events {
            match *e {
                EventView::Eliminated { player } => {
                    let text = if Some(player) == self.you() {
                        "Your core has fallen.".to_string()
                    } else {
                        format!("{} has been knocked out.", self.seat_name(player))
                    };
                    self.toast(now, text, Some(player) == self.you());
                }
                EventView::SuddenDeath { ends } => {
                    let secs = ends.saturating_sub(tick) / hz;
                    let text = format!(
                        "Stalemate: sudden death! The largest territory in {} wins.",
                        clock_text(secs)
                    );
                    self.toast(now, text, true);
                }
                _ => {}
            }
        }
    }

    /// Takes in what the link has brought, and retries a dropped one.
    fn poll(&mut self, now: f64) {
        let mut events = Vec::new();
        if let Some(l) = &self.link {
            let mut l = l.lock().expect("link lock");
            while let Some(e) = l.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            self.handle(e, now);
        }
        self.retry_now(now);
    }

    /// While reconnecting, start the next try when it's due, or give up.
    fn retry_now(&mut self, now: f64) {
        if self.status != Status::Reconnecting || self.link.is_some() {
            return;
        }
        let (Some(r), Some(j)) = (self.retry.as_mut(), self.rejoin) else {
            return;
        };
        if now - r.since > RETRY_FOR {
            let why = format!("Lost the connection to the host ({}).", r.why);
            self.retry = None;
            self.status = Status::Closed(why);
        } else if now >= r.next {
            r.next = f64::INFINITY;
            let link = net::reconnect(j.addr, j.fingerprint, &self.opts.name, j.token);
            self.link = Some(Mutex::new(Box::new(link)));
        }
    }

    /// How a seat's player is doing, for the standings: away, or away with
    /// an AI playing for them.
    pub fn seat_note(&self, p: PlayerId) -> &'static str {
        match self
            .lobby
            .as_ref()
            .and_then(|l| l.seats.get(usize::from(p)))
        {
            Some(s) if s.stand_in => "AI",
            Some(s) if s.away => "away",
            _ => "",
        }
    }

    fn handle(&mut self, e: LinkEvent, now: f64) {
        match e {
            LinkEvent::Connected { fingerprint } => self.fingerprint = fingerprint,
            LinkEvent::Msg(m) => match m {
                ServerMsg::Welcome(w) => {
                    // A host's numbers size the client's copy of the board:
                    // a welcome for one too large to hold ends the session.
                    if let Err(e) = w.check() {
                        self.link = None;
                        self.status = Status::Closed(e);
                        return;
                    }
                    self.mirror = Some(Mirror::new(w.w, w.h));
                    let rules = sim::Ruleset {
                        win: w.win.to_sim(),
                        ..sim::Ruleset::default()
                    };
                    if w.ruleset_hash != rules.hash() {
                        self.toast(
                            now,
                            "The host uses a different ruleset; previews may be off.",
                            true,
                        );
                    }
                    // A remote seat can be got back with its token.
                    if let Some((addr, pin)) = self.remote
                        && let Some(fingerprint) = pin.or(self.fingerprint)
                    {
                        self.rejoin = Some(Rejoin {
                            addr,
                            fingerprint,
                            token: w.token,
                        });
                    }
                    if self.retry.take().is_some() {
                        self.rejoined = true;
                        self.toast(now, "Reconnected.", false);
                    }
                    self.welcome = Some(w);
                    self.status = Status::Lobby;
                }
                ServerMsg::Refused { reason } => self.status = Status::Closed(reason),
                ServerMsg::Lobby(l) => {
                    if l.started && self.status == Status::Lobby {
                        self.status = Status::Playing;
                        if !std::mem::take(&mut self.rejoined) {
                            self.toast(now, "The match has started.", false);
                        }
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
                        self.heard.extend_from_slice(&m.events);
                        self.events.append(&mut m.events);
                        if m.result.is_some() && self.status != Status::Over {
                            self.status = Status::Over;
                        }
                    }
                    self.announce(&d.events, now);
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
                    let text = if reason == net::PAUSED {
                        "The match is paused."
                    } else {
                        why.map_or("That move was refused.", crate::input::reject_text)
                    };
                    self.toast(now, text, true);
                }
            },
            LinkEvent::Drones(f) => {
                if let Some(m) = self.mirror.as_mut() {
                    m.apply_drones(f);
                }
            }
            LinkEvent::Closed(reason) => {
                self.retry = None;
                if self.status != Status::Over {
                    self.status = Status::Closed(reason);
                }
            }
            // The network lost the host mid-match: try to get back in.
            LinkEvent::Lost(why) => {
                let rejoining = self.rejoin.is_some()
                    && matches!(self.status, Status::Playing | Status::Reconnecting);
                self.link = None;
                if !rejoining {
                    if self.status != Status::Over {
                        self.status = Status::Closed(why);
                    }
                    return;
                }
                if self.status == Status::Playing {
                    self.toast(now, "Lost the connection to the host.", true);
                }
                self.status = Status::Reconnecting;
                let since = self.retry.as_ref().map_or(now, |r| r.since);
                self.retry = Some(Retry {
                    since,
                    next: now + RETRY_EVERY,
                    why,
                });
            }
        }
    }
}

/// Pump the link every frame.
pub fn pump(mut s: ResMut<Session>, time: Res<Time>) {
    let now = time.elapsed_secs_f64();
    if let Some(b) = &s.browser {
        let found = b.lock().expect("browser lock").poll();
        if let Some(g) = found.into_iter().find(|g| {
            g.info.major == proto::PROTOCOL_MAJOR && g.info.free > 0 && !g.addrs.is_empty()
        }) && let Some(&addr) = g.addrs.first()
        {
            let link = net::connect(addr, g.info.fingerprint, &s.opts.name);
            s.link = Some(Mutex::new(Box::new(link)));
            s.remote = Some((addr, g.info.fingerprint));
            s.browser = None;
            s.status = Status::Connecting;
            let msg = format!("Joining \"{}\" at {addr}", g.info.name);
            s.toast(now, msg, false);
        }
    }
    s.poll(now);
    s.run_demo(time.delta_secs_f64());
    s.update_playback(now);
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
            let world = s.mirror.as_ref().and_then(|m| m.preview_world(s.rules()));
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

/// Seconds as m:ss.
pub fn clock_text(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Polls with a clock that runs `speed` times as fast as the real one,
    /// until `done` or ten real seconds.
    fn run(s: &mut Session, clock: &mut f64, speed: f64, done: impl Fn(&Session) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            s.poll(*clock);
            if done(s) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
            *clock += 0.01 * speed;
        }
        false
    }

    fn joining(addr: SocketAddr, fp: Fingerprint) -> Session {
        Session::start(Options {
            mode: Mode::Join {
                addr,
                pin: Some(fp),
            },
            name: "Guest".into(),
            ..Options::backdrop(1)
        })
    }

    #[test]
    fn a_dropped_connection_comes_back_to_the_same_seat() {
        let server = net::start(ServerConfig {
            w: 12,
            h: 12,
            seats: vec![SeatKind::Human, SeatKind::Human],
            bind: Some("127.0.0.1:0".parse().unwrap()),
            start_delay_ms: 100,
            ..ServerConfig::default()
        })
        .unwrap();
        let _host = server.join_local("Host");
        let mut s = joining(server.addr.unwrap(), server.fingerprint.unwrap());
        let mut clock = 0.0;
        assert!(run(&mut s, &mut clock, 1.0, |s| s.status == Status::Playing));
        let seat = s.you();

        // The network loses the host.
        s.handle(LinkEvent::Lost("timed out".into()), clock);
        assert_eq!(s.status, Status::Reconnecting);
        assert!(s.link.is_none());
        assert!(
            run(&mut s, &mut clock, 1.0, |s| s.status == Status::Playing),
            "back in: {:?}",
            s.status
        );
        assert_eq!(s.you(), seat);
        assert!(s.retry.is_none());
        let said: Vec<&str> = s.toasts.iter().map(|t| t.text.as_str()).collect();
        assert!(said.contains(&"Reconnected."), "{said:?}");
        let started = said.iter().filter(|t| **t == "The match has started.");
        assert_eq!(
            started.count(),
            1,
            "coming back isn't a new start: {said:?}"
        );
    }

    #[test]
    fn reconnecting_gives_up_once_the_host_is_long_gone() {
        let server = net::start(ServerConfig {
            w: 12,
            h: 12,
            seats: vec![SeatKind::Human, SeatKind::Human],
            bind: Some("127.0.0.1:0".parse().unwrap()),
            start_delay_ms: 100,
            ..ServerConfig::default()
        })
        .unwrap();
        let host = server.join_local("Host");
        let mut s = joining(server.addr.unwrap(), server.fingerprint.unwrap());
        let mut clock = 0.0;
        assert!(run(&mut s, &mut clock, 1.0, |s| s.status == Status::Playing));
        drop(host);
        drop(server);
        s.handle(LinkEvent::Lost("timed out".into()), clock);
        // Each try fails; time runs fast so the deadline passes.
        assert!(run(&mut s, &mut clock, 40.0, |s| matches!(
            s.status,
            Status::Closed(_)
        )));
        let Status::Closed(why) = &s.status else {
            unreachable!()
        };
        assert!(why.starts_with("Lost the connection to the host"), "{why}");
    }

    #[test]
    fn a_lost_connection_before_the_match_just_closes() {
        let mut s = Session::empty(Options::backdrop(1));
        s.handle(LinkEvent::Lost("no answer".into()), 0.0);
        assert_eq!(s.status, Status::Closed("no answer".into()));
    }
}
