// SPDX-License-Identifier: GPL-3.0-or-later
//! Match state and the fixed-tick update.
//!
//! The tick runs in a fixed order:
//! 1. commands, players in the tick's rotating turn order ([`World::turn_order`]);
//! 2. drones (in spawn order);
//! 3. dark-node timers;
//! 4. claims for players whose walls changed, in turn order, plus a second
//!    pass if a release left neutral cells inside someone's walls;
//! 5. core integrity and elimination;
//! 6. income;
//! 7. the match result (last standing, dominion, time limit, stalemate and
//!    sudden death).

use std::collections::VecDeque;

use crate::geom::{Cell, PlayerId, Point, Pos, UNIT, cell, pt};
use crate::hash::Fnv64;
use crate::rng::Pcg32;
use crate::ruleset::{DroneKind, Ruleset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Unpowered,
    Powered,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub owner: PlayerId,
    pub state: NodeState,
    /// Rigger work done towards powering (or restoring) it.
    pub power_work: u32,
    /// Sapper work done towards knocking it out.
    pub sap_work: u32,
    /// Ticks spent dark.
    pub dark_for: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub id: PlayerId,
    pub energy: i64,
    /// Top-left cell of the core claim.
    pub core: Cell,
    pub integrity: i32,
    pub alive: bool,
    pub cells_owned: u32,
    /// Shards collected by claiming the cells they lay on.
    pub shards: u32,
    /// Standing orders: a focus point per drone kind ([`DroneKind::index`]).
    /// Riggers mend and sappers drain the nodes nearest it first; lancers
    /// guard it. `None` leaves drones to pick the nearest work themselves.
    pub focus: [Option<Point>; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Node(Point),
    Drone(u32),
    /// A lancer's guard post: wait here.
    Post(Cell),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drone {
    pub id: u32,
    pub owner: PlayerId,
    pub kind: DroneKind,
    pub pos: Pos,
    pub hp: i32,
    pub target: Option<Target>,
    /// Cells still to walk through, last element first.
    pub path: Vec<Cell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    PlaceNode {
        at: Point,
    },
    Spawn {
        kind: DroneKind,
        at: Cell,
    },
    /// Set (or with `None` clear) the standing focus point for every drone
    /// of `kind`, now and later.
    Focus {
        kind: DroneKind,
        at: Option<Point>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    NotAlive,
    OutOfBoard,
    Occupied,
    NotAdjacent,
    InsideRivalClaim,
    NotOwnCell,
    CantAfford,
    MatchOver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Claimed {
        player: PlayerId,
        cell: Cell,
    },
    Released {
        player: PlayerId,
        cell: Cell,
    },
    NodePowered {
        at: Point,
    },
    NodeDark {
        at: Point,
    },
    NodeRemoved {
        at: Point,
    },
    DroneLost {
        id: u32,
    },
    ShardAppeared {
        cell: Cell,
    },
    ShardCollected {
        player: PlayerId,
        cell: Cell,
    },
    Eliminated {
        player: PlayerId,
    },
    /// Nobody has been eliminated or gained ground for `stall_ms`: sudden
    /// death runs until tick `ends`, then the largest share wins.
    SuddenDeath {
        ends: u32,
    },
    /// The match is over. `player` is None for a draw (everyone fell at once).
    MatchOver {
        player: Option<PlayerId>,
        by: WinBy,
    },
}

/// How a match was won.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinBy {
    LastStanding,
    Dominion,
    Time,
    /// Largest share when sudden death ran out.
    SuddenDeath,
}

#[derive(Clone, Debug)]
pub struct World {
    pub rules: Ruleset,
    pub w: u16,
    pub h: u16,
    pub tick: u32,
    pub rng: Pcg32,
    nodes: Vec<Option<Node>>,
    cells: Vec<Option<PlayerId>>,
    shards: Vec<bool>,
    pub players: Vec<Player>,
    pub drones: Vec<Drone>,
    next_drone: u32,
    /// Per-match salt for tie-breaks, so no drone id has the same luck in every match.
    salt: u64,
    dirty: Vec<bool>,
    /// Ticks each player has held the dominion share without a break.
    dominion_for: Vec<u32>,
    /// Each player's best share so far, in steps of `stall_gain_permille`.
    best_share: Vec<u32>,
    /// The last tick anyone was eliminated or gained ground.
    progress_at: u32,
    /// The tick sudden death ends, once it has started.
    sudden_death_until: Option<u32>,
    /// Set once the match is over; `step` does nothing after that.
    pub result: Option<(Option<PlayerId>, WinBy)>,
    pub events: Vec<Event>,
}

impl World {
    /// A new match. `cores` gives each player's core position (top-left cell).
    pub fn new(rules: Ruleset, w: u16, h: u16, seed: u64, cores: &[Cell]) -> World {
        let n = cores.len();
        let mut world = World {
            w,
            h,
            tick: 0,
            rng: Pcg32::new(seed, 0x5eed),
            salt: Pcg32::new(seed, 0x7a11).next_u32().into(),
            nodes: vec![None; (usize::from(w) + 1) * (usize::from(h) + 1)],
            cells: vec![None; usize::from(w) * usize::from(h)],
            shards: vec![false; usize::from(w) * usize::from(h)],
            players: Vec::with_capacity(n),
            drones: Vec::new(),
            next_drone: 1,
            dirty: vec![false; n],
            dominion_for: vec![0; n],
            best_share: vec![0; n],
            progress_at: 0,
            sudden_death_until: None,
            result: None,
            events: Vec::new(),
            rules,
        };
        let cs = world.rules.core_size;
        for (i, &c) in cores.iter().enumerate() {
            let id = i as PlayerId;
            world.players.push(Player {
                id,
                energy: world.rules.start_energy,
                core: c,
                integrity: world.rules.ticks(world.rules.core_integrity_ms) as i32,
                alive: true,
                cells_owned: 0,
                shards: 0,
                focus: [None; 3],
            });
            for p in ring(c, cs) {
                world.put_node(p, id, NodeState::Powered);
            }
            world.dirty[i] = true;
        }
        world.update_claims();
        // Starting ground isn't a gain.
        for i in 0..n {
            world.best_share[i] = world.share_permille(i as PlayerId);
        }
        for _ in 0..world.rules.shards_at_start {
            world.spawn_shard();
        }
        world.events.clear();
        world
    }

    /// Put a shard on a random neutral cell without one (if any).
    fn spawn_shard(&mut self) {
        let free: Vec<usize> = (0..self.cells.len())
            .filter(|&i| self.cells[i].is_none() && !self.shards[i])
            .collect();
        if free.is_empty() {
            return;
        }
        let i = free[self.rng.below(free.len() as u32) as usize];
        self.shards[i] = true;
        let w = usize::from(self.w);
        self.events.push(Event::ShardAppeared {
            cell: cell((i % w) as u16, (i / w) as u16),
        });
    }

    pub fn shard_at(&self, c: Cell) -> bool {
        self.cell_in(c) && self.shards[self.cidx(c)]
    }

    /// Add a drone directly, bypassing cost and placement. For tests, tools
    /// and rebuilding a client's preview world.
    #[doc(hidden)]
    pub fn force_drone(&mut self, owner: PlayerId, kind: DroneKind, at: Cell) -> u32 {
        let id = self.next_drone;
        self.next_drone += 1;
        let hp = self.rules.spec(kind).hp;
        self.drones.push(Drone {
            id,
            owner,
            kind,
            pos: at.centre(),
            hp,
            target: None,
            path: Vec::new(),
        });
        id
    }

    /// Empty the board: no nodes, claims, shards or drones (players stay).
    /// With [`force_node`](Self::force_node) and [`force_owner`](Self::force_owner)
    /// this rebuilds a world from a client's mirror, for local previews.
    pub fn clear_board(&mut self) {
        self.nodes.iter_mut().for_each(|n| *n = None);
        self.cells.iter_mut().for_each(|c| *c = None);
        self.shards.iter_mut().for_each(|s| *s = false);
        self.drones.clear();
        self.dirty.iter_mut().for_each(|d| *d = false);
        for p in &mut self.players {
            p.cells_owned = 0;
        }
    }

    /// Set a cell's owner directly, keeping the owned-cell counts right.
    pub fn force_owner(&mut self, c: Cell, owner: Option<PlayerId>) {
        let i = self.cidx(c);
        if let Some(o) = self.cells[i] {
            self.players[usize::from(o)].cells_owned -= 1;
        }
        if let Some(o) = owner {
            self.players[usize::from(o)].cells_owned += 1;
        }
        self.cells[i] = owner;
    }

    /// Put a shard on a cell directly. For tests and tools only.
    #[doc(hidden)]
    pub fn force_shard(&mut self, c: Cell) {
        let i = self.cidx(c);
        self.shards[i] = true;
    }

    // ---------- queries ----------

    fn pidx(&self, p: Point) -> usize {
        usize::from(p.y) * (usize::from(self.w) + 1) + usize::from(p.x)
    }
    fn cell_at(&self, i: usize) -> Cell {
        let w = usize::from(self.w);
        cell((i % w) as u16, (i / w) as u16)
    }

    fn cidx(&self, c: Cell) -> usize {
        usize::from(c.y) * usize::from(self.w) + usize::from(c.x)
    }
    pub fn point_in(&self, p: Point) -> bool {
        p.x <= self.w && p.y <= self.h
    }
    pub fn cell_in(&self, c: Cell) -> bool {
        c.x < self.w && c.y < self.h
    }
    pub fn node(&self, p: Point) -> Option<&Node> {
        if self.point_in(p) {
            self.nodes[self.pidx(p)].as_ref()
        } else {
            None
        }
    }
    pub fn owner(&self, c: Cell) -> Option<PlayerId> {
        if self.cell_in(c) {
            self.cells[self.cidx(c)]
        } else {
            None
        }
    }
    pub fn nodes(&self) -> impl Iterator<Item = (Point, &Node)> {
        let w1 = self.w + 1;
        self.nodes
            .iter()
            .enumerate()
            .filter_map(move |(i, s)| s.as_ref().map(|s| (pt(i as u16 % w1, i as u16 / w1), s)))
    }
    fn powered_by(&self, p: Point, who: PlayerId) -> bool {
        matches!(self.node(p), Some(s) if s.owner == who && s.state == NodeState::Powered)
    }
    /// The four orthogonal lattice neighbours of `p` that are on the board.
    pub fn neighbours(&self, p: Point) -> impl Iterator<Item = Point> + '_ {
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
            .into_iter()
            .filter(move |&(a, b)| {
                a >= 0 && b >= 0 && a <= i32::from(self.w) && b <= i32::from(self.h)
            })
            .map(|(a, b)| pt(a as u16, b as u16))
    }
    pub fn share_permille(&self, who: PlayerId) -> u32 {
        let total = u32::from(self.w) * u32::from(self.h);
        self.players[usize::from(who)].cells_owned * 1000 / total.max(1)
    }
    pub fn alive_players(&self) -> Vec<PlayerId> {
        self.players
            .iter()
            .filter(|p| p.alive)
            .map(|p| p.id)
            .collect()
    }

    // ---------- commands ----------

    /// Check a command without applying it.
    pub fn check(&self, who: PlayerId, cmd: Command) -> Result<(), Reject> {
        let pl = self.players.get(usize::from(who)).ok_or(Reject::NotAlive)?;
        if !pl.alive {
            return Err(Reject::NotAlive);
        }
        match cmd {
            Command::PlaceNode { at } => {
                if !self.point_in(at) {
                    return Err(Reject::OutOfBoard);
                }
                if self.node(at).is_some() {
                    return Err(Reject::Occupied);
                }
                if !self
                    .neighbours(at)
                    .any(|n| matches!(self.node(n), Some(s) if s.owner == who))
                {
                    return Err(Reject::NotAdjacent);
                }
                // A point strictly inside a rival's claim can't take a node.
                let around: Vec<Option<PlayerId>> =
                    self.cells_around(at).map(|c| self.owner(c)).collect();
                if !around.is_empty() && around.iter().all(|o| matches!(o, Some(q) if *q != who)) {
                    return Err(Reject::InsideRivalClaim);
                }
                if pl.energy < self.rules.node_cost {
                    return Err(Reject::CantAfford);
                }
                Ok(())
            }
            Command::Spawn { kind, at } => {
                if !self.cell_in(at) {
                    return Err(Reject::OutOfBoard);
                }
                if self.owner(at) != Some(who) {
                    return Err(Reject::NotOwnCell);
                }
                if pl.energy < self.rules.spec(kind).cost {
                    return Err(Reject::CantAfford);
                }
                Ok(())
            }
            Command::Focus { at, .. } => {
                if at.is_some_and(|p| !self.point_in(p)) {
                    return Err(Reject::OutOfBoard);
                }
                Ok(())
            }
        }
    }

    fn cells_around(&self, p: Point) -> impl Iterator<Item = Cell> + '_ {
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)]
            .into_iter()
            .filter(move |&(a, b)| {
                a >= 0 && b >= 0 && a < i32::from(self.w) && b < i32::from(self.h)
            })
            .map(|(a, b)| cell(a as u16, b as u16))
    }

    pub fn apply(&mut self, who: PlayerId, cmd: Command) -> Result<(), Reject> {
        self.check(who, cmd)?;
        match cmd {
            Command::PlaceNode { at } => {
                self.players[usize::from(who)].energy -= self.rules.node_cost;
                self.put_node(at, who, NodeState::Unpowered);
            }
            Command::Spawn { kind, at } => {
                let spec = self.rules.spec(kind).clone();
                self.players[usize::from(who)].energy -= spec.cost;
                let id = self.next_drone;
                self.next_drone += 1;
                self.drones.push(Drone {
                    id,
                    owner: who,
                    kind,
                    pos: at.centre(),
                    hp: spec.hp,
                    target: None,
                    path: Vec::new(),
                });
            }
            Command::Focus { kind, at } => {
                self.players[usize::from(who)].focus[kind.index()] = at;
                // Everyone of that kind picks work again under the new order.
                for d in &mut self.drones {
                    if d.owner == who && d.kind == kind {
                        d.target = None;
                        d.path.clear();
                    }
                }
            }
        }
        Ok(())
    }

    /// Set a node directly, bypassing the rules. For tests and tools only.
    #[doc(hidden)]
    pub fn force_node(&mut self, p: Point, owner: PlayerId, state: NodeState) {
        self.put_node(p, owner, state);
        self.dirty[usize::from(owner)] = true;
    }

    fn put_node(&mut self, p: Point, owner: PlayerId, state: NodeState) {
        let i = self.pidx(p);
        self.nodes[i] = Some(Node {
            owner,
            state,
            power_work: 0,
            sap_work: 0,
            dark_for: 0,
        });
    }

    // ---------- tick ----------

    /// The order players act in this tick: it starts one player later every
    /// tick, so no player id wins every simultaneous conflict (two nodes
    /// placed on the same point, two loops closed in the same tick).
    pub fn turn_order(&self) -> impl Iterator<Item = PlayerId> + use<> {
        let n = self.players.len();
        let first = if n == 0 { 0 } else { self.tick as usize % n };
        (0..n).map(move |k| ((first + k) % n) as PlayerId)
    }

    /// Advance one tick, applying `cmds` first: players in this tick's
    /// [`turn_order`](Self::turn_order), each player's commands in the order
    /// given. Returns the rejected commands.
    pub fn step(&mut self, cmds: &[(PlayerId, Command)]) -> Vec<(PlayerId, Command, Reject)> {
        self.events.clear();
        if self.result.is_some() {
            return cmds
                .iter()
                .map(|&(who, c)| (who, c, Reject::MatchOver))
                .collect();
        }
        let n = self.players.len();
        let rank: Vec<usize> = {
            let mut r = vec![0; n];
            for (k, p) in self.turn_order().enumerate() {
                r[usize::from(p)] = k;
            }
            r
        };
        let mut order: Vec<usize> = (0..cmds.len()).collect();
        order.sort_by_key(|&i| rank.get(usize::from(cmds[i].0)).copied().unwrap_or(n)); // stable
        let mut rejected = Vec::new();
        for i in order {
            let (who, c) = cmds[i];
            if let Err(r) = self.apply(who, c) {
                rejected.push((who, c, r));
            }
        }
        self.update_drones();
        self.update_dark();
        self.update_claims();
        self.update_cores();
        self.update_income();
        let every = self.rules.ticks(self.rules.shard_every_ms);
        if every > 0 && self.tick % every == every - 1 {
            self.spawn_shard();
        }
        self.tick += 1;
        self.update_result();
        rejected
    }

    /// The winner, once the match is over (None while it runs or on a draw).
    pub fn winner(&self) -> Option<PlayerId> {
        self.result.and_then(|r| r.0)
    }

    fn update_result(&mut self) {
        let alive = self.alive_players();
        let over = if alive.len() <= 1 {
            Some((alive.first().copied(), WinBy::LastStanding))
        } else {
            let dominion = self.dominion_winner(&alive).map(|p| (p, WinBy::Dominion));
            let time = self
                .time_limit_end()
                .filter(|&end| self.tick >= end)
                .and_then(|_| self.share_leader(&alive))
                .map(|p| (p, WinBy::Time));
            let sudden = self
                .sudden_death_winner(&alive)
                .map(|p| (p, WinBy::SuddenDeath));
            dominion.or(time).or(sudden).map(|(p, by)| (Some(p), by))
        };
        if let Some((player, by)) = over {
            self.result = Some((player, by));
            self.events.push(Event::MatchOver { player, by });
        }
    }

    /// Tracks stalemates; once sudden death has run out, the share leader.
    fn sudden_death_winner(&mut self, alive: &[PlayerId]) -> Option<PlayerId> {
        let win = self.rules.win;
        if let Some(end) = self.sudden_death_until {
            return if self.tick >= end {
                self.share_leader(alive)
            } else {
                None
            };
        }
        if win.stall_ms == 0 {
            return None;
        }
        let step = win.stall_gain_permille.max(1);
        for &p in alive {
            let s = self.share_permille(p);
            let best = &mut self.best_share[usize::from(p)];
            if s >= *best + step {
                *best = s;
                self.progress_at = self.tick;
            }
        }
        if self.tick >= self.progress_at + self.rules.ticks(win.stall_ms) {
            let ends = self.tick + self.rules.ticks(win.sudden_death_ms);
            self.sudden_death_until = Some(ends);
            self.events.push(Event::SuddenDeath { ends });
        }
        None
    }

    /// The tick a stalemate would start sudden death, while one still can.
    pub fn stall_deadline(&self) -> Option<u32> {
        let ms = self.rules.win.stall_ms;
        (ms > 0 && self.sudden_death_until.is_none() && self.result.is_none())
            .then(|| self.progress_at + self.rules.ticks(ms))
    }

    /// The tick sudden death ends, once it has started.
    pub fn sudden_death_end(&self) -> Option<u32> {
        self.sudden_death_until
    }

    /// The tick the time limit runs out, if there is one.
    pub fn time_limit_end(&self) -> Option<u32> {
        let ms = self.rules.win.time_limit_ms;
        (ms > 0).then(|| self.rules.ticks(ms))
    }

    /// The player closest to a dominion win, and the tick they win at if
    /// they keep their share.
    pub fn dominion_deadline(&self) -> Option<(PlayerId, u32)> {
        let hold = self.rules.ticks(self.rules.win.dominion_hold_ms).max(1);
        let (i, &held) = self
            .dominion_for
            .iter()
            .enumerate()
            .filter(|&(i, &t)| t > 0 && self.players[i].alive)
            .max_by_key(|&(i, &t)| (t, std::cmp::Reverse(i)))?;
        Some((i as PlayerId, self.tick + hold.saturating_sub(held)))
    }

    fn dominion_winner(&mut self, alive: &[PlayerId]) -> Option<PlayerId> {
        let need = self.rules.win.dominion_permille;
        if need == 0 {
            return None;
        }
        let hold = self.rules.ticks(self.rules.win.dominion_hold_ms).max(1);
        let mut done = Vec::new();
        for &p in alive {
            let i = usize::from(p);
            if self.share_permille(p) >= need {
                self.dominion_for[i] += 1;
                if self.dominion_for[i] >= hold {
                    done.push(p);
                }
            } else {
                self.dominion_for[i] = 0;
            }
        }
        // Several reaching the hold together: the larger share wins; an exact tie plays on.
        self.share_leader(&done)
    }

    /// The player with the strictly largest share, if there is one.
    fn share_leader(&self, alive: &[PlayerId]) -> Option<PlayerId> {
        let mut best: Option<(u32, PlayerId)> = None;
        let mut tie = false;
        for &p in alive {
            let s = self.share_permille(p);
            match best {
                Some((b, _)) if s == b => tie = true,
                Some((b, _)) if s < b => {}
                _ => {
                    best = Some((s, p));
                    tie = false;
                }
            }
        }
        if tie { None } else { best.map(|b| b.1) }
    }

    fn update_drones(&mut self) {
        let n = self.drones.len();
        for i in 0..n {
            if self.drones[i].hp <= 0 {
                continue;
            }
            // Lancers chase moving targets, so they re-plan every 10 ticks.
            let d = &self.drones[i];
            let every = self.rules.ticks(self.rules.lancer_replan_ms).max(1);
            let replan = d.kind == DroneKind::Lancer && (self.tick + d.id).is_multiple_of(every);
            if replan || !self.target_valid(d) {
                let (t, path) = self
                    .plan(d)
                    .map_or((None, Vec::new()), |(t, p)| (Some(t), p));
                self.drones[i].target = t;
                self.drones[i].path = path;
            }
            let d = self.drones[i].clone();
            let Some(t) = d.target else { continue };
            let spec = self.rules.spec(d.kind).clone();
            let goal = match t {
                Target::Node(p) => p.pos(),
                Target::Post(c) => c.centre(),
                Target::Drone(id) => self
                    .drones
                    .iter()
                    .find(|o| o.id == id)
                    .map_or(d.pos, |o| o.pos),
            };
            // Work is done from reach; a post is stood on.
            let reach = match t {
                Target::Post(_) => 0,
                _ => i64::from(spec.reach),
            };
            if d.pos.dist2(goal) <= reach * reach {
                match (d.kind, t) {
                    (DroneKind::Rigger, Target::Node(p)) => self.work_power(p),
                    (DroneKind::Sapper, Target::Node(p)) => self.work_sap(p),
                    (DroneKind::Lancer, Target::Drone(id)) => {
                        if let Some(o) = self.drones.iter_mut().find(|o| o.id == id) {
                            o.hp -= self.rules.per_tick(i64::from(spec.damage), self.tick) as i32;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            // Walk cell centre to cell centre; in the last cell, close in on the
            // target. A node is approached to half reach from inside the cell, so
            // the drone never stands on the lattice point itself.
            let dest = match (d.path.last(), t) {
                (Some(&c), _) => c.centre(),
                (None, Target::Node(p)) => {
                    p.pos().step_towards(d.pos.cell().centre(), spec.reach / 2)
                }
                (None, Target::Drone(_) | Target::Post(_)) => goal,
            };
            let step = self.rules.per_tick(i64::from(spec.speed), self.tick) as i32;
            let next = d.pos.step_towards(dest, step);
            if !self.can_enter(next.cell(), d.owner, spec.flying) {
                // A claim closed across the route: plan again next tick.
                self.drones[i].target = None;
                self.drones[i].path.clear();
                continue;
            }
            let dm = &mut self.drones[i];
            dm.pos = next;
            if next == dest {
                dm.path.pop();
            }
        }
        self.remove_dead_drones();
    }

    fn remove_dead_drones(&mut self) {
        let before: Vec<u32> = self.drones.iter().map(|d| d.id).collect();
        self.drones.retain(|d| d.hp > 0);
        for id in before {
            if !self.drones.iter().any(|d| d.id == id) {
                self.events.push(Event::DroneLost { id });
            }
        }
    }

    /// Ground drones may only enter neutral cells and their owner's cells.
    pub fn can_enter(&self, c: Cell, who: PlayerId, flying: bool) -> bool {
        self.cell_in(c) && (flying || self.owner(c).is_none_or(|o| o == who))
    }

    /// Cell-step distances from `start` over the cells a drone may enter
    /// (`u32::MAX` = unreachable). Neighbours are visited in a fixed order.
    fn distances(&self, start: Cell, who: PlayerId, flying: bool) -> Vec<u32> {
        let mut dist = vec![u32::MAX; self.cells.len()];
        if !self.can_enter(start, who, flying) {
            return dist;
        }
        let mut q = VecDeque::from([start]);
        dist[self.cidx(start)] = 0;
        while let Some(c) = q.pop_front() {
            let dc = dist[self.cidx(c)];
            for n in self.cell_neighbours(c) {
                let ni = self.cidx(n);
                if dist[ni] == u32::MAX && self.can_enter(n, who, flying) {
                    dist[ni] = dc + 1;
                    q.push_back(n);
                }
            }
        }
        dist
    }

    fn cell_neighbours(&self, c: Cell) -> impl Iterator<Item = Cell> + '_ {
        let (x, y) = (i32::from(c.x), i32::from(c.y));
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
            .into_iter()
            .filter(move |&(a, b)| {
                a >= 0 && b >= 0 && a < i32::from(self.w) && b < i32::from(self.h)
            })
            .map(|(a, b)| cell(a as u16, b as u16))
    }

    fn target_valid(&self, d: &Drone) -> bool {
        match d.target {
            None => false,
            Some(Target::Node(p)) => match (d.kind, self.node(p)) {
                (DroneKind::Rigger, Some(s)) => s.owner == d.owner && s.state != NodeState::Powered,
                (DroneKind::Sapper, Some(s)) => s.owner != d.owner && s.state != NodeState::Dark,
                _ => false,
            },
            Some(Target::Drone(id)) => self.drones.iter().any(|o| o.id == id && o.hp > 0),
            // Lancers re-plan often anyway; a post stands until then.
            Some(Target::Post(_)) => true,
        }
    }

    /// The drone's next target and the path to it.
    ///
    /// Without a focus order: the nearest work by walking distance. With one,
    /// riggers and sappers take the workable node nearest the focus point
    /// (walking distance only breaks ties), and lancers take the nearest
    /// rival drone within [`Ruleset::guard_cells`] of it, or else wait on the
    /// reachable cell nearest it. Nodes are worked from any enterable cell
    /// touching their lattice point. Ties go to a per-drone hash, then the
    /// lowest point, cell or id, so the choice is deterministic.
    fn plan(&self, d: &Drone) -> Option<(Target, Vec<Cell>)> {
        let flying = self.rules.spec(d.kind).flying;
        let dist = self.distances(d.pos.cell(), d.owner, flying);
        let focus = self.players[usize::from(d.owner)].focus[d.kind.index()].map(Point::pos);
        let near = |at: Pos| focus.map_or(0, |f| f.dist2(at));
        let (target, goal) = match d.kind {
            DroneKind::Rigger | DroneKind::Sapper => {
                // Among equally good targets, pick by a per-drone hash rather
                // than board order: board order would favour one direction,
                // which gives some start positions a systematic edge.
                let mut best: Option<(i64, u32, u32, Point, Cell)> = None;
                for (p, s) in self.nodes() {
                    let ok = match d.kind {
                        DroneKind::Rigger => s.owner == d.owner && s.state != NodeState::Powered,
                        _ => {
                            s.owner != d.owner
                                && s.state != NodeState::Dark
                                && self.players[usize::from(s.owner)].alive
                        }
                    };
                    if !ok {
                        continue;
                    }
                    let f = near(p.pos());
                    for c in self.cells_around(p) {
                        let k = (f, dist[self.cidx(c)], tie_break(self.salt, d.id, p), p, c);
                        if k.1 != u32::MAX && best.is_none_or(|b| k < b) {
                            best = Some(k);
                        }
                    }
                }
                let (_, _, _, p, c) = best?;
                (Target::Node(p), c)
            }
            DroneKind::Lancer => {
                let guard = i64::from(self.rules.guard_cells) * i64::from(UNIT);
                let prey = self
                    .drones
                    .iter()
                    .filter(|o| o.owner != d.owner && o.hp > 0)
                    .filter(|o| focus.is_none_or(|f| f.dist2(o.pos) <= guard * guard))
                    .map(|o| (dist[self.cidx(o.pos.cell())], o.id, o.pos.cell()))
                    .filter(|k| k.0 != u32::MAX)
                    .min();
                match (prey, focus) {
                    (Some((_, id, c)), _) => (Target::Drone(id), c),
                    (None, None) => return None,
                    (None, Some(f)) => {
                        let (_, _, c) = (0..self.cells.len())
                            .filter(|&i| dist[i] != u32::MAX)
                            .map(|i| {
                                let c = self.cell_at(i);
                                (f.dist2(c.centre()), dist[i], c)
                            })
                            .min()?;
                        (Target::Post(c), c)
                    }
                }
            }
        };
        // Walk back from the goal along decreasing distance.
        let mut path = Vec::new();
        let mut c = goal;
        while dist[self.cidx(c)] > 0 {
            path.push(c);
            let dc = dist[self.cidx(c)];
            c = self
                .cell_neighbours(c)
                .find(|&n| dist[self.cidx(n)] == dc - 1)?;
        }
        Some((target, path))
    }

    fn work_power(&mut self, p: Point) {
        let need = self.rules.ticks(self.rules.power_ms);
        let i = self.pidx(p);
        let Some(s) = self.nodes[i].as_mut() else {
            return;
        };
        s.power_work += 1;
        if s.power_work >= need {
            s.state = NodeState::Powered;
            s.power_work = 0;
            s.sap_work = 0;
            s.dark_for = 0;
            let o = s.owner;
            self.dirty[usize::from(o)] = true;
            self.events.push(Event::NodePowered { at: p });
        }
    }

    fn work_sap(&mut self, p: Point) {
        let need = self.rules.ticks(self.rules.sap_ms);
        let i = self.pidx(p);
        let Some(s) = self.nodes[i].as_mut() else {
            return;
        };
        s.sap_work += 1;
        if s.sap_work >= need {
            s.state = NodeState::Dark;
            s.sap_work = 0;
            s.power_work = 0;
            s.dark_for = 0;
            let o = s.owner;
            self.dirty[usize::from(o)] = true;
            self.events.push(Event::NodeDark { at: p });
        }
    }

    fn update_dark(&mut self) {
        let limit = self.rules.ticks(self.rules.dark_ms);
        for i in 0..self.nodes.len() {
            if let Some(s) = self.nodes[i].as_mut()
                && s.state == NodeState::Dark
            {
                s.dark_for += 1;
                if s.dark_for >= limit {
                    let w1 = usize::from(self.w) + 1;
                    let at = pt((i % w1) as u16, (i / w1) as u16);
                    self.nodes[i] = None;
                    self.events.push(Event::NodeRemoved { at });
                }
            }
        }
    }

    /// Recompute the claims of every player whose nodes changed.
    ///
    /// The rule (confirmed in the original): a region is enclosed when every
    /// lattice point on its boundary holds a powered node of the player. We
    /// treat a lattice edge as a wall for player P when both of its endpoints
    /// hold P's powered nodes, flood-fill the cells reachable from outside
    /// the board without crossing P's walls, and treat everything else as
    /// enclosed. Enclosed neutral cells become P's; P's cells that are no
    /// longer enclosed become neutral; rival cells are left alone.
    pub fn update_claims(&mut self) {
        let mut newly: Vec<(usize, PlayerId)> = Vec::new();
        let order: Vec<PlayerId> = self.turn_order().collect();
        // A release can leave neutral cells inside another player's walls, so
        // it marks everyone else for a second pass. That pass can only claim,
        // never release (nobody's walls changed), so two passes settle it.
        for _pass in 0..2 {
            let mut released = false;
            for &who in &order {
                if !self.dirty[usize::from(who)] {
                    continue;
                }
                self.dirty[usize::from(who)] = false;
                let enclosed = self.enclosed_by(who);
                for y in 0..self.h {
                    for x in 0..self.w {
                        let c = cell(x, y);
                        let i = self.cidx(c);
                        match (self.cells[i], enclosed[i]) {
                            (None, true) => {
                                self.cells[i] = Some(who);
                                newly.push((i, who));
                                self.events.push(Event::Claimed {
                                    player: who,
                                    cell: c,
                                });
                                if self.shards[i] {
                                    self.shards[i] = false;
                                    self.players[usize::from(who)].shards += 1;
                                    self.events.push(Event::ShardCollected {
                                        player: who,
                                        cell: c,
                                    });
                                }
                            }
                            (Some(o), false) if o == who => {
                                self.cells[i] = None;
                                released = true;
                                self.events.push(Event::Released {
                                    player: who,
                                    cell: c,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            if !released {
                break;
            }
            for p in &self.players {
                if p.alive {
                    self.dirty[usize::from(p.id)] = true;
                }
            }
        }
        // Rival ground drones caught in newly claimed cells are destroyed.
        if !newly.is_empty() {
            for k in 0..self.drones.len() {
                let d = &self.drones[k];
                let ci = self.cidx(d.pos.cell());
                if !self.rules.spec(d.kind).flying
                    && newly.iter().any(|&(i, who)| i == ci && who != d.owner)
                {
                    self.drones[k].hp = 0;
                }
            }
            self.remove_dead_drones();
        }
        for p in &mut self.players {
            p.cells_owned = 0;
        }
        for o in self.cells.iter().flatten() {
            self.players[usize::from(*o)].cells_owned += 1;
        }
    }

    /// Which cells `who`'s powered nodes enclose (indexed like `cells`).
    pub fn enclosed_by(&self, who: PlayerId) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        let wall = |a: Point, b: Point| self.powered_by(a, who) && self.powered_by(b, who);
        let mut open = vec![false; usize::from(w) * usize::from(h)];
        let mut stack: Vec<Cell> = Vec::new();
        // Border cells that are open to the outside.
        for x in 0..w {
            if !wall(pt(x, 0), pt(x + 1, 0)) {
                stack.push(cell(x, 0));
            }
            if !wall(pt(x, h), pt(x + 1, h)) {
                stack.push(cell(x, h - 1));
            }
        }
        for y in 0..h {
            if !wall(pt(0, y), pt(0, y + 1)) {
                stack.push(cell(0, y));
            }
            if !wall(pt(w, y), pt(w, y + 1)) {
                stack.push(cell(w - 1, y));
            }
        }
        while let Some(c) = stack.pop() {
            let i = self.cidx(c);
            if open[i] {
                continue;
            }
            open[i] = true;
            let (x, y) = (c.x, c.y);
            // Through the left, right, top and bottom edges.
            if x > 0 && !wall(pt(x, y), pt(x, y + 1)) {
                stack.push(cell(x - 1, y));
            }
            if x + 1 < w && !wall(pt(x + 1, y), pt(x + 1, y + 1)) {
                stack.push(cell(x + 1, y));
            }
            if y > 0 && !wall(pt(x, y), pt(x + 1, y)) {
                stack.push(cell(x, y - 1));
            }
            if y + 1 < h && !wall(pt(x, y + 1), pt(x + 1, y + 1)) {
                stack.push(cell(x, y + 1));
            }
        }
        open.into_iter().map(|o| !o).collect()
    }

    fn update_cores(&mut self) {
        let cs = self.rules.core_size;
        for i in 0..self.players.len() {
            if !self.players[i].alive {
                continue;
            }
            let who = i as PlayerId;
            let c = self.players[i].core;
            let intact = (0..cs)
                .all(|dy| (0..cs).all(|dx| self.owner(cell(c.x + dx, c.y + dy)) == Some(who)));
            if !intact {
                self.players[i].integrity -= 1;
                if self.players[i].integrity <= 0 {
                    self.eliminate(who);
                }
            }
        }
    }

    fn eliminate(&mut self, who: PlayerId) {
        let i = usize::from(who);
        self.players[i].alive = false;
        for s in &mut self.nodes {
            if matches!(s, Some(st) if st.owner == who) {
                *s = None;
            }
        }
        for c in &mut self.cells {
            if *c == Some(who) {
                *c = None;
            }
        }
        self.drones.retain(|d| d.owner != who);
        self.players[i].cells_owned = 0;
        self.progress_at = self.tick;
        self.events.push(Event::Eliminated { player: who });
    }

    fn update_income(&mut self) {
        for i in 0..self.players.len() {
            if !self.players[i].alive {
                continue;
            }
            let who = i as PlayerId;
            let share = self.share_permille(who);
            let drones = self.drones.iter().filter(|d| d.owner == who).count() as i64;
            let per_sec =
                self.rules.base_income + self.rules.share_bonus(share) - self.rules.upkeep * drones;
            let delta = self.rules.per_tick(per_sec, self.tick);
            let p = &mut self.players[i];
            p.energy = (p.energy + delta).max(0);
        }
    }

    // ---------- determinism ----------

    /// Stable hash of the whole match state.
    pub fn state_hash(&self) -> u64 {
        let mut h = Fnv64::default();
        h.u64(self.rules.hash());
        h.u64(self.salt);
        for &t in self.dominion_for.iter().chain(&self.best_share) {
            h.u32(t);
        }
        h.u32(self.progress_at);
        h.u32(self.sudden_death_until.unwrap_or(u32::MAX));
        match self.result {
            None => h.u8(0),
            Some((p, by)) => {
                h.u8(1 + by as u8);
                h.u16(p.unwrap_or(u16::MAX));
            }
        }
        h.u16(self.w);
        h.u16(self.h);
        h.u32(self.tick);
        let (a, b) = self.rng.state();
        h.u64(a);
        h.u64(b);
        for s in &self.nodes {
            match s {
                None => h.u8(0),
                Some(s) => {
                    h.u8(1 + s.state as u8);
                    h.u16(s.owner);
                    h.u32(s.power_work);
                    h.u32(s.sap_work);
                    h.u32(s.dark_for);
                }
            }
        }
        for c in &self.cells {
            h.u16(c.unwrap_or(u16::MAX));
        }
        for &s in &self.shards {
            h.u8(u8::from(s));
        }
        for p in &self.players {
            h.u32(p.shards);
            h.i64(p.energy);
            h.i32(p.integrity);
            h.u8(u8::from(p.alive));
            for f in p.focus {
                match f {
                    None => h.u8(0),
                    Some(f) => {
                        h.u8(1);
                        h.u16(f.x);
                        h.u16(f.y);
                    }
                }
            }
        }
        for d in &self.drones {
            h.u32(d.id);
            h.u16(d.owner);
            h.u8(d.kind as u8);
            h.i32(d.pos.x);
            h.i32(d.pos.y);
            h.i32(d.hp);
            h.u32(d.path.len() as u32);
            for c in &d.path {
                h.u16(c.x);
                h.u16(c.y);
            }
            match d.target {
                None => h.u8(0),
                Some(Target::Node(p)) => {
                    h.u8(1);
                    h.u16(p.x);
                    h.u16(p.y);
                }
                Some(Target::Drone(id)) => {
                    h.u8(2);
                    h.u32(id);
                }
                Some(Target::Post(c)) => {
                    h.u8(3);
                    h.u16(c.x);
                    h.u16(c.y);
                }
            }
        }
        h.finish()
    }
}

/// The lattice points on the boundary of the `size x size` block whose
/// top-left cell is `c`, in clockwise order.
pub fn ring(c: Cell, size: u16) -> Vec<Point> {
    let (x0, y0, x1, y1) = (c.x, c.y, c.x + size, c.y + size);
    let mut v = Vec::new();
    for x in x0..x1 {
        v.push(pt(x, y0));
    }
    for y in y0..y1 {
        v.push(pt(x1, y));
    }
    for x in (x0 + 1..=x1).rev() {
        v.push(pt(x, y1));
    }
    for y in (y0 + 1..=y1).rev() {
        v.push(pt(x0, y));
    }
    v
}

/// A direction-neutral, deterministic tie-break key for drone `id` choosing between points.
fn tie_break(salt: u64, id: u32, p: Point) -> u32 {
    let mut x = salt ^ ((u64::from(id) << 32) | (u64::from(p.x) << 16) | u64::from(p.y));
    // splitmix64 finaliser
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x as u32
}
