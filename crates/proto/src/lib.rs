// SPDX-License-Identifier: GPL-3.0-or-later
//! The Nodewright wire protocol (ADRs 0004–0006).
//!
//! - [`ClientMsg`] goes up the control stream: the handshake, then commands.
//! - [`ServerMsg`] comes down a reliable ordered stream: the handshake reply,
//!   lobby updates, a keyframe on join, then a delta per snapshot.
//! - [`DroneFrame`]s come down as datagrams. They're unreliable and each one
//!   supersedes the last.
//!
//! Everything is postcard-encoded. On streams each message is prefixed by its
//! length ([`frame`] / [`Deframer`]).
//!
//! [`Publisher`] turns a running [`sim::World`] into these messages on the
//! server. [`Mirror`] rebuilds what the client needs to draw from them.

use serde::{Deserialize, Serialize};
use sim::{Cell, Command, DroneKind, NodeState, PlayerId, Point, World, cell, pt};

/// The protocol version. It only changes for a change that would reach a
/// released build; until the first release the wire format changes freely
/// under 0.1 (ADR 0006).
pub const PROTOCOL_MAJOR: u16 = 0;
pub const PROTOCOL_MINOR: u16 = 1;
/// ALPN token for QUIC connections. It names the transport, not the protocol
/// version, so a peer on another major still gets through to the handshake
/// and hears why it can't join.
pub const ALPN: &[u8] = b"nodewright/0";
/// Drone frames are split so each datagram stays well under a typical MTU.
pub const DRONES_PER_DATAGRAM: usize = 80;
/// Samples the client keeps per drone: enough to interpolate across a frame
/// that arrives late or not at all.
pub const TRACK_LEN: usize = 4;

/// Proof of a seat: the welcome gives one, and showing it again gets the
/// seat back after a dropped connection (ADR 0007). Random, so it can't be
/// guessed from the seat or the name.
pub type SeatToken = [u8; 16];

// ---------- client to server ----------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello {
        major: u16,
        minor: u16,
        build: String,
        name: String,
        /// Coming back to a seat held under this token; a token the host
        /// doesn't know is refused rather than given a new seat.
        resume: Option<SeatToken>,
    },
    Command(Cmd),
    /// Leaving on purpose (as opposed to a dropped connection).
    Leave,
}

/// A command as it travels: the same intents as [`sim::Command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cmd {
    PlaceNode {
        x: u16,
        y: u16,
    },
    Spawn {
        kind: u8,
        x: u16,
        y: u16,
    },
    /// Set or clear the standing focus point for one drone kind.
    Focus {
        kind: u8,
        at: Option<(u16, u16)>,
    },
}

impl Cmd {
    pub fn to_sim(self) -> Option<Command> {
        Some(match self {
            Cmd::PlaceNode { x, y } => Command::PlaceNode { at: pt(x, y) },
            Cmd::Spawn { kind, x, y } => Command::Spawn {
                kind: kind_from(kind)?,
                at: cell(x, y),
            },
            Cmd::Focus { kind, at } => Command::Focus {
                kind: kind_from(kind)?,
                at: at.map(|(x, y)| pt(x, y)),
            },
        })
    }
    pub fn from_sim(c: Command) -> Cmd {
        match c {
            Command::PlaceNode { at } => Cmd::PlaceNode { x: at.x, y: at.y },
            Command::Spawn { kind, at } => Cmd::Spawn {
                kind: kind_to(kind),
                x: at.x,
                y: at.y,
            },
            Command::Focus { kind, at } => Cmd::Focus {
                kind: kind_to(kind),
                at: at.map(|p| (p.x, p.y)),
            },
        }
    }
}

pub fn kind_to(k: DroneKind) -> u8 {
    match k {
        DroneKind::Rigger => 0,
        DroneKind::Lancer => 1,
        DroneKind::Sapper => 2,
    }
}
pub fn kind_from(k: u8) -> Option<DroneKind> {
    Some(match k {
        0 => DroneKind::Rigger,
        1 => DroneKind::Lancer,
        2 => DroneKind::Sapper,
        _ => return None,
    })
}

// ---------- server to client ----------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerMsg {
    Welcome(Welcome),
    /// The connection is refused or ended, with a reason to show.
    Refused {
        reason: String,
    },
    Lobby(Lobby),
    Keyframe(Structure),
    Delta(Structure),
    /// One of this client's commands was refused by the rules.
    Rejected {
        cmd: Cmd,
        reason: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub major: u16,
    pub minor: u16,
    /// Which seat this client plays.
    pub you: PlayerId,
    pub ruleset_id: String,
    pub ruleset_hash: u64,
    pub w: u16,
    pub h: u16,
    pub tick_hz: u32,
    pub snapshot_hz: u32,
    /// How this match can be won. The rest of the ruleset is the
    /// default one named by `ruleset_id` until rulesets are sent in full.
    pub win: WinView,
    /// Shown again in [`ClientMsg::Hello`] to reconnect to this seat.
    pub token: SeatToken,
}

/// [`sim::WinRules`] on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinView {
    pub dominion_permille: u32,
    pub dominion_hold_ms: u32,
    pub time_limit_ms: u32,
    pub stall_ms: u32,
    pub stall_gain_permille: u32,
    pub sudden_death_ms: u32,
}

impl WinView {
    pub fn from_sim(w: sim::WinRules) -> WinView {
        WinView {
            dominion_permille: w.dominion_permille,
            dominion_hold_ms: w.dominion_hold_ms,
            time_limit_ms: w.time_limit_ms,
            stall_ms: w.stall_ms,
            stall_gain_permille: w.stall_gain_permille,
            sudden_death_ms: w.sudden_death_ms,
        }
    }
    pub fn to_sim(self) -> sim::WinRules {
        sim::WinRules {
            dominion_permille: self.dominion_permille,
            dominion_hold_ms: self.dominion_hold_ms,
            time_limit_ms: self.time_limit_ms,
            stall_ms: self.stall_ms,
            stall_gain_permille: self.stall_gain_permille,
            sudden_death_ms: self.sudden_death_ms,
        }
    }
}

/// The countdowns a match is under, as the ticks they run out at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// Sudden death starts at this tick unless someone is eliminated or
    /// gains ground first.
    pub stall_at: Option<u32>,
    /// Sudden death ends at this tick.
    pub sudden_death_ends: Option<u32>,
    /// The time limit runs out at this tick.
    pub time_limit_at: Option<u32>,
    /// The player closest to a dominion win, and the tick they win at.
    pub dominion: Option<(PlayerId, u32)>,
}

impl Clock {
    pub fn of(world: &World) -> Clock {
        Clock {
            stall_at: world.stall_deadline(),
            sudden_death_ends: world.sudden_death_end(),
            time_limit_at: world.time_limit_end(),
            dominion: world.dominion_deadline(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lobby {
    pub seats: Vec<SeatView>,
    /// Milliseconds until the match starts, once every seat is filled.
    pub starts_in_ms: Option<u32>,
    pub started: bool,
    /// The host has paused the match (its app is in a phone's background,
    /// ADR 0007). No ticks pass and commands are refused until it resumes.
    pub paused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatView {
    pub name: String,
    pub ai: bool,
    pub taken: bool,
    /// The player's connection dropped (or they left) mid-match; the seat
    /// is kept for them to reconnect to.
    pub away: bool,
    /// An AI plays the seat while they're away.
    pub stand_in: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeView {
    pub owner: PlayerId,
    /// 0 unpowered, 1 powered, 2 dark.
    pub state: u8,
    /// Rigger progress towards powering, 0–255.
    pub power: u8,
    /// Sapper progress towards knocking it out, 0–255.
    pub sap: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub id: PlayerId,
    pub alive: bool,
    /// Milli-units.
    pub energy: i64,
    pub integrity: i32,
    pub cells_owned: u32,
    pub shards: u32,
    pub core: (u16, u16),
    /// Standing focus points by drone kind (see [`sim::Command::Focus`]).
    pub focus: [Option<(u16, u16)>; 3],
}

/// What happened, for effects and alerts. Mirrors [`sim::Event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventView {
    Claimed { player: PlayerId, x: u16, y: u16 },
    Released { player: PlayerId, x: u16, y: u16 },
    NodePowered { x: u16, y: u16 },
    NodeDark { x: u16, y: u16 },
    NodeRemoved { x: u16, y: u16 },
    DroneLost { id: u32 },
    ShardAppeared { x: u16, y: u16 },
    ShardCollected { player: PlayerId, x: u16, y: u16 },
    Eliminated { player: PlayerId },
    MatchOver { player: Option<PlayerId>, by: u8 },
    SuddenDeath { ends: u32 },
}

impl EventView {
    pub fn from_sim(e: &sim::Event) -> EventView {
        use sim::Event as E;
        match *e {
            E::Claimed { player, cell: c } => EventView::Claimed {
                player,
                x: c.x,
                y: c.y,
            },
            E::Released { player, cell: c } => EventView::Released {
                player,
                x: c.x,
                y: c.y,
            },
            E::NodePowered { at } => EventView::NodePowered { x: at.x, y: at.y },
            E::NodeDark { at } => EventView::NodeDark { x: at.x, y: at.y },
            E::NodeRemoved { at } => EventView::NodeRemoved { x: at.x, y: at.y },
            E::DroneLost { id } => EventView::DroneLost { id },
            E::ShardAppeared { cell: c } => EventView::ShardAppeared { x: c.x, y: c.y },
            E::ShardCollected { player, cell: c } => EventView::ShardCollected {
                player,
                x: c.x,
                y: c.y,
            },
            E::Eliminated { player } => EventView::Eliminated { player },
            E::MatchOver { player, by } => EventView::MatchOver {
                player,
                by: by as u8,
            },
            E::SuddenDeath { ends } => EventView::SuddenDeath { ends },
        }
    }
}

/// Board structure: a full keyframe or the changes since the previous one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Structure {
    pub tick: u32,
    /// Lattice point index (`y * (w + 1) + x`) and its node, or None if removed.
    pub nodes: Vec<(u32, Option<NodeView>)>,
    /// Cell owners. In a keyframe: run-length `(owner, count)` over all cells.
    /// In a delta: `(cell index, owner)` for changed cells.
    pub cells: Vec<(u32, Option<PlayerId>)>,
    /// Cell indices whose shard flag flipped (in a keyframe: cells with a shard).
    pub shards: Vec<u32>,
    pub players: Vec<PlayerView>,
    pub events: Vec<EventView>,
    /// Winner (None = draw) and how, once the match is over.
    pub result: Option<(Option<PlayerId>, u8)>,
    pub clock: Clock,
}

/// Drone positions at one tick. Big frames are split into `parts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroneFrame {
    pub tick: u32,
    pub part: u16,
    pub parts: u16,
    pub drones: Vec<DroneView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DroneView {
    pub id: u32,
    pub owner: PlayerId,
    pub kind: u8,
    /// Position in sim units ([`sim::geom::UNIT`] per cell), exact: rounding
    /// here shows up as drones speeding up and slowing down.
    pub x: u32,
    pub y: u32,
    /// Health as a fraction of full, 0–255.
    pub hp: u8,
}

// ---------- encoding ----------

#[derive(Debug)]
pub struct DecodeError(pub String);

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_stdvec(msg).expect("protocol types always serialize")
}

pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    postcard::from_bytes(bytes).map_err(|e| DecodeError(e.to_string()))
}

/// A length-prefixed frame for a stream: 4-byte little-endian length, then the message.
pub fn frame<T: Serialize>(msg: &T) -> Vec<u8> {
    let body = encode(msg);
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Largest stream frame we accept (a keyframe of a [`MAX_BOARD`]-square board
/// is far smaller).
pub const MAX_FRAME: usize = 8 << 20;

/// Largest frame a server accepts from a client: a hello or a command is
/// tens of bytes, so a client can't make the host hold megabytes for it.
pub const MAX_CLIENT_FRAME: usize = 4 << 10;

/// The widest and tallest board a match may have. A client refuses a
/// [`Welcome`] for a larger one rather than allocate whatever a host asks.
pub const MAX_BOARD: u16 = 256;

/// The most drones a client tracks; a real match has far fewer.
pub const MAX_DRONES: usize = 1 << 16;

impl Welcome {
    /// Whether this welcome describes a match a client can mirror: a board
    /// of 1 to [`MAX_BOARD`] cells each way, and a tick rate.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_BOARD).contains(&self.w) || !(1..=MAX_BOARD).contains(&self.h) {
            return Err(format!(
                "the host's board ({}×{}) is too large",
                self.w, self.h
            ));
        }
        if self.tick_hz == 0 || self.snapshot_hz == 0 {
            return Err("the host sent no tick rate".into());
        }
        Ok(())
    }
}

/// Splits a byte stream back into frames.
pub struct Deframer {
    buf: Vec<u8>,
    limit: usize,
}

impl Default for Deframer {
    fn default() -> Self {
        Deframer::with_limit(MAX_FRAME)
    }
}

impl Deframer {
    /// A deframer that refuses frames over `limit` bytes.
    pub fn with_limit(limit: usize) -> Deframer {
        Deframer {
            buf: Vec::new(),
            limit: limit.min(MAX_FRAME),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }
    /// The next complete frame body, if one has arrived.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, DecodeError> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_le_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        if len > self.limit {
            return Err(DecodeError(format!("frame of {len} bytes is too large")));
        }
        if self.buf.len() < 4 + len {
            return Ok(None);
        }
        let body = self.buf[4..4 + len].to_vec();
        self.buf.drain(..4 + len);
        Ok(Some(body))
    }
}

// ---------- server side: world -> messages ----------

fn node_view(rules: &sim::Ruleset, n: &sim::world::Node) -> NodeView {
    let frac = |work: u32, ms: u32| {
        (u64::from(work) * 255 / u64::from(rules.ticks(ms).max(1))).min(255) as u8
    };
    NodeView {
        owner: n.owner,
        state: match n.state {
            NodeState::Unpowered => 0,
            NodeState::Powered => 1,
            NodeState::Dark => 2,
        },
        power: frac(n.power_work, rules.power_ms),
        sap: frac(n.sap_work, rules.sap_ms),
    }
}

fn player_views(w: &World) -> Vec<PlayerView> {
    w.players
        .iter()
        .map(|p| PlayerView {
            id: p.id,
            alive: p.alive,
            energy: p.energy,
            integrity: p.integrity,
            cells_owned: p.cells_owned,
            shards: p.shards,
            core: (p.core.x, p.core.y),
            focus: p.focus.map(|f| f.map(|q| (q.x, q.y))),
        })
        .collect()
}

fn coord(v: i32) -> u32 {
    v.max(0).unsigned_abs()
}

/// Builds snapshots on the server. It keeps a copy of what it last sent, so
/// each delta is exactly the change since the previous snapshot.
pub struct Publisher {
    w: u16,
    h: u16,
    nodes: Vec<Option<NodeView>>,
    cells: Vec<Option<PlayerId>>,
    shards: Vec<bool>,
    events: Vec<EventView>,
    result_sent: bool,
}

impl Publisher {
    pub fn new(world: &World) -> Publisher {
        let n_pts = (usize::from(world.w) + 1) * (usize::from(world.h) + 1);
        let n_cells = usize::from(world.w) * usize::from(world.h);
        Publisher {
            w: world.w,
            h: world.h,
            nodes: vec![None; n_pts],
            cells: vec![None; n_cells],
            shards: vec![false; n_cells],
            events: Vec::new(),
            result_sent: false,
        }
    }

    /// Call after every tick: events are gathered until the next snapshot.
    pub fn collect_events(&mut self, world: &World) {
        self.events
            .extend(world.events.iter().map(EventView::from_sim));
    }

    /// The changes since the last call (the first call returns everything
    /// that differs from an empty board).
    pub fn delta(&mut self, world: &World) -> Structure {
        let mut s = Structure {
            tick: world.tick,
            players: player_views(world),
            clock: Clock::of(world),
            ..Structure::default()
        };
        let wp = u32::from(self.w) + 1;
        for y in 0..=self.h {
            for x in 0..=self.w {
                let i = (u32::from(y) * wp + u32::from(x)) as usize;
                let now = world.node(pt(x, y)).map(|n| node_view(&world.rules, n));
                if now != self.nodes[i] {
                    self.nodes[i] = now;
                    s.nodes.push((i as u32, now));
                }
            }
        }
        for y in 0..self.h {
            for x in 0..self.w {
                let i = usize::from(y) * usize::from(self.w) + usize::from(x);
                let c = cell(x, y);
                let owner = world.owner(c);
                if owner != self.cells[i] {
                    self.cells[i] = owner;
                    s.cells.push((i as u32, owner));
                }
                let shard = world.shard_at(c);
                if shard != self.shards[i] {
                    self.shards[i] = shard;
                    s.shards.push(i as u32);
                }
            }
        }
        s.events = std::mem::take(&mut self.events);
        if let Some((p, by)) = world.result
            && !self.result_sent
        {
            s.result = Some((p, by as u8));
            self.result_sent = true;
        }
        s
    }

    /// A full keyframe of what was last published (for a client joining now).
    /// Call it right after [`delta`](Self::delta) so it matches what others have.
    pub fn keyframe(&self, world: &World) -> Structure {
        let mut s = Structure {
            tick: world.tick,
            players: player_views(world),
            clock: Clock::of(world),
            ..Structure::default()
        };
        for (i, n) in self.nodes.iter().enumerate() {
            if n.is_some() {
                s.nodes.push((i as u32, *n));
            }
        }
        let mut run: Option<(Option<PlayerId>, u32)> = None;
        for &c in &self.cells {
            match run.as_mut() {
                Some((o, k)) if *o == c => *k += 1,
                _ => {
                    if let Some((o, k)) = run.take() {
                        s.cells.push((k, o));
                    }
                    run = Some((c, 1));
                }
            }
        }
        if let Some((o, k)) = run {
            s.cells.push((k, o));
        }
        s.shards = (0..self.shards.len() as u32)
            .filter(|&i| self.shards[i as usize])
            .collect();
        s.result = world.result.map(|(p, by)| (p, by as u8));
        s
    }

    /// Drone positions for the datagram channel, split into parts.
    pub fn drone_frames(world: &World) -> Vec<DroneFrame> {
        let views: Vec<DroneView> = world
            .drones
            .iter()
            .map(|d| {
                let max = world.rules.spec(d.kind).hp.max(1);
                DroneView {
                    id: d.id,
                    owner: d.owner,
                    kind: kind_to(d.kind),
                    x: coord(d.pos.x),
                    y: coord(d.pos.y),
                    hp: (i64::from(d.hp.max(0)) * 255 / i64::from(max)).min(255) as u8,
                }
            })
            .collect();
        let chunks: Vec<&[DroneView]> = if views.is_empty() {
            vec![&[][..]]
        } else {
            views.chunks(DRONES_PER_DATAGRAM).collect()
        };
        let parts = chunks.len() as u16;
        chunks
            .into_iter()
            .enumerate()
            .map(|(k, c)| DroneFrame {
                tick: world.tick,
                part: k as u16,
                parts,
                drones: c.to_vec(),
            })
            .collect()
    }
}

// ---------- client side: messages -> what to draw ----------

/// One drone as the client knows it: its last few samples, for interpolation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DroneTrack {
    pub owner: PlayerId,
    pub kind: u8,
    pub hp: u8,
    /// (tick, x, y) in sim units, oldest first; the first `len` are used.
    samples: [(u32, u32, u32); TRACK_LEN],
    len: u8,
}

impl DroneTrack {
    pub fn new(owner: PlayerId, kind: u8, hp: u8, sample: (u32, u32, u32)) -> DroneTrack {
        DroneTrack {
            owner,
            kind,
            hp,
            samples: [sample; TRACK_LEN],
            len: 1,
        }
    }

    /// The samples held, oldest first.
    pub fn samples(&self) -> &[(u32, u32, u32)] {
        &self.samples[..usize::from(self.len)]
    }

    pub fn latest(&self) -> (u32, u32, u32) {
        self.samples[usize::from(self.len) - 1]
    }

    /// Add a sample newer than any held, dropping the oldest when full.
    pub fn push(&mut self, sample: (u32, u32, u32)) {
        debug_assert!(sample.0 > self.latest().0);
        if usize::from(self.len) == TRACK_LEN {
            self.samples.rotate_left(1);
            self.samples[TRACK_LEN - 1] = sample;
        } else {
            self.samples[usize::from(self.len)] = sample;
            self.len += 1;
        }
    }

    /// Position in cells at fractional `tick`: interpolated between the
    /// samples either side of it. Before the oldest sample it holds there.
    /// Past the newest (its frame is late) it carries on along the last
    /// step, for no longer than that step took, then holds.
    pub fn pos(&self, tick: f64) -> (f64, f64) {
        #![allow(clippy::float_arithmetic)]
        let s = self.samples();
        let unit = f64::from(sim::geom::UNIT);
        let at = |(_, x, y): (u32, u32, u32)| (f64::from(x) / unit, f64::from(y) / unit);
        let lerp = |a: (u32, u32, u32), b: (u32, u32, u32), t: f64| {
            let k = (t - f64::from(a.0)) / f64::from(b.0 - a.0);
            let ((x0, y0), (x1, y1)) = (at(a), at(b));
            (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k)
        };
        let (first, last) = (s[0], s[s.len() - 1]);
        if s.len() == 1 || tick <= f64::from(first.0) {
            return at(first);
        }
        if tick >= f64::from(last.0) {
            let prev = s[s.len() - 2];
            let reach = f64::from(last.0 - prev.0).min(EXTRAPOLATE_TICKS);
            return lerp(prev, last, tick.min(f64::from(last.0) + reach));
        }
        let i = s
            .iter()
            .position(|p| f64::from(p.0) > tick)
            .unwrap_or(s.len() - 1);
        lerp(s[i - 1], s[i], tick)
    }
}

/// The furthest [`DroneTrack::pos`] guesses past the newest sample, in ticks.
const EXTRAPOLATE_TICKS: f64 = 6.0;

/// The client's copy of the match: enough to draw it and to preview moves.
#[derive(Clone, Debug)]
pub struct Mirror {
    pub w: u16,
    pub h: u16,
    /// Tick of the latest structure applied.
    pub tick: u32,
    pub nodes: Vec<Option<NodeView>>,
    pub cells: Vec<Option<PlayerId>>,
    pub shards: Vec<bool>,
    pub players: Vec<PlayerView>,
    pub drones: std::collections::BTreeMap<u32, DroneTrack>,
    /// Tick of the latest drone frame.
    pub drone_tick: u32,
    pub result: Option<(Option<PlayerId>, u8)>,
    pub clock: Clock,
    /// Events received since the caller last drained them.
    pub events: Vec<EventView>,
    pending: Vec<DroneFrame>,
}

impl Mirror {
    pub fn new(w: u16, h: u16) -> Mirror {
        let n_pts = (usize::from(w) + 1) * (usize::from(h) + 1);
        let n_cells = usize::from(w) * usize::from(h);
        Mirror {
            w,
            h,
            tick: 0,
            nodes: vec![None; n_pts],
            cells: vec![None; n_cells],
            shards: vec![false; n_cells],
            players: Vec::new(),
            drones: Default::default(),
            drone_tick: 0,
            result: None,
            clock: Clock::default(),
            events: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub fn point_index(&self, x: u16, y: u16) -> usize {
        usize::from(y) * (usize::from(self.w) + 1) + usize::from(x)
    }
    pub fn cell_index(&self, x: u16, y: u16) -> usize {
        usize::from(y) * usize::from(self.w) + usize::from(x)
    }
    pub fn node(&self, x: u16, y: u16) -> Option<NodeView> {
        self.nodes.get(self.point_index(x, y)).copied().flatten()
    }
    pub fn owner(&self, x: u16, y: u16) -> Option<PlayerId> {
        self.cells.get(self.cell_index(x, y)).copied().flatten()
    }

    pub fn apply_keyframe(&mut self, s: &Structure) {
        self.nodes.iter_mut().for_each(|n| *n = None);
        for &(i, n) in &s.nodes {
            if let Some(slot) = self.nodes.get_mut(i as usize) {
                *slot = n;
            }
        }
        // Runs past the end of the board (from a bad host) stop there.
        let mut k = 0usize;
        for &(run, owner) in &s.cells {
            let end = k.saturating_add(run as usize).min(self.cells.len());
            self.cells[k..end].fill(owner);
            k = end;
        }
        self.shards.iter_mut().for_each(|b| *b = false);
        for &i in &s.shards {
            if let Some(b) = self.shards.get_mut(i as usize) {
                *b = true;
            }
        }
        self.finish(s);
    }

    pub fn apply_delta(&mut self, s: &Structure) {
        for &(i, n) in &s.nodes {
            if let Some(slot) = self.nodes.get_mut(i as usize) {
                *slot = n;
            }
        }
        for &(i, owner) in &s.cells {
            if let Some(c) = self.cells.get_mut(i as usize) {
                *c = owner;
            }
        }
        for &i in &s.shards {
            if let Some(b) = self.shards.get_mut(i as usize) {
                *b = !*b;
            }
        }
        self.finish(s);
    }

    fn finish(&mut self, s: &Structure) {
        self.tick = s.tick;
        self.players = s.players.clone();
        self.clock = s.clock;
        self.events.extend_from_slice(&s.events);
        if s.result.is_some() {
            self.result = s.result;
        }
    }

    /// Apply one datagram. Positions update as parts arrive; drones missing
    /// from a *complete* newer frame are dropped.
    pub fn apply_drones(&mut self, f: DroneFrame) {
        if f.tick < self.drone_tick {
            return; // stale datagram
        }
        for d in &f.drones {
            let sample = (f.tick, d.x, d.y);
            let room = self.drones.len() < MAX_DRONES;
            match self.drones.get_mut(&d.id) {
                Some(t) => {
                    if t.latest().0 < f.tick {
                        t.push(sample);
                    }
                    t.hp = d.hp;
                }
                None if room => {
                    self.drones
                        .insert(d.id, DroneTrack::new(d.owner, d.kind, d.hp, sample));
                }
                None => {}
            }
        }
        self.drone_tick = f.tick;
        self.pending.retain(|p| p.tick == f.tick);
        if self.pending.len() >= usize::from(f.parts) {
            self.pending.clear(); // more parts than the frame has: start again
        }
        let parts = f.parts;
        self.pending.push(f);
        let have = self.pending.len();
        if have == usize::from(parts) {
            let alive: std::collections::BTreeSet<u32> = self
                .pending
                .iter()
                .flat_map(|p| p.drones.iter().map(|d| d.id))
                .collect();
            self.drones.retain(|id, _| alive.contains(id));
            self.pending.clear();
        }
    }

    /// A `sim::World` holding this mirror's nodes, claims, energy and drones
    /// (each at its cell centre), for local previews ("would placing here
    /// close a loop?") and client-side bots.
    ///
    /// None if the host's players don't make a world: none, ids that aren't
    /// 0 to n-1 in order, or a core off the board.
    pub fn preview_world(&self, rules: sim::Ruleset) -> Option<World> {
        let n = self.players.len();
        let fits = self
            .players
            .iter()
            .enumerate()
            .all(|(i, p)| usize::from(p.id) == i && p.core.0 < self.w && p.core.1 < self.h);
        if n == 0 || !fits {
            return None;
        }
        // Owners the world has no player for count as nobody's.
        let known = |o: PlayerId| usize::from(o) < n;
        let cores: Vec<Cell> = self
            .players
            .iter()
            .map(|p| cell(p.core.0, p.core.1))
            .collect();
        let mut w = World::new(rules, self.w, self.h, 0, &cores);
        w.clear_board();
        for y in 0..=self.h {
            for x in 0..=self.w {
                if let Some(n) = self.node(x, y).filter(|n| known(n.owner)) {
                    let st = match n.state {
                        1 => NodeState::Powered,
                        2 => NodeState::Dark,
                        _ => NodeState::Unpowered,
                    };
                    w.force_node(pt(x, y), n.owner, st);
                }
            }
        }
        for y in 0..self.h {
            for x in 0..self.w {
                w.force_owner(cell(x, y), self.owner(x, y).filter(|&o| known(o)));
            }
        }
        for (wp, p) in w.players.iter_mut().zip(&self.players) {
            wp.energy = p.energy;
            wp.alive = p.alive;
        }
        let cell_of = |v: u32, n: u16| {
            u16::try_from(v / sim::geom::UNIT.unsigned_abs())
                .unwrap_or(u16::MAX)
                .min(n.saturating_sub(1))
        };
        for t in self.drones.values() {
            if let Some(kind) = kind_from(t.kind)
                && known(t.owner)
            {
                let (_, x, y) = t.latest();
                let c = cell(cell_of(x, self.w), cell_of(y, self.h));
                w.force_drone(t.owner, kind, c);
            }
        }
        Some(w)
    }
}

/// The point index used in [`Structure::nodes`] for a board of width `w`.
pub fn point_index(w: u16, p: Point) -> u32 {
    u32::from(p.y) * (u32::from(w) + 1) + u32::from(p.x)
}
