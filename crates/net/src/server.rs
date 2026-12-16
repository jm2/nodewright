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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use proto::{ClientMsg, Cmd, DroneFrame, Lobby, Publisher, SeatView, ServerMsg, Welcome};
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

pub(crate) enum Outbox {
    Local(mpsc::Sender<Downlink>),
    Remote(tokio::sync::mpsc::UnboundedSender<Downlink>),
}

impl Outbox {
    fn send(&self, d: Downlink) {
        // A closed outbox just means the client has gone; the loop hears
        // about that separately.
        let _ = match self {
            Outbox::Local(tx) => tx.send(d).map_err(|_| ()),
            Outbox::Remote(tx) => tx.send(d).map_err(|_| ()),
        };
    }
}

/// The reason a command is refused while the match is paused.
pub const PAUSED: &str = "Paused";

pub(crate) enum Inbound {
    Join {
        conn: u64,
        major: u16,
        name: String,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatKind {
    Human,
    Ai(ai::Profile),
}

impl SeatKind {
    /// An AI seat with the default profile.
    pub const AI: SeatKind = SeatKind::Ai(ai::Profile {
        level: ai::Level::Normal,
        style: ai::Style::Balanced,
    });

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
        }
    }
}

/// A running server. Dropping it stops the game and the network.
pub struct ServerHandle {
    /// The QUIC address actually bound (port 0 picks a free one).
    pub addr: Option<SocketAddr>,
    pub fingerprint: Option<Fingerprint>,
    inbound: mpsc::Sender<Inbound>,
    next_conn: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    game: Option<JoinHandle<()>>,
    net: Option<(JoinHandle<()>, tokio::sync::oneshot::Sender<()>)>,
}

pub fn start(cfg: ServerConfig) -> Result<ServerHandle, String> {
    if cfg.seats.is_empty() {
        return Err("a game needs at least one seat".into());
    }
    let (in_tx, in_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let next_conn = Arc::new(AtomicU64::new(1));

    let mut addr = None;
    let mut fingerprint = None;
    let mut net = None;
    if let Some(bind) = cfg.bind {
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

    let advert = match (cfg.advertise, addr) {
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
            // Discovery is a convenience: a game still runs without it.
            discovery::advertise(&info, a.port()).ok()
        }
        _ => None,
    };

    let s = stop.clone();
    let game = std::thread::Builder::new()
        .name("nodewright-game".into())
        .spawn(move || Game::new(cfg, advert).run(in_rx, s))
        .map_err(|e| e.to_string())?;
    Ok(ServerHandle {
        addr,
        fingerprint,
        inbound: in_tx,
        next_conn,
        stop,
        game: Some(game),
        net,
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
    /// The host has paused the match ([`ServerHandle::set_paused`]).
    paused: bool,
    /// The LAN advert, kept up to date with the open seats.
    advert: Option<discovery::Advert>,
}

impl Game {
    fn new(cfg: ServerConfig, advert: Option<discovery::Advert>) -> Game {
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
            paused: false,
            advert,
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
        for a in &mut self.ais {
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
                out,
            } => self.join(conn, major, name, out),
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
                        } else {
                            self.pending.push((who, cmd));
                        }
                    }
                }
                ClientMsg::Leave => self.leave(conn),
                ClientMsg::Hello { .. } => {}
            },
            Inbound::Gone { conn } => self.leave(conn),
            Inbound::Pause(p) => {
                if self.paused != p {
                    self.paused = p;
                    self.broadcast_lobby();
                }
            }
        }
    }

    fn join(&mut self, conn: u64, major: u16, name: String, out: Outbox) {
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
        // Rejoin the seat with this name if it's empty, else take the first free one.
        let seat = self
            .seats
            .iter()
            .position(|s| {
                s.kind == SeatKind::Human && s.taken && s.conn.is_none() && s.name == name
            })
            .or_else(|| {
                self.seats
                    .iter()
                    .position(|s| s.kind == SeatKind::Human && !s.taken)
            });
        let Some(i) = seat else {
            out.send(Downlink::Msg(ServerMsg::Refused {
                reason: "The game is full.".into(),
            }));
            return;
        };
        let s = &mut self.seats[i];
        s.taken = true;
        s.conn = Some(conn);
        s.name = name;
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
            snapshot_hz: self.cfg.snapshot_hz,
            win: proto::WinView::from_sim(r.win),
        })));
        out.send(Downlink::Msg(ServerMsg::Keyframe(
            self.publisher.keyframe(&self.world),
        )));
        self.conns.insert(conn, (out, Some(i as PlayerId)));
        self.update_countdown();
        self.broadcast_lobby();
    }

    fn leave(&mut self, conn: u64) {
        let Some((_, seat)) = self.conns.remove(&conn) else {
            return;
        };
        if let Some(i) = seat {
            let s = &mut self.seats[usize::from(i)];
            s.conn = None;
            // Before the start, a seat someone leaves is free again; once
            // running, it's kept for them to rejoin under the same name.
            if matches!(self.phase, Phase::Lobby { .. }) {
                s.taken = false;
                s.name.clear();
            }
        }
        self.update_countdown();
        self.broadcast_lobby();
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
                .map(|s| SeatView {
                    name: s.name.clone(),
                    ai: s.kind.is_ai(),
                    taken: s.taken,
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
        let mut stop = stop;
        loop {
            tokio::select! {
                _ = &mut stop => break,
                inc = endpoint.accept() => {
                    let Some(inc) = inc else { break };
                    let id = ids.fetch_add(1, Ordering::Relaxed);
                    let tx = inbound.clone();
                    tokio::spawn(async move {
                        let _ = serve(inc, id, tx.clone()).await;
                        let _ = tx.send(Inbound::Gone { conn: id });
                    });
                }
            }
        }
        endpoint.close(0u32.into(), b"server stopped");
        endpoint.wait_idle().await;
    });
}

async fn serve(
    inc: quinn::Incoming,
    id: u64,
    inbound: mpsc::Sender<Inbound>,
) -> Result<(), String> {
    let conn = inc.await.map_err(|e| e.to_string())?;
    let (mut ctl_send, mut ctl_recv) = conn.accept_bi().await.map_err(|e| e.to_string())?;
    let mut de = proto::Deframer::default();
    let hello = tokio::time::timeout(
        Duration::from_secs(5),
        crate::link::read_msg::<ClientMsg>(&mut ctl_recv, &mut de),
    )
    .await
    .map_err(|_| "no hello".to_string())??;
    let ClientMsg::Hello { major, name, .. } = hello else {
        return Err("expected hello".into());
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    inbound
        .send(Inbound::Join {
            conn: id,
            major,
            name,
            out: Outbox::Remote(tx),
        })
        .map_err(|_| "server gone".to_string())?;

    // The first reply (welcome or refusal) goes back on the control stream;
    // everything after it on a stream of its own, and drones as datagrams.
    let writer = {
        let conn = conn.clone();
        async move {
            match rx.recv().await {
                Some(Downlink::Msg(m @ ServerMsg::Welcome(_))) => {
                    ctl_send
                        .write_all(&proto::frame(&m))
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Some(Downlink::Msg(m)) => {
                    ctl_send
                        .write_all(&proto::frame(&m))
                        .await
                        .map_err(|e| e.to_string())?;
                    let _ = ctl_send.finish();
                    let _ = ctl_send.stopped().await;
                    return Err("refused".to_string());
                }
                _ => return Err("server gone".to_string()),
            }
            let mut world = conn.open_uni().await.map_err(|e| e.to_string())?;
            while let Some(d) = rx.recv().await {
                match d {
                    Downlink::Msg(m) => world
                        .write_all(&proto::frame(&m))
                        .await
                        .map_err(|e| e.to_string())?,
                    Downlink::Drones(f) => {
                        let _ = conn.send_datagram(proto::encode(&f).into());
                    }
                }
            }
            Ok::<(), String>(())
        }
    };
    let reader = async move {
        loop {
            let msg = crate::link::read_msg::<ClientMsg>(&mut ctl_recv, &mut de).await?;
            if inbound.send(Inbound::Msg { conn: id, msg }).is_err() {
                return Err::<(), String>("server gone".into());
            }
        }
    };
    tokio::select! {
        r = writer => r,
        r = reader => r,
    }
}
