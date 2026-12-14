// SPDX-License-Identifier: GPL-3.0-or-later
//! Every tunable number in the game. These are our own starting values; the
//! host will later send the ruleset to clients at join (ADR 0006).
//! Energy is in milli-units, durations are in ticks, distances are in
//! fixed-point units (see `geom::UNIT`).

use crate::hash::Fnv64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DroneKind {
    /// Powers and mends its owner's nodes.
    Rigger,
    /// Fights rival drones.
    Lancer,
    /// Knocks out rival nodes.
    Sapper,
}

impl DroneKind {
    pub const ALL: [DroneKind; 3] = [DroneKind::Rigger, DroneKind::Lancer, DroneKind::Sapper];
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroneSpec {
    pub cost: i64,
    pub hp: i32,
    /// Units moved per second.
    pub speed: i32,
    /// Reach for working or attacking, in units.
    pub reach: i32,
    /// Damage per second dealt to drones (lancers only).
    pub damage: i32,
    /// Flyers cross rival claims and survive being enclosed.
    pub flying: bool,
}

/// All rates are per second and all durations are in milliseconds, so the
/// tick rate is a single setting. The world converts them to ticks with
/// [`Ruleset::ticks`] and [`Ruleset::per_tick`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ruleset {
    pub id: &'static str,
    /// Simulation ticks per second (ADR 0003).
    pub tick_hz: u32,
    pub start_energy: i64,
    /// Income every living player gets, per second.
    pub base_income: i64,
    /// Extra income per second as a piecewise-linear curve over the share of
    /// the board owned, in permille: `(share_permille, milli_per_second)`,
    /// ascending.
    pub share_income: Vec<(u32, i64)>,
    /// Energy charged per drone per second.
    pub upkeep: i64,
    pub node_cost: i64,
    /// Cell-edge length of the square core claim.
    pub core_size: u16,
    /// How long the core survives while not fully claimed, in ms.
    pub core_integrity_ms: u32,
    /// Rigger work to power a node (or restore a dark one), in ms.
    pub power_ms: u32,
    /// Sapper work to knock a node out, in ms.
    pub sap_ms: u32,
    /// How long a dark node survives before it's removed, in ms.
    pub dark_ms: u32,
    /// Shards placed on random neutral cells at the start.
    pub shards_at_start: u32,
    /// A new shard appears on a random neutral cell this often, in ms (0 = never).
    pub shard_every_ms: u32,
    /// How often lancers re-plan their chase, in ms.
    pub lancer_replan_ms: u32,
    /// Lancers with a focus point engage rival drones within this many cells
    /// of it (and otherwise wait as close to it as they can get).
    pub guard_cells: u32,
    /// How a match ends besides the last core standing.
    pub win: WinRules,
    pub drones: [DroneSpec; 3],
}

/// Ways a match can end besides the last core standing, which always ends it.
/// Every share comparison is strict: a tie for the lead plays on until it breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinRules {
    /// Dominion: holding at least this share of the board (permille) for
    /// `dominion_hold_ms` wins (0 = off).
    pub dominion_permille: u32,
    pub dominion_hold_ms: u32,
    /// Time limit: when this much time has passed, the largest share wins
    /// (0 = no limit).
    pub time_limit_ms: u32,
    /// Stalemate: when nobody has been eliminated or gained ground for this
    /// long, sudden death starts (0 = off). Gaining ground means beating
    /// your own best share by `stall_gain_permille`.
    pub stall_ms: u32,
    pub stall_gain_permille: u32,
    /// Sudden death runs this long, then the largest share wins. Once it
    /// starts it runs to the end; only the last core standing ends it sooner.
    pub sudden_death_ms: u32,
}

impl WinRules {
    /// Last core standing, with a stalemate breaker so a match always ends.
    pub const LAST_STANDING: WinRules = WinRules {
        dominion_permille: 0,
        dominion_hold_ms: 30_000,
        time_limit_ms: 0,
        stall_ms: 180_000,
        stall_gain_permille: 10,
        sudden_death_ms: 180_000,
    };
    /// Last core standing, or hold 35% of the board for 30 s.
    pub const DOMINION: WinRules = WinRules {
        dominion_permille: 350,
        ..WinRules::LAST_STANDING
    };
    /// Largest share after 15 minutes, unless one core is left standing first.
    pub const TIMED: WinRules = WinRules {
        time_limit_ms: 900_000,
        stall_ms: 0,
        ..WinRules::LAST_STANDING
    };
    /// Only the last core standing ends the match.
    pub const ENDLESS: WinRules = WinRules {
        stall_ms: 0,
        ..WinRules::LAST_STANDING
    };
}

impl Default for WinRules {
    fn default() -> Self {
        WinRules::LAST_STANDING
    }
}

impl Default for Ruleset {
    fn default() -> Self {
        Ruleset {
            id: "proto-1",
            tick_hz: 60,
            start_energy: 50_000,
            base_income: 2_000,
            share_income: vec![
                (0, 0),
                (100, 3_000),
                (250, 6_000),
                (500, 9_000),
                (1000, 12_000),
            ],
            upkeep: 100,
            node_cost: 1_000,
            core_size: 2,
            core_integrity_ms: 30_000,
            power_ms: 1_500,
            sap_ms: 3_000,
            dark_ms: 20_000,
            shards_at_start: 6,
            shard_every_ms: 30_000,
            lancer_replan_ms: 500,
            guard_cells: 4,
            win: WinRules::default(),
            drones: [
                DroneSpec {
                    cost: 25_000,
                    hp: 60,
                    speed: 600,
                    reach: 96,
                    damage: 0,
                    flying: false,
                },
                DroneSpec {
                    cost: 45_000,
                    hp: 100,
                    speed: 800,
                    reach: 400,
                    damage: 80,
                    flying: false,
                },
                DroneSpec {
                    cost: 60_000,
                    hp: 80,
                    speed: 500,
                    reach: 96,
                    damage: 0,
                    flying: false,
                },
            ],
        }
    }
}

impl Ruleset {
    pub fn spec(&self, k: DroneKind) -> &DroneSpec {
        &self.drones[k.index()]
    }

    /// A duration in ms as a whole number of ticks (rounded up, at least 1
    /// for a nonzero duration).
    pub fn ticks(&self, ms: u32) -> u32 {
        (u64::from(ms) * u64::from(self.tick_hz)).div_ceil(1000) as u32
    }

    /// The part of a per-second amount that falls in tick `t`. Over any whole
    /// second the parts add up to exactly `per_sec`, at any tick rate.
    pub fn per_tick(&self, per_sec: i64, t: u32) -> i64 {
        let hz = i64::from(self.tick_hz);
        let k = i64::from(t % self.tick_hz);
        per_sec * (k + 1) / hz - per_sec * k / hz
    }

    /// Extra income per second for a share of the board, in permille.
    pub fn share_bonus(&self, share_permille: u32) -> i64 {
        let c = &self.share_income;
        for w in c.windows(2) {
            let ((s0, v0), (s1, v1)) = (w[0], w[1]);
            if share_permille <= s1 {
                let span = i64::from(s1 - s0).max(1);
                return v0 + (v1 - v0) * i64::from(share_permille - s0) / span;
            }
        }
        c.last().map_or(0, |&(_, v)| v)
    }

    pub fn hash(&self) -> u64 {
        let mut h = Fnv64::default();
        h.bytes(self.id.as_bytes());
        for v in [
            self.start_energy,
            self.base_income,
            self.upkeep,
            self.node_cost,
        ] {
            h.i64(v);
        }
        for &(s, v) in &self.share_income {
            h.u32(s);
            h.i64(v);
        }
        h.u16(self.core_size);
        for v in [
            self.tick_hz,
            self.core_integrity_ms,
            self.power_ms,
            self.sap_ms,
            self.dark_ms,
            self.shards_at_start,
            self.shard_every_ms,
            self.lancer_replan_ms,
            self.guard_cells,
            self.win.dominion_permille,
            self.win.dominion_hold_ms,
            self.win.time_limit_ms,
            self.win.stall_ms,
            self.win.stall_gain_permille,
            self.win.sudden_death_ms,
        ] {
            h.u32(v);
        }
        for d in &self.drones {
            h.i64(d.cost);
            for v in [d.hp, d.speed, d.reach, d.damage] {
                h.i32(v);
            }
            h.u8(u8::from(d.flying));
        }
        h.finish()
    }
}
