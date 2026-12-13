// SPDX-License-Identifier: GPL-3.0-or-later
//! A scripted "expander" AI: it grows square rings of nodes around its core,
//! keeps riggers working, and fields lancers and sappers as it gets richer.
//! It sees the same state a fog-free client would and only issues ordinary
//! commands, so it can't cheat.

use sim::rng::Pcg32;
use sim::world::ring;
use sim::{Cell, Command, DroneKind, PlayerId, World, cell};

pub struct Expander {
    pub me: PlayerId,
    rng: Pcg32,
    radius: u16,
    stuck: u32,
    next_think: u32,
}

impl Expander {
    pub fn new(me: PlayerId, seed: u64) -> Self {
        Expander {
            me,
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
        // Think every 0.4-0.6 s, whatever the tick rate.
        let hz = w.rules.tick_hz;
        self.next_think = w.tick + hz * 2 / 5 + self.rng.below(hz / 5 + 1);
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
        let want = [
            (DroneKind::Rigger, 2 + minutes.min(2)),
            (DroneKind::Lancer, 1 + minutes.min(3)),
            (DroneKind::Sapper, minutes.min(4)),
        ];
        for (k, n) in want {
            if count(k) < n && energy >= r.spec(k).cost + 5 * r.node_cost {
                out.push(Command::Spawn {
                    kind: k,
                    at: me.core,
                });
                energy -= r.spec(k).cost;
                break;
            }
        }

        // Expansion: the next square ring around the core, clipped to the board.
        let cs = r.core_size;
        let rad = self.radius;
        let x0 = me.core.x.saturating_sub(rad);
        let y0 = me.core.y.saturating_sub(rad);
        let x1 = (me.core.x + cs + rad).min(w.w);
        let y1 = (me.core.y + cs + rad).min(w.h);
        if x1 - x0 >= w.w && y1 - y0 >= w.h {
            return out; // The ring would cover the whole board.
        }
        let pts = rect_ring(cell(x0, y0), x1 - x0, y1 - y0);
        let missing: Vec<_> = pts
            .iter()
            .copied()
            .filter(|&p| w.node(p).is_none_or(|s| s.owner != self.me))
            .collect();
        if missing.is_empty() {
            let done = pts.iter().all(|&p| {
                w.node(p)
                    .is_some_and(|s| s.state == sim::NodeState::Powered)
            });
            if done {
                self.radius += 1;
                self.stuck = 0;
            }
            return out;
        }
        let mut placed = 0;
        for p in missing {
            if placed == 3 || energy < r.node_cost {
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
        out
    }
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

/// Run a whole AI-only match and return the final world.
pub fn run_match(
    w: u16,
    h: u16,
    players: u16,
    seed: u64,
    ticks: u32,
    mut each: impl FnMut(&World),
) -> World {
    let rules = sim::Ruleset::default();
    let starts = sim::maps::ring_starts(w, h, players, rules.core_size);
    let mut world = World::new(rules, w, h, seed, &starts);
    let mut ais: Vec<Expander> = (0..players).map(|p| Expander::new(p, seed)).collect();
    for _ in 0..ticks {
        let mut cmds = Vec::new();
        for ai in &mut ais {
            for c in ai.think(&world) {
                cmds.push((ai.me, c));
            }
        }
        world.step(&cmds);
        each(&world);
        if world.alive_players().len() <= 1 {
            break;
        }
    }
    world
}
