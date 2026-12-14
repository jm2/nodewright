// SPDX-License-Identifier: GPL-3.0-or-later
//! The scripted AI. It grows square rings of nodes around its core, keeps
//! riggers working, and fields lancers and sappers as it gets richer.
//!
//! It sees the same state a fog-free client would (no drone targets) and
//! only issues ordinary commands, so it can't cheat. Difficulty changes how
//! often it thinks, how much it does per thought and how well it decides;
//! never its income. What the levels do differently, and the measurements
//! behind it, are in docs/balance.md ("AI levels").

use sim::rng::Pcg32;
use sim::world::ring;
use sim::{Cell, Command, DroneKind, PlayerId, Point, World, cell, pt};

/// How well the AI plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Slow to react, builds slowly, and buys drones on impulse (the first
    /// one it's short of that it can afford) instead of saving.
    Easy,
    /// Keeps one lancer more than its strongest rival and saves up for what
    /// it needs. Sends riggers to the core's ring first when the core is
    /// under attack, and sappers at the territory leader in sudden death.
    #[default]
    Normal,
    /// Quicker, and adds riggers while its nodes are being sapped.
    Hard,
}

/// What the AI favours. Every style can win; they make matches feel
/// different.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Balanced,
    /// More riggers, fewer sappers, sappers later.
    Builder,
    /// Sappers early and often; in a free-for-all they go for the
    /// territory leader.
    Raider,
    /// More lancers and riggers, fewer sappers.
    Turtle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub level: Level,
    pub style: Style,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Easy, Level::Normal, Level::Hard];
    pub fn name(self) -> &'static str {
        match self {
            Level::Easy => "Easy",
            Level::Normal => "Normal",
            Level::Hard => "Hard",
        }
    }
}

impl Style {
    pub const ALL: [Style; 4] = [
        Style::Balanced,
        Style::Builder,
        Style::Raider,
        Style::Turtle,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Style::Balanced => "Balanced",
            Style::Builder => "Builder",
            Style::Raider => "Raider",
            Style::Turtle => "Turtle",
        }
    }
}

impl Profile {
    /// Parse "hard", "raider" or "hard-raider" (either order, any case).
    pub fn parse(s: &str) -> Option<Profile> {
        let mut p = Profile::default();
        for part in s.split(['-', '+', '/']) {
            let is = |name: &str| name.eq_ignore_ascii_case(part.trim());
            match (
                Level::ALL.into_iter().find(|l| is(l.name())),
                Style::ALL.into_iter().find(|st| is(st.name())),
            ) {
                (Some(l), _) => p.level = l,
                (_, Some(st)) => p.style = st,
                _ => return None,
            }
        }
        Some(p)
    }

    pub fn name(self) -> String {
        format!("{}-{}", self.level.name(), self.style.name()).to_ascii_lowercase()
    }

    /// `n` AIs at `level` with a spread of styles: one of each in a shuffled
    /// order (from `seed`), then round again for more than four.
    pub fn mixed(level: Level, seed: u64, n: usize) -> impl Iterator<Item = Profile> {
        let mut order = Style::ALL;
        let mut rng = Pcg32::new(seed, 77);
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i as u32 + 1) as usize);
        }
        (0..n).map(move |i| Profile {
            level,
            style: order[i % order.len()],
        })
    }

    /// How many of each drone it wants, `minutes` into the match.
    fn wants(self, minutes: u32) -> [(DroneKind, u32); 3] {
        let m = minutes;
        let (r, l, s) = match self.style {
            Style::Balanced => (3 + m.min(3), 1 + m.min(3), m.min(4)),
            Style::Builder => (3 + m.min(4), 1 + m.min(2), (m / 2).min(3)),
            Style::Raider => (3 + m.min(3), 1 + m.min(3), (1 + m).min(6)),
            Style::Turtle => (3 + m.min(3), 1 + m.min(4), (m / 2).min(3)),
        };
        [
            (DroneKind::Rigger, r),
            (DroneKind::Lancer, l),
            (DroneKind::Sapper, s),
        ]
    }

    /// Thinking interval as (fixed, random extra) in ms.
    fn pace_ms(self) -> (u32, u32) {
        match self.level {
            Level::Easy => (900, 400),
            Level::Normal => (400, 200),
            Level::Hard => (250, 100),
        }
    }

    fn nodes_per_thought(self) -> usize {
        match (self.level, self.style) {
            (Level::Easy, _) => 2,
            (Level::Hard, _) | (_, Style::Builder) => 4,
            _ => 3,
        }
    }
}

pub struct Expander {
    pub me: PlayerId,
    pub profile: Profile,
    rng: Pcg32,
    radius: u16,
    stuck: u32,
    next_think: u32,
}

impl Expander {
    pub fn new(me: PlayerId, seed: u64) -> Self {
        Expander::with(me, seed, Profile::default())
    }

    pub fn with(me: PlayerId, seed: u64, profile: Profile) -> Self {
        Expander {
            me,
            profile,
            rng: Pcg32::new(seed, 1000 + u64::from(me)),
            radius: 1,
            stuck: 0,
            next_think: 0,
        }
    }

    /// Commands for this tick (usually none).
    pub fn think(&mut self, w: &World) -> Vec<Command> {
        let me = &w.players[usize::from(self.me)];
        if !me.alive || w.tick < self.next_think {
            return Vec::new();
        }
        let (fixed, extra) = self.profile.pace_ms();
        self.next_think = w.tick + w.rules.ticks(fixed) + self.rng.below(w.rules.ticks(extra) + 1);
        let mut out = Vec::new();
        let mut energy = me.energy;
        let r = &w.rules;

        // Drones.
        let count = |k: DroneKind| {
            w.drones
                .iter()
                .filter(|d| d.owner == self.me && d.kind == k)
                .count() as u32
        };
        let minutes = w.tick / (r.tick_hz * 60);
        // Launch from the core cell nearest the middle of the board, so every
        // start position sends its drones out from the same relative corner.
        let cs = r.core_size;
        let launch = (0..cs * cs)
            .map(|i| cell(me.core.x + i % cs, me.core.y + i / cs))
            .min_by_key(|c| {
                let dx = i32::from(c.x) * 2 + 1 - i32::from(w.w);
                let dy = i32::from(c.y) * 2 + 1 - i32::from(w.h);
                dx * dx + dy * dy
            })
            .unwrap_or(me.core);
        let affordable = |k: DroneKind| energy >= r.spec(k).cost + 5 * r.node_cost;
        let wants = self.profile.wants(minutes);
        let short = if self.profile.level == Level::Easy {
            // On impulse: the first kind it's short of that it can afford.
            wants
                .into_iter()
                .find(|&(k, n)| count(k) < n && affordable(k))
        } else {
            self.choose_drone(
                w,
                wants,
                count(DroneKind::Rigger),
                count(DroneKind::Lancer),
                count(DroneKind::Sapper),
            )
        };
        if let Some((k, _)) = short
            && affordable(k)
        {
            out.push(Command::Spawn {
                kind: k,
                at: launch,
            });
            energy -= r.spec(k).cost;
        }

        if self.profile.level != Level::Easy {
            self.give_orders(w, &mut out);
        }
        self.expand(w, energy, &mut out);
        out
    }

    /// The drone to buy next (saving up for it if need be).
    ///
    /// Lancers decide fights: whoever has more wins the drone war, and then
    /// even a few sappers break the loser's rings. So it keeps one more lancer
    /// than the strongest rival, and only buys sappers once it has that
    /// edge. Riggers come first when it has fewer than it wants (Hard also
    /// adds two while its nodes are being sapped).
    fn choose_drone(
        &self,
        w: &World,
        wants: [(DroneKind, u32); 3],
        riggers: u32,
        lancers: u32,
        sappers: u32,
    ) -> Option<(DroneKind, u32)> {
        let [(_, want_r), (_, want_l), (_, want_s)] = wants;
        let extra = if self.profile.level == Level::Hard && self.threat(w).is_some() {
            2
        } else {
            0
        };
        if riggers < want_r + extra {
            return Some((DroneKind::Rigger, want_r + extra));
        }
        let rival = w
            .players
            .iter()
            .filter(|p| p.alive && p.id != self.me)
            .map(|p| {
                w.drones
                    .iter()
                    .filter(|d| d.owner == p.id && d.kind == DroneKind::Lancer)
                    .count() as u32
            })
            .max()
            .unwrap_or(0);
        let need_l = want_l.max((rival + 1).min(MAX_LANCERS));
        if lancers < need_l {
            return Some((DroneKind::Lancer, need_l));
        }
        (sappers < want_s).then_some((DroneKind::Sapper, want_s))
    }

    /// Standing orders: sappers at the territory leader when that matters,
    /// riggers to the core's ring while the core is being drained.
    fn give_orders(&mut self, w: &World, out: &mut Vec<Command>) {
        let me = &w.players[usize::from(self.me)];
        let home = core_point(w, self.me);
        // Focusing sappers on one rival loses to letting them spread out
        // (the defender's riggers mend one gap at a time, so several gaps
        // at once are what break a ring). The exception is the territory
        // leader in a free-for-all: in sudden death only the largest
        // territory matters, so everyone (from Normal up) presses it.
        // Raiders do it all match long when there's more than one rival.
        let rivals = w.players.iter().filter(|p| p.alive).count() - 1;
        let press_leader =
            w.sudden_death_end().is_some() || (self.profile.style == Style::Raider && rivals > 1);
        let sappers = press_leader
            .then(|| leader(w))
            .flatten()
            .filter(|&p| p != self.me)
            .and_then(|p| nearest_node_of(w, p, home));
        // Lancers left alone hunt the nearest rival drone, which is already
        // good defence; posting them away from home gets riggers killed.
        let lancers = None;
        // Riggers mend the core's ring first while the core is being drained.
        let core_hit = !core_intact(w, self.me);
        let riggers = core_hit.then_some(home);
        for (kind, want) in [
            (DroneKind::Sapper, sappers),
            (DroneKind::Lancer, lancers),
            (DroneKind::Rigger, riggers),
        ] {
            let now = me.focus[kind.index()];
            // A moving threat shifts the lancers' post only when it has moved
            // a fair way, so they aren't re-tasked every thought.
            let close = match (now, want) {
                (Some(a), Some(b)) => a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) <= 2,
                (None, None) => true,
                _ => false,
            };
            if !close {
                out.push(Command::Focus { kind, at: want });
            }
        }
    }

    /// The rival sapper nearest our core that is close to one of our nodes,
    /// as a lattice point to defend, if any.
    fn threat(&self, w: &World) -> Option<Point> {
        let me = &w.players[usize::from(self.me)];
        let range = match self.profile.level {
            Level::Hard => 3,
            _ => 2,
        };
        w.drones
            .iter()
            .filter(|d| d.owner != self.me && d.kind == DroneKind::Sapper)
            .filter_map(|d| {
                let c = d.pos.cell();
                let near_ours = (c.x.saturating_sub(range)..=c.x + range + 1)
                    .flat_map(|x| {
                        (c.y.saturating_sub(range)..=c.y + range + 1).map(move |y| pt(x, y))
                    })
                    .any(|p| w.point_in(p) && w.node(p).is_some_and(|n| n.owner == self.me));
                near_ours.then(|| {
                    let dx = i32::from(c.x) - i32::from(me.core.x);
                    let dy = i32::from(c.y) - i32::from(me.core.y);
                    (dx * dx + dy * dy, d.id, pt(c.x, c.y))
                })
            })
            .min()
            .map(|t| t.2)
    }

    /// Expansion: the next square ring around the core, clipped to the board.
    fn expand(&mut self, w: &World, mut energy: i64, out: &mut Vec<Command>) {
        let me = &w.players[usize::from(self.me)];
        let r = &w.rules;
        let cs = r.core_size;
        let rad = self.radius;
        let x0 = me.core.x.saturating_sub(rad);
        let y0 = me.core.y.saturating_sub(rad);
        let x1 = (me.core.x + cs + rad).min(w.w);
        let y1 = (me.core.y + cs + rad).min(w.h);
        if x1 - x0 >= w.w && y1 - y0 >= w.h {
            return; // The ring would cover the whole board.
        }
        let pts = rect_ring(cell(x0, y0), x1 - x0, y1 - y0);
        let mut missing: Vec<_> = pts
            .iter()
            .copied()
            .filter(|&p| w.node(p).is_none_or(|s| s.owner != self.me))
            .collect();
        // Build towards the middle of the board first, where territory is
        // contested. Ties break randomly, so no start position gets a
        // systematic edge from the order the ring is walked in.
        for i in (1..missing.len()).rev() {
            let j = self.rng.below(i as u32 + 1) as usize;
            missing.swap(i, j);
        }
        let to_centre = |p: &sim::Point| {
            let dx = i32::from(p.x) * 2 - i32::from(w.w);
            let dy = i32::from(p.y) * 2 - i32::from(w.h);
            dx * dx + dy * dy
        };
        missing.sort_by_key(to_centre);
        if missing.is_empty() {
            let done = pts.iter().all(|&p| {
                w.node(p)
                    .is_some_and(|s| s.state == sim::NodeState::Powered)
            });
            if done {
                self.radius += 1;
                self.stuck = 0;
            }
            return;
        }
        let mut placed = 0;
        for p in missing {
            if placed == self.profile.nodes_per_thought() || energy < r.node_cost {
                break;
            }
            let c = Command::PlaceNode { at: p };
            if w.check(self.me, c).is_ok() {
                out.push(c);
                energy -= r.node_cost;
                placed += 1;
            }
        }
        if placed == 0 {
            self.stuck += 1;
            if self.stuck > 30 {
                // Blocked by rivals: try a wider ring.
                self.radius += 1;
                self.stuck = 0;
            }
        }
    }
}

/// The most lancers it will field to keep up with a rival.
const MAX_LANCERS: u32 = 12;

/// The player with the strictly largest territory, if any.
fn leader(w: &World) -> Option<PlayerId> {
    let mut best: Option<(u32, PlayerId)> = None;
    let mut tie = false;
    for p in w.players.iter().filter(|p| p.alive) {
        match best {
            Some((n, _)) if p.cells_owned == n => tie = true,
            Some((n, _)) if p.cells_owned < n => {}
            _ => {
                best = Some((p.cells_owned, p.id));
                tie = false;
            }
        }
    }
    best.filter(|_| !tie).map(|b| b.1)
}

/// The node of player `p` nearest `from`.
fn nearest_node_of(w: &World, p: PlayerId, from: Point) -> Option<Point> {
    w.nodes()
        .filter(|(_, n)| n.owner == p)
        .map(|(q, _)| {
            let dx = i32::from(q.x) - i32::from(from.x);
            let dy = i32::from(q.y) - i32::from(from.y);
            (dx * dx + dy * dy, q)
        })
        .min()
        .map(|t| t.1)
}

/// Whether all of a player's core cells are still theirs.
fn core_intact(w: &World, p: PlayerId) -> bool {
    let c = w.players[usize::from(p)].core;
    let cs = w.rules.core_size;
    (0..cs).all(|dy| (0..cs).all(|dx| w.owner(cell(c.x + dx, c.y + dy)) == Some(p)))
}

/// The lattice point at the middle of a player's core.
fn core_point(w: &World, p: PlayerId) -> Point {
    let c = w.players[usize::from(p)].core;
    let h = w.rules.core_size / 2;
    pt(c.x + h, c.y + h)
}

/// Boundary points of the `w x h` rectangle whose top-left cell is `c`.
fn rect_ring(c: Cell, w: u16, h: u16) -> Vec<sim::Point> {
    if w == h {
        return ring(c, w);
    }
    let (x0, y0, x1, y1) = (c.x, c.y, c.x + w, c.y + h);
    let mut v = Vec::new();
    for x in x0..x1 {
        v.push(sim::pt(x, y0));
    }
    for y in y0..y1 {
        v.push(sim::pt(x1, y));
    }
    for x in (x0 + 1..=x1).rev() {
        v.push(sim::pt(x, y1));
    }
    for y in (y0 + 1..=y1).rev() {
        v.push(sim::pt(x0, y));
    }
    v
}

/// Run a whole AI-only match on the default ring starts and return the final world.
pub fn run_match(
    w: u16,
    h: u16,
    players: u16,
    seed: u64,
    ticks: u32,
    each: impl FnMut(&World),
) -> World {
    let rules = sim::Ruleset::default();
    let starts = sim::maps::ring_starts(w, h, players, rules.core_size);
    run_match_on(rules, w, h, &starts, seed, ticks, each)
}

/// Run a whole AI-only match with one core per entry of `starts` (player `i`
/// gets `starts[i]`). Stops early when the match is over.
pub fn run_match_on(
    rules: sim::Ruleset,
    w: u16,
    h: u16,
    starts: &[Cell],
    seed: u64,
    ticks: u32,
    each: impl FnMut(&World),
) -> World {
    let profiles = vec![Profile::default(); starts.len()];
    run_match_with(rules, w, h, starts, &profiles, seed, ticks, each)
}

/// [`run_match_on`] with an AI profile per player.
#[allow(clippy::too_many_arguments)]
pub fn run_match_with(
    rules: sim::Ruleset,
    w: u16,
    h: u16,
    starts: &[Cell],
    profiles: &[Profile],
    seed: u64,
    ticks: u32,
    mut each: impl FnMut(&World),
) -> World {
    let mut world = World::new(rules, w, h, seed, starts);
    let mut ais: Vec<Expander> = profiles
        .iter()
        .enumerate()
        .map(|(p, &prof)| Expander::with(p as PlayerId, seed, prof))
        .collect();
    for _ in 0..ticks {
        let mut cmds = Vec::new();
        for ai in &mut ais {
            for c in ai.think(&world) {
                cmds.push((ai.me, c));
            }
        }
        world.step(&cmds);
        each(&world);
        if world.result.is_some() {
            break;
        }
    }
    world
}
