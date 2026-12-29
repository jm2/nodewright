// SPDX-License-Identifier: GPL-3.0-or-later
//! The authoritative server, as a library (ADR 0004).
//!
//! A hosting client starts it with [`start`] and joins its own game with
//! [`ServerHandle::join_local`], through the same command path as remote
//! players. The headless `nodewright-server` binary runs the same code.
//!
//! The game loop has its own thread at the fixed tick rate. QUIC connections
//! run on a small tokio runtime and talk to the loop through a channel.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use proto::{
    ClientMsg, Cmd, DroneFrame, Lobby, Publisher, SeatToken, SeatView, ServerMsg, Welcome,
};
use sim::{PlayerId, Ruleset, World};

use crate::discovery::{self, GameInfo};
use crate::link::{Link, LinkEvent};
use crate::tls::{self, Fingerprint};

/// Everything a client is sent.
#[derive(Clone, Debug)]
pub enum Downlink {
    /// Reliable and ordered.
    Msg(ServerMsg),
    /// Unreliable; a newer frame supersedes it.
    Drones(DroneFrame),
}

/// Reliable messages that may wait for a remote client: many seconds of
/// snapshots. A client that falls further behind (or stops reading) is
/// disconnected, rather than the host holding ever more for it.
const OUTBOX_MSGS: usize = 1024;
/// Drone frames waiting to go out as datagrams; when it's full, frames are
/// dropped, as a newer one supersedes them anyway.
const OUTBOX_DRONES: usize = 64;

pub(crate) enum Outbox {
    Local(mpsc::Sender<Downlink>),
    Remote(RemoteOutbox),
}

pub(crate) struct RemoteOutbox {
    msgs: tokio::sync::mpsc::Sender<ServerMsg>,
    drones: tokio::sync::mpsc::Sender<DroneFrame>,
    /// Tells the connection to close: its client fell too far behind.
    kick: Arc<tokio::sync::Notify>,
}

impl Outbox {
    fn send(&self, d: Downlink) {
        use tokio::sync::mpsc::error::TrySendError;
        // A closed outbox just means the client has gone; the loop hears
        // about that separately.
        match self {
            Outbox::Local(tx) => {
                let _ = tx.send(d);
            }
            Outbox::Remote(r) => match d {
                Downlink::Msg(m) => {
                    if let Err(TrySendError::Full(_)) = r.msgs.try_send(m) {
                        r.kick.notify_one();
                    }
                }
                Downlink::Drones(f) => {
                    let _ = r.drones.try_send(f);
                }
            },
        }
    }
}

/// Commands one player may give in a tick (60 a second); more are dropped.
/// People give a few a second.
const MAX_COMMANDS_PER_TICK: usize = 16;

/// The reason a command is refused while the match is paused.
pub const PAUSED: &str = "Paused";

pub(crate) enum Inbound {
    Join {
        conn: u64,
        major: u16,
        name: String,
        resume: Option<SeatToken>,
        out: Outbox,
    },
    Msg {
        conn: u64,
        msg: ClientMsg,
    },
    Gone {
        conn: u64,
    },
    /// The host pauses or resumes the match.
    Pause(bool),
    /// Re-announce the LAN advert (e.g. after Android acquires the multicast
    /// lock or receives local-network permission).
    RefreshAdvert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatKind {
    Human,
    Ai(ai::Profile),
}

/// The AI's default profile, for AI seats and stand-ins.
const DEFAULT_AI: ai::Profile = ai::Profile {
    level: ai::Level::Normal,
    style: ai::Style::Balanced,
};

impl SeatKind {
    /// An AI seat with the default profile.
    pub const AI: SeatKind = SeatKind::Ai(DEFAULT_AI);

    pub fn is_ai(self) -> bool {
        matches!(self, SeatKind::Ai(_))
    }
}

#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Shown to joiners and on the LAN.
    pub name: String,
    pub w: u16,
    pub h: u16,
    pub seed: u64,
    pub rules: Ruleset,
    /// Snapshots per second (ADR 0004: 30 by default; 60 or 20 by choice).
    pub snapshot_hz: u32,
    pub seats: Vec<SeatKind>,
    /// Where to listen for QUIC; None for a local-only game.
    pub bind: Option<SocketAddr>,
    /// Advertise on the LAN over mDNS.
    pub advertise: bool,
    /// Human seats the host's own players will take (with
    /// [`ServerHandle::join_local`]), so the advert doesn't offer them.
    pub reserved_seats: u16,
    /// Countdown once every human seat is filled.
    pub start_delay_ms: u32,
    /// How long a seat waits for a dropped player before an AI stands in
    /// for them (ADR 0007).
    pub grace_ms: u32,
    /// Whether an AI plays an away player's seat (after the grace period,
    /// or at once if they left on purpose) until they come back. Without
    /// it the seat stays idle, its drones keeping their standing orders.
    pub stand_in: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            name: "Nodewright game".into(),
            w: 16,
            h: 16,
            seed: 1,
            rules: Ruleset::default(),
            snapshot_hz: 30,
            seats: vec![SeatKind::Human, SeatKind::AI],
            bind: None,
            advertise: false,
            reserved_seats: 0,
            start_delay_ms: 3000,
            grace_ms: 60_000,
            stand_in: true,
        }
    }
}

/// A running server. Dropping it stops the game and the network.
pub struct ServerHandle {
    /// The QUIC address actually bound (port 0 picks a free one).
    pub addr: Option<SocketAddr>,
    pub fingerprint: Option<Fingerprint>,
    /// Non-fatal LAN discovery warning when advertising failed or degraded.
    pub discovery_warning: Option<String>,
    discovery_blocked: Arc<AtomicBool>,
    inbound: mpsc::Sender<Inbound>,
    next_conn: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    game: Option<JoinHandle<()>>,
    net: Option<(JoinHandle<()>, tokio::sync::oneshot::Sender<()>)>,
    _firewall: Option<discovery::FirewallNudge>,
}

pub fn start(cfg: ServerConfig) -> Result<ServerHandle, String> {
    if cfg.seats.is_empty() {
        return Err("a game needs at least one seat".into());
    }
    // Clients refuse a larger board (proto::Welcome::check).
    let sizes = 1..=proto::MAX_BOARD;
    if !sizes.contains(&cfg.w) || !sizes.contains(&cfg.h) {
        return Err(format!(
            "the board can be at most {0}×{0}",
            proto::MAX_BOARD
        ));
    }
    let (in_tx, in_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let next_conn = Arc::new(AtomicU64::new(1));

    let mut addr = None;
    let mut fingerprint = None;
    let mut net = None;
    let mut firewall = None;
    if let Some(bind) = cfg.bind {
        if !bind.ip().is_loopback() {
            let nudge_port = if bind.port() != 0 {
                bind.port()
            } else {
                crate::DEFAULT_PORT
            };
            firewall = Some(discovery::FirewallNudge::start(nudge_port));
        }
        let (qcfg, fp) = tls::server_config()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let tx = in_tx.clone();
        let ids = next_conn.clone();
        let h = std::thread::Builder::new()
            .name("nodewright-net".into())
            .spawn(move || run_network(bind, qcfg, tx, ids, stop_rx, ready_tx))
            .map_err(|e| e.to_string())?;
        addr = Some(
            ready_rx
                .recv()
                .map_err(|_| "network thread failed to start".to_string())??,
        );
        fingerprint = Some(fp);
        net = Some((h, stop_tx));
    }

    let (advert, discovery_warning, advert_start_blocked) = match (cfg.advertise, addr) {
        (true, Some(a)) => {
            let humans = cfg.seats.iter().filter(|s| **s == SeatKind::Human).count() as u16;
            let humans = humans.saturating_sub(cfg.reserved_seats);
            let info = GameInfo {
                name: cfg.name.clone(),
                major: proto::PROTOCOL_MAJOR,
                ruleset: cfg.rules.id.to_string(),
                free: humans,
                seats: cfg.seats.len() as u16,
                fingerprint,
            };
            // Discovery is a convenience: a game still runs without it, but
            // surface any failure or degradation so the caller can log it.
            match discovery::advertise(&info, a.port()) {
                Ok(ad) => {
                    let warn = ad.warning().map(str::to_string);
                    (Some(ad), warn, false)
                }
                Err(e) => (
                    None,
                    Some(format!("LAN discovery couldn't start: {e}")),
                    e.permission_blocked(),
                ),
            }
        }
        _ => (None, None, false),
    };

    let discovery_blocked = Arc::new(AtomicBool::new(
        advert_start_blocked
            || advert
                .as_ref()
                .is_some_and(discovery::Advert::permission_blocked),
    ));
    let blocked_t = discovery_blocked.clone();
    let advert_port = addr.map(|a| a.port());
    let s = stop.clone();
    let game = std::thread::Builder::new()
        .name("nodewright-game".into())
        .spawn(move || {
            Game::new(
                cfg,
                advert,
                advert_port,
                fingerprint,
                advert_start_blocked,
                blocked_t,
            )
            .run(in_rx, s)
        })
        .map_err(|e| e.to_string())?;
    Ok(ServerHandle {
        addr,
        fingerprint,
        discovery_warning,
        discovery_blocked,
        inbound: in_tx,
        next_conn,
        stop,
        game: Some(game),
        net,
        _firewall: firewall,
    })
}

impl ServerHandle {
    /// Join this server from the same process (the host's own player).
    pub fn join_local(&self, name: &str) -> LocalLink {
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        let _ = self.inbound.send(Inbound::Join {
            conn,
            major: proto::PROTOCOL_MAJOR,
            name: name.to_string(),
            resume: None,
            out: Outbox::Local(tx),
        });
        LocalLink {
            conn,
            to_server: self.inbound.clone(),
            rx,
            greeted: false,
        }
    }

    /// Pause or resume the match for everyone, as the host's app does when
    /// a phone puts it in the background (ADR 0007). While paused no ticks
    /// pass, so the match clocks stop too, and commands are refused.
    pub fn set_paused(&self, paused: bool) {
        let _ = self.inbound.send(Inbound::Pause(paused));
    }

    /// Re-announce the LAN advert (e.g. after Android acquires its Wi-Fi
    /// multicast lock or receives local-network permission).
    pub fn refresh_discovery(&self) {
        let _ = self.inbound.send(Inbound::RefreshAdvert);
    }

    /// Whether the OS appears to be blocking LAN discovery while hosting.
    pub fn discovery_blocked(&self) -> bool {
        self.discovery_blocked.load(Ordering::Relaxed)
    }

    /// Where others on the LAN can join this game, best first: the
    /// machine's LAN addresses matching the listener's address family when
    /// listening on a wildcard address.
    pub fn lan_addrs(&self) -> Vec<SocketAddr> {
        match self.addr {
            Some(a) if a.ip().is_unspecified() => crate::discovery::lan_addrs()
                .into_iter()
                .filter(|ip| !a.is_ipv4() || ip.is_ipv4())
                .map(|ip| SocketAddr::new(ip, a.port()))
                .collect(),
            Some(a) => vec![a],
            None => Vec::new(),
        }
    }

    /// True once the game loop has ended (match over and stop requested, or failed).
    pub fn finished(&self) -> bool {
        self.game.as_ref().is_none_or(|g| g.is_finished())
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some((h, stop)) = self.net.take() {
            let _ = stop.send(());
            let _ = h.join();
        }
        if let Some(g) = self.game.take() {
            let _ = g.join();
        }
    }
}

/// The host's own connection, over channels instead of the network.
pub struct LocalLink {
    conn: u64,
    to_server: mpsc::Sender<Inbound>,
    rx: mpsc::Receiver<Downlink>,
    greeted: bool,
}

impl Link for LocalLink {
    fn send(&mut self, msg: ClientMsg) {
        let _ = self.to_server.send(Inbound::Msg {
            conn: self.conn,
            msg,
        });
    }
    fn try_recv(&mut self) -> Option<LinkEvent> {
        if !self.greeted {
            self.greeted = true;
            return Some(LinkEvent::Connected { fingerprint: None });
        }
        match self.rx.try_recv() {
            Ok(Downlink::Msg(ServerMsg::Refused { reason })) => Some(LinkEvent::Closed(reason)),
            Ok(Downlink::Msg(m)) => Some(LinkEvent::Msg(m)),
            Ok(Downlink::Drones(f)) => Some(LinkEvent::Drones(f)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(LinkEvent::Closed("the game has ended".into()))
            }
        }
    }
}

impl Drop for LocalLink {
    fn drop(&mut self) {
        let _ = self.to_server.send(Inbound::Gone { conn: self.conn });
    }
}

// ---------- the game loop ----------

struct Seat {
    kind: SeatKind,
    name: String,
    conn: Option<u64>,
    taken: bool,
    /// Proof of the seat for reconnecting; new for each player who takes it.
    token: SeatToken,
    /// When the player's connection went, mid-match.
    away_since: Option<Instant>,
}

/// A fresh random seat token.
fn new_token() -> SeatToken {
    let mut t = [0u8; 16];
    // The same random source as the TLS keys.
    if rustls::crypto::aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut t)
        .is_err()
    {
        // Never expected; a token from the clock still tells seats apart.
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        t = n.to_le_bytes();
    }
    t
}

#[derive(PartialEq)]
enum Phase {
    Lobby { starts_at: Option<Instant> },
    Running,
    Over { since: Instant },
}

struct Game {
    cfg: ServerConfig,
    world: World,
    ais: Vec<ai::Expander>,
    seats: Vec<Seat>,
    conns: HashMap<u64, (Outbox, Option<PlayerId>)>,
    publisher: Publisher,
    phase: Phase,
    pending: Vec<(PlayerId, sim::Command)>,
    /// AIs playing for away players, until they come back.
    stand_ins: Vec<ai::Expander>,
    /// The host has paused the match ([`ServerHandle::set_paused`]).
    paused: bool,
    /// The LAN advert, kept up to date with the open seats.
    advert: Option<discovery::Advert>,
    advert_port: Option<u16>,
    advert_retry: Option<(Instant, u8)>,
    advert_blocked: bool,
    discovery_blocked: Arc<AtomicBool>,
    fingerprint: Option<Fingerprint>,
}

impl Game {
    fn new(
        cfg: ServerConfig,
        advert: Option<discovery::Advert>,
        advert_port: Option<u16>,
        fingerprint: Option<Fingerprint>,
        advert_blocked: bool,
        discovery_blocked: Arc<AtomicBool>,
    ) -> Game {
        let n = cfg.seats.len() as u16;
        let starts = sim::maps::ring_starts(cfg.w, cfg.h, n, cfg.rules.core_size);
        let world = World::new(cfg.rules.clone(), cfg.w, cfg.h, cfg.seed, &starts);
        let mut publisher = Publisher::new(&world);
        // Bring the publisher's copy up to the starting board, so keyframes
        // sent from the lobby show it.
        let _ = publisher.delta(&world);
        let mut ais = Vec::new();
        let mut seats = Vec::new();
        for (i, k) in cfg.seats.iter().enumerate() {
            let ai = k.is_ai();
            if let SeatKind::Ai(profile) = *k {
                ais.push(ai::Expander::with(i as PlayerId, cfg.seed, profile));
            }
            seats.push(Seat {
                kind: *k,
                name: if ai {
                    format!("AI {}", i + 1)
                } else {
                    String::new()
                },
                conn: None,
                taken: ai,
                token: [0; 16],
                away_since: None,
            });
        }
        Game {
            cfg,
            world,
            ais,
            seats,
            conns: HashMap::new(),
            publisher,
            phase: Phase::Lobby { starts_at: None },
            pending: Vec::new(),
            stand_ins: Vec::new(),
            paused: false,
            advert,
            advert_port,
            advert_retry: None,
            advert_blocked,
            discovery_blocked,
            fingerprint,
        }
    }

    fn run(mut self, rx: mpsc::Receiver<Inbound>, stop: Arc<AtomicBool>) {
        let hz = self.world.rules.tick_hz;
        let tick_len = Duration::from_nanos(1_000_000_000 / u64::from(hz));
        let snap_every = (hz / self.cfg.snapshot_hz.clamp(1, hz)).max(1);
        let mut next_tick = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            let now = Instant::now();
            let wait = match self.phase {
                Phase::Running if !self.paused => next_tick.saturating_duration_since(now),
                _ => Duration::from_millis(20),
            };
            match rx.recv_timeout(wait) {
                Ok(m) => {
                    self.handle(m);
                    while let Ok(m) = rx.try_recv() {
                        self.handle(m);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.stand_in_for_the_away();
            self.retry_advert();
            self.discovery_blocked.store(
                self.advert_blocked
                    || self
                        .advert
                        .as_ref()
                        .is_some_and(discovery::Advert::permission_blocked),
                Ordering::Relaxed,
            );
            match self.phase {
                Phase::Lobby { starts_at: Some(t) } if Instant::now() >= t => {
                    self.phase = Phase::Running;
                    next_tick = Instant::now();
                    self.broadcast_lobby();
                }
                // Resume from now, rather than catching up the pause.
                Phase::Running if self.paused => next_tick = Instant::now(),
                Phase::Running => {
                    // Catch up if we fell behind, but never by more than a second.
                    let mut steps = 0;
                    while Instant::now() >= next_tick && steps < hz {
                        self.tick(snap_every);
                        next_tick += tick_len;
                        steps += 1;
                        if self.world.result.is_some() {
                            self.phase = Phase::Over {
                                since: Instant::now(),
                            };
                            break;
                        }
                    }
                    if steps == hz {
                        next_tick = Instant::now();
                    }
                }
                Phase::Over { since } if since.elapsed() > Duration::from_secs(1) => {
                    // Keep serving keyframes to late joiners until stopped.
                }
                _ => {}
            }
        }
    }

    fn tick(&mut self, snap_every: u32) {
        let mut cmds = std::mem::take(&mut self.pending);
        for a in self.ais.iter_mut().chain(&mut self.stand_ins) {
            for c in a.think(&self.world) {
                cmds.push((a.me, c));
            }
        }
        for (who, c, why) in self.world.step(&cmds) {
            if let Some((out, _)) = self.conns.values().find(|(_, seat)| *seat == Some(who)) {
                out.send(Downlink::Msg(ServerMsg::Rejected {
                    cmd: Cmd::from_sim(c),
                    reason: format!("{why:?}"),
                }));
            }
        }
        self.publisher.collect_events(&self.world);
        if self.world.tick.is_multiple_of(snap_every) || self.world.result.is_some() {
            let delta = self.publisher.delta(&self.world);
            let frames = Publisher::drone_frames(&self.world);
            for (out, _) in self.conns.values() {
                out.send(Downlink::Msg(ServerMsg::Delta(delta.clone())));
                for f in &frames {
                    out.send(Downlink::Drones(f.clone()));
                }
            }
        }
    }

    fn handle(&mut self, m: Inbound) {
        match m {
            Inbound::Join {
                conn,
                major,
                name,
                resume,
                out,
            } => self.join(conn, major, name, resume, out),
            Inbound::Msg { conn, msg } => match msg {
                ClientMsg::Command(c) => {
                    let seat = self.conns.get(&conn).and_then(|c| c.1);
                    if let (Some(who), Some(cmd), Phase::Running) = (seat, c.to_sim(), &self.phase)
                    {
                        if self.paused {
                            // Refused rather than kept, so nobody can line
                            // up moves to land together at the resume.
                            if let Some((out, _)) = self.conns.get(&conn) {
                                out.send(Downlink::Msg(ServerMsg::Rejected {
                                    cmd: c,
                                    reason: PAUSED.into(),
                                }));
                            }
                        } else if self.pending.iter().filter(|(p, _)| *p == who).count()
                            < MAX_COMMANDS_PER_TICK
                        {
                            self.pending.push((who, cmd));
                        }
                    }
                }
                ClientMsg::Leave => self.leave(conn, true),
                ClientMsg::Hello { .. } => {}
            },
            Inbound::Gone { conn } => self.leave(conn, false),
            Inbound::Pause(p) => {
                if self.paused != p {
                    self.paused = p;
                    self.broadcast_lobby();
                }
            }
            Inbound::RefreshAdvert => self.refresh_advert(0),
        }
    }

    fn retry_advert(&mut self) {
        if let Some((at, attempt)) = self.advert_retry
            && Instant::now() >= at
        {
            self.advert_retry = None;
            if self.advert.is_none() {
                self.refresh_advert(attempt);
            }
        }
    }

    fn refresh_advert(&mut self, attempt: u8) {
        const MAX_RETRIES: u8 = 5;
        if !self.cfg.advertise {
            self.advert_retry = None;
            return;
        }
        let Some(port) = self.advert_port else {
            self.advert_retry = None;
            return;
        };
        let open = match self.phase {
            Phase::Lobby { .. } => self.seats.iter().filter(|s| !s.taken).count() as u16,
            _ => 0,
        };
        if open == 0 {
            self.advert_retry = None;
            return;
        }
        // Drop first so any mDNS daemon or UDP responder started before
        // Android granted ACCESS_LOCAL_NETWORK / MulticastLock releases its
        // sockets and re-joins multicast cleanly.
        self.advert = None;
        let info = GameInfo {
            name: self.cfg.name.clone(),
            major: proto::PROTOCOL_MAJOR,
            ruleset: self.cfg.rules.id.to_string(),
            free: open,
            seats: self.seats.len() as u16,
            fingerprint: self.fingerprint,
        };
        match discovery::advertise(&info, port) {
            Ok(ad) => {
                self.advert = Some(ad);
                self.advert_retry = None;
                self.advert_blocked = false;
            }
            Err(e) if attempt < MAX_RETRIES => {
                self.advert_blocked = e.permission_blocked();
                let delay = Duration::from_secs(1 << attempt);
                self.advert_retry = Some((Instant::now() + delay, attempt + 1));
            }
            Err(e) => {
                self.advert_blocked = e.permission_blocked();
                self.advert_retry = None;
            }
        }
    }

    fn join(
        &mut self,
        conn: u64,
        major: u16,
        name: String,
        resume: Option<SeatToken>,
        out: Outbox,
    ) {
        if major != proto::PROTOCOL_MAJOR {
            out.send(Downlink::Msg(ServerMsg::Refused {
                reason: format!(
                    "Version mismatch: this game uses protocol {} and you have {major}. Update to join.",
                    proto::PROTOCOL_MAJOR
                ),
            }));
            return;
        }
        let name = if name.trim().is_empty() {
            "Player".to_string()
        } else {
            name.trim().chars().take(24).collect()
        };
        let held = |s: &Seat| s.kind == SeatKind::Human && s.taken;
        let seat = match resume {
            // Back to the seat this token holds, even over a connection
            // that hasn't been noticed gone yet (a phone that changed
            // networks). A token for another game gets no seat here.
            Some(t) => {
                let Some(i) = self.seats.iter().position(|s| held(s) && s.token == t) else {
                    out.send(Downlink::Msg(ServerMsg::Refused {
                        reason: "That game has ended, or your seat in it was taken back by name."
                            .into(),
                    }));
                    return;
                };
                Some(i)
            }
            // Rejoin an empty seat with this name (an app that restarted),
            // else take the first free one.
            None => self
                .seats
                .iter()
                .position(|s| held(s) && s.conn.is_none() && s.name == name)
                .or_else(|| {
                    self.seats
                        .iter()
                        .position(|s| s.kind == SeatKind::Human && !s.taken)
                }),
        };
        let Some(i) = seat else {
            out.send(Downlink::Msg(ServerMsg::Refused {
                reason: "The game is full.".into(),
            }));
            return;
        };
        if let Some(old) = self.seats[i].conn.take()
            && let Some((old_out, _)) = self.conns.remove(&old)
        {
            old_out.send(Downlink::Msg(ServerMsg::Refused {
                reason: "You joined this game again from elsewhere.".into(),
            }));
        }
        self.stand_ins.retain(|a| usize::from(a.me) != i);
        let s = &mut self.seats[i];
        // A token is proof of the seat: it's new for each player who takes
        // one, and a seat taken back by name rather than by token gets a new
        // one too, so a name alone never yields a token that still works.
        if !s.taken || resume.is_none() {
            s.token = new_token();
        }
        s.taken = true;
        s.conn = Some(conn);
        s.away_since = None;
        s.name = name;
        let token = s.token;
        let r = &self.world.rules;
        out.send(Downlink::Msg(ServerMsg::Welcome(Welcome {
            major: proto::PROTOCOL_MAJOR,
            minor: proto::PROTOCOL_MINOR,
            you: i as PlayerId,
            ruleset_id: r.id.to_string(),
            ruleset_hash: r.hash(),
            w: self.world.w,
            h: self.world.h,
            tick_hz: r.tick_hz,
            snapshot_hz: self.cfg.snapshot_hz.clamp(1, r.tick_hz),
            win: proto::WinView::from_sim(r.win),
            token,
        })));
        out.send(Downlink::Msg(ServerMsg::Keyframe(
            self.publisher.keyframe(&self.world),
        )));
        self.conns.insert(conn, (out, Some(i as PlayerId)));
        self.update_countdown();
        self.broadcast_lobby();
    }

    /// A player's connection has gone: on purpose (`Leave`) or not.
    fn leave(&mut self, conn: u64, on_purpose: bool) {
        let Some((_, seat)) = self.conns.remove(&conn) else {
            return;
        };
        if let Some(i) = seat {
            let s = &mut self.seats[usize::from(i)];
            s.conn = None;
            // Before the start, a seat someone leaves is free again; once
            // running, it's kept for them to come back to (ADR 0007).
            match self.phase {
                Phase::Lobby { .. } => {
                    s.taken = false;
                    s.name.clear();
                }
                _ => {
                    s.away_since = Some(Instant::now());
                    // No point waiting for someone who meant to go.
                    if on_purpose {
                        self.stand_in(usize::from(i));
                    }
                }
            }
        }
        self.update_countdown();
        self.broadcast_lobby();
    }

    /// An AI takes over a seat whose player is away, if the game has
    /// stand-ins and the match is still on.
    fn stand_in(&mut self, i: usize) -> bool {
        let playing = self.phase == Phase::Running;
        let me = i as PlayerId;
        if !self.cfg.stand_in || !playing || self.stand_ins.iter().any(|a| a.me == me) {
            return false;
        }
        let seed = self.cfg.seed ^ 0x57a4d ^ u64::from(me);
        self.stand_ins
            .push(ai::Expander::with(me, seed, DEFAULT_AI));
        true
    }

    /// Seats whose player has been away for the grace period get an AI.
    fn stand_in_for_the_away(&mut self) {
        let grace = Duration::from_millis(u64::from(self.cfg.grace_ms));
        let due: Vec<usize> = (0..self.seats.len())
            .filter(|&i| {
                let s = &self.seats[i];
                s.conn.is_none() && s.away_since.is_some_and(|t| t.elapsed() >= grace)
            })
            .collect();
        let mut changed = false;
        for i in due {
            changed |= self.stand_in(i);
        }
        if changed {
            self.broadcast_lobby();
        }
    }

    fn update_countdown(&mut self) {
        if let Phase::Lobby { starts_at } = &mut self.phase {
            let full = self.seats.iter().all(|s| s.taken);
            match (full, starts_at.is_some()) {
                (true, false) => {
                    *starts_at = Some(
                        Instant::now() + Duration::from_millis(u64::from(self.cfg.start_delay_ms)),
                    )
                }
                (false, true) => *starts_at = None,
                _ => {}
            }
        }
    }

    fn broadcast_lobby(&mut self) {
        let open = match self.phase {
            Phase::Lobby { .. } => self.seats.iter().filter(|s| !s.taken).count() as u16,
            _ => 0,
        };
        if let Some(a) = self.advert.as_mut() {
            a.set_open(open);
        }
        let (starts_in_ms, started) = match self.phase {
            Phase::Lobby { starts_at } => (
                starts_at.map(|t| t.saturating_duration_since(Instant::now()).as_millis() as u32),
                false,
            ),
            _ => (None, true),
        };
        let lobby = Lobby {
            seats: self
                .seats
                .iter()
                .enumerate()
                .map(|(i, s)| SeatView {
                    name: s.name.clone(),
                    ai: s.kind.is_ai(),
                    taken: s.taken,
                    away: s.away_since.is_some() && s.conn.is_none(),
                    stand_in: self.stand_ins.iter().any(|a| usize::from(a.me) == i),
                })
                .collect(),
            starts_in_ms,
            started,
            paused: self.paused,
        };
        for (out, _) in self.conns.values() {
            out.send(Downlink::Msg(ServerMsg::Lobby(lobby.clone())));
        }
    }
}

// ---------- QUIC ----------

/// Connections served at once: every seat, and room for players joining,
/// being refused or reconnecting. More are refused before the handshake.
const MAX_CONNECTIONS: usize = 64;
/// Of those, connections that haven't said hello yet.
const MAX_UNGREETED: usize = 16;
/// How long a connection has, once its handshake is done, to open the
/// control stream and say hello.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// Messages a client may send in a second; a hello and a few commands is
/// usual. More than this closes the connection.
const MAX_MSGS_PER_SEC: u32 = 1000;

/// Counts a connection as live until it's dropped.
struct Live(Arc<AtomicUsize>);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn run_network(
    bind: SocketAddr,
    qcfg: quinn::ServerConfig,
    inbound: mpsc::Sender<Inbound>,
    ids: Arc<AtomicU64>,
    stop: tokio::sync::oneshot::Receiver<()>,
    ready: mpsc::Sender<Result<SocketAddr, String>>,
) {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    rt.block_on(async move {
        let endpoint = match quinn::Endpoint::server(qcfg, bind) {
            Ok(e) => e,
            Err(e) => {
                let _ = ready.send(Err(format!("can't listen on {bind}: {e}")));
                return;
            }
        };
        let _ = ready.send(endpoint.local_addr().map_err(|e| e.to_string()));
        let live = Arc::new(AtomicUsize::new(0));
        let greeting = Arc::new(tokio::sync::Semaphore::new(MAX_UNGREETED));
        let mut stop = stop;
        loop {
            tokio::select! {
                _ = &mut stop => break,
                inc = endpoint.accept() => {
                    let Some(inc) = inc else { break };
                    if live.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                        inc.refuse();
                        continue;
                    }
                    let Ok(permit) = greeting.clone().try_acquire_owned() else {
                        inc.refuse();
                        continue;
                    };
                    live.fetch_add(1, Ordering::Relaxed);
                    let counted = Live(live.clone());
                    let id = ids.fetch_add(1, Ordering::Relaxed);
                    let tx = inbound.clone();
                    tokio::spawn(async move {
                        let _ = serve(inc, id, tx.clone(), permit).await;
                        let _ = tx.send(Inbound::Gone { conn: id });
                        drop(counted);
                    });
                }
            }
        }
        endpoint.close(0u32.into(), b"server stopped");
        endpoint.wait_idle().await;
    });
}

/// One remote client, from its handshake (bounded by the idle timeout) to
/// the end. `greeting` is its place among the connections yet to say hello.
async fn serve(
    inc: quinn::Incoming,
    id: u64,
    inbound: mpsc::Sender<Inbound>,
    greeting: tokio::sync::OwnedSemaphorePermit,
) -> Result<(), String> {
    let conn = inc.await.map_err(|e| e.to_string())?;
    let mut de = proto::Deframer::with_limit(proto::MAX_CLIENT_FRAME);
    let (mut ctl_send, mut ctl_recv, hello) = tokio::time::timeout(HELLO_TIMEOUT, async {
        let (send, mut recv) = conn.accept_bi().await.map_err(|e| e.to_string())?;
        let hello = crate::link::read_msg::<ClientMsg>(&mut recv, &mut de).await?;
        Ok::<_, String>((send, recv, hello))
    })
    .await
    .map_err(|_| "no hello".to_string())??;
    drop(greeting);
    let ClientMsg::Hello {
        major,
        name,
        resume,
        ..
    } = hello
    else {
        return Err("expected hello".into());
    };
    let (msgs_tx, mut msgs) = tokio::sync::mpsc::channel(OUTBOX_MSGS);
    let (drones_tx, mut drones) = tokio::sync::mpsc::channel(OUTBOX_DRONES);
    let kick = Arc::new(tokio::sync::Notify::new());
    inbound
        .send(Inbound::Join {
            conn: id,
            major,
            name,
            resume,
            out: Outbox::Remote(RemoteOutbox {
                msgs: msgs_tx,
                drones: drones_tx,
                kick: kick.clone(),
            }),
        })
        .map_err(|_| "server gone".to_string())?;

    // The first reply (welcome or refusal) goes back on the control stream;
    // everything after it on a stream of its own, and drones as datagrams.
    let writer = {
        let conn = conn.clone();
        async move {
            match msgs.recv().await {
                Some(m @ ServerMsg::Welcome(_)) => {
                    ctl_send
                        .write_all(&proto::frame(&m))
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Some(m) => {
                    ctl_send
                        .write_all(&proto::frame(&m))
                        .await
                        .map_err(|e| e.to_string())?;
                    let _ = ctl_send.finish();
                    // Long enough for the refusal to arrive; a client that
                    // never acknowledges it doesn't keep the connection.
                    let _ = tokio::time::timeout(Duration::from_secs(2), ctl_send.stopped()).await;
                    return Err("refused".to_string());
                }
                None => return Err("server gone".to_string()),
            }
            let mut world = conn.open_uni().await.map_err(|e| e.to_string())?;
            loop {
                tokio::select! {
                    biased;
                    m = msgs.recv() => match m {
                        Some(m) => world
                            .write_all(&proto::frame(&m))
                            .await
                            .map_err(|e| e.to_string())?,
                        None => break,
                    },
                    f = drones.recv() => match f {
                        Some(f) => {
                            let _ = conn.send_datagram(proto::encode(&f).into());
                        }
                        None => break,
                    },
                }
            }
            Ok::<(), String>(())
        }
    };
    let reader = async move {
        let (mut since, mut count) = (std::time::Instant::now(), 0u32);
        loop {
            let msg = crate::link::read_msg::<ClientMsg>(&mut ctl_recv, &mut de).await?;
            if since.elapsed() >= Duration::from_secs(1) {
                (since, count) = (std::time::Instant::now(), 0);
            }
            count += 1;
            if count > MAX_MSGS_PER_SEC {
                return Err("too many messages".into());
            }
            if inbound.send(Inbound::Msg { conn: id, msg }).is_err() {
                return Err::<(), String>("server gone".into());
            }
        }
    };
    tokio::select! {
        r = writer => r,
        r = reader => r,
        _ = kick.notified() => Err("too far behind".into()),
    }
}
