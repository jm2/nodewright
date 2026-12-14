// SPDX-License-Identifier: GPL-3.0-or-later
//! balance [--size N] [--players P] [--seeds K] [--seed0 S] [--secs T] [--rotate all|R] [--threads J]
//!         [--mode last|dominion|timed|endless] [--dominion PERMILLE[:SECS]] [--limit SECS]
//!         [--stall SECS[:SUDDEN_SECS]] [--ai PROFILE[,PROFILE...]]
//!
//! `--ai` gives each player id an AI profile in turn, such as
//! `--ai hard,easy` or `--ai normal-raider,normal-turtle` (default: normal).
//! With `--rotate all`, the win rates by player id are then win rates by
//! profile.
//!
//! `--mode` picks a preset from `sim::WinRules`; the other win flags then
//! adjust it. `--stall 0` turns the stalemate breaker off.
//!
//! Runs many AI-vs-AI matches headlessly, in parallel, and prints:
//! - win rates by player id and by start position;
//! - match length and timeouts;
//! - how often the early share leader goes on to win, and comebacks.
//!
//! With `--rotate all`, each seed is played once per rotation of the starts
//! (player i gets start (i + r) mod P). That separates advantages tied to a
//! player's id (processing order) from those tied to where it starts.

// Percentages in the report are the only floats; the sim itself stays integer.
#![allow(clippy::float_arithmetic)]

use std::sync::Mutex;

struct Opts {
    size: u16,
    players: u16,
    seeds: u64,
    seed0: u64,
    secs: u32,
    rotations: Vec<u16>,
    threads: usize,
    rules: sim::Ruleset,
    ais: Vec<ai::Profile>,
}

/// What one match tells us.
struct Outcome {
    rotation: u16,
    /// Winning player id, or None on timeout / mutual destruction.
    winner: Option<u16>,
    by: Option<sim::WinBy>,
    secs: u32,
    /// When sudden death started, in seconds.
    sudden_at: Option<u32>,
    /// Share (permille) per player, sampled once per second.
    shares: Vec<Vec<u16>>,
}

fn parse() -> Opts {
    let mut o = Opts {
        size: 12,
        players: 2,
        seeds: 64,
        seed0: 1,
        secs: 1200,
        rotations: vec![0],
        threads: std::thread::available_parallelism().map_or(4, |n| n.get()),
        rules: sim::Ruleset::default(),
        ais: vec![ai::Profile::default()],
    };
    let mut rotate_all = false;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i + 1 < args.len() {
        let v = &args[i + 1];
        match args[i].as_str() {
            "--size" => o.size = v.parse().expect("size"),
            "--players" => o.players = v.parse().expect("players"),
            "--seeds" => o.seeds = v.parse().expect("seeds"),
            "--seed0" => o.seed0 = v.parse().expect("seed0"),
            "--secs" => o.secs = v.parse().expect("secs"),
            "--threads" => o.threads = v.parse().expect("threads"),
            "--mode" => {
                o.rules.win = match v.as_str() {
                    "last" => sim::WinRules::LAST_STANDING,
                    "dominion" => sim::WinRules::DOMINION,
                    "timed" => sim::WinRules::TIMED,
                    "endless" => sim::WinRules::ENDLESS,
                    m => panic!("unknown mode {m}"),
                }
            }
            "--dominion" => {
                let (p, s) = v.split_once(':').unwrap_or((v, "30"));
                o.rules.win.dominion_permille = p.parse().expect("dominion permille");
                o.rules.win.dominion_hold_ms = s.parse::<u32>().expect("dominion secs") * 1000;
            }
            "--limit" => o.rules.win.time_limit_ms = v.parse::<u32>().expect("limit secs") * 1000,
            "--stall" => {
                let sd = o.rules.win.sudden_death_ms / 1000;
                let (st, sd) = v.split_once(':').map_or((v.as_str(), sd), |(a, b)| {
                    (a, b.parse().expect("sudden death secs"))
                });
                o.rules.win.stall_ms = st.parse::<u32>().expect("stall secs") * 1000;
                o.rules.win.sudden_death_ms = sd * 1000;
            }
            "--ai" => {
                o.ais = v
                    .split(',')
                    .map(|p| ai::Profile::parse(p).unwrap_or_else(|| panic!("unknown AI {p}")))
                    .collect()
            }
            "--rotate" if v == "all" => rotate_all = true,
            "--rotate" => o.rotations = vec![v.parse().expect("rotate")],
            a => panic!("unknown argument {a}"),
        }
        i += 2;
    }
    if rotate_all {
        o.rotations = (0..o.players).collect();
    }
    o
}

fn play(o: &Opts, seed: u64, rotation: u16) -> Outcome {
    let rules = o.rules.clone();
    let hz = rules.tick_hz;
    let base = sim::maps::ring_starts(o.size, o.size, o.players, rules.core_size);
    let n = usize::from(o.players);
    let starts: Vec<_> = (0..n)
        .map(|i| base[(i + usize::from(rotation)) % n])
        .collect();
    let mut shares: Vec<Vec<u16>> = vec![Vec::new(); n];
    let mut sudden_at = None;
    let profiles: Vec<ai::Profile> = (0..n).map(|i| o.ais[i % o.ais.len()]).collect();
    let world = ai::run_match_with(
        rules,
        o.size,
        o.size,
        &starts,
        &profiles,
        seed,
        o.secs * hz,
        |w| {
            if sudden_at.is_none() && w.sudden_death_end().is_some() {
                sudden_at = Some(w.tick / hz);
            }
            if w.tick % hz == 0 {
                for (p, s) in shares.iter_mut().enumerate() {
                    s.push(w.share_permille(p as u16) as u16);
                }
            }
        },
    );
    Outcome {
        rotation,
        winner: world.winner(),
        by: world.result.map(|r| r.1),
        secs: world.tick / hz,
        sudden_at,
        shares,
    }
}

/// The player with the largest share at second `t` (None on a tie or if the match was over).
fn leader(o: &Outcome, t: usize) -> Option<u16> {
    let mut best: Option<(u16, u16)> = None;
    let mut tie = false;
    for (p, s) in o.shares.iter().enumerate() {
        let v = *s.get(t)?;
        match best {
            Some((_, b)) if v == b => tie = true,
            Some((_, b)) if v < b => {}
            _ => {
                best = Some((p as u16, v));
                tie = false;
            }
        }
    }
    if tie { None } else { best.map(|b| b.0) }
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 {
        "-".into()
    } else {
        format!("{:5.1}%", 100.0 * a as f64 / b as f64)
    }
}

fn main() {
    let o = parse();
    let jobs: Vec<(u64, u16)> = (o.seed0..o.seed0 + o.seeds)
        .flat_map(|s| o.rotations.iter().map(move |&r| (s, r)))
        .collect();
    let next = Mutex::new(0usize);
    let results = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..o.threads.min(jobs.len()).max(1) {
            sc.spawn(|| {
                loop {
                    let j = {
                        let mut g = next.lock().unwrap();
                        let j = *g;
                        *g += 1;
                        j
                    };
                    let Some(&(seed, rot)) = jobs.get(j) else {
                        break;
                    };
                    let out = play(&o, seed, rot);
                    results.lock().unwrap().push(out);
                }
            });
        }
    });
    let rs = results.into_inner().unwrap();
    let n = usize::from(o.players);
    let total = rs.len();
    let decided: Vec<&Outcome> = rs.iter().filter(|r| r.winner.is_some()).collect();

    println!(
        "{} matches: {}x{} board, {} players, seeds {}..{}, rotations {:?}, cap {} s",
        total,
        o.size,
        o.size,
        o.players,
        o.seed0,
        o.seed0 + o.seeds - 1,
        o.rotations,
        o.secs
    );
    println!(
        "decided {} ({}), timeouts {}",
        decided.len(),
        pct(decided.len(), total),
        total - decided.len()
    );
    let win = o.rules.win;
    let count = |b: sim::WinBy| decided.iter().filter(|r| r.by == Some(b)).count();
    println!(
        "won by: last standing {}, dominion {}, time {}, sudden death {}",
        count(sim::WinBy::LastStanding),
        count(sim::WinBy::Dominion),
        count(sim::WinBy::Time),
        count(sim::WinBy::SuddenDeath),
    );
    println!(
        "  (dominion {}‰ for {} s, limit {} s, stall {} s at {}‰ steps, sudden death {} s)",
        win.dominion_permille,
        win.dominion_hold_ms / 1000,
        win.time_limit_ms / 1000,
        win.stall_ms / 1000,
        win.stall_gain_permille,
        win.sudden_death_ms / 1000
    );
    let mut starts: Vec<u32> = rs.iter().filter_map(|r| r.sudden_at).collect();
    starts.sort_unstable();
    if !starts.is_empty() {
        let q = |f: usize| starts[(starts.len() - 1) * f / 100];
        println!(
            "sudden death reached in {} ({}): started p10 {} s, median {} s, p90 {} s",
            starts.len(),
            pct(starts.len(), total),
            q(10),
            q(50),
            q(90)
        );
    }

    println!("\nwins by player id (processing order) and by start position:");
    println!("  slot   by id          by start");
    for k in 0..n {
        let by_id = decided
            .iter()
            .filter(|r| r.winner == Some(k as u16))
            .count();
        let by_start = decided
            .iter()
            .filter(|r| {
                r.winner
                    .is_some_and(|w| (usize::from(w) + usize::from(r.rotation)) % n == k)
            })
            .count();
        println!(
            "  {k:>4}   {by_id:>4} {}   {by_start:>4} {}   {}",
            pct(by_id, decided.len()),
            pct(by_start, decided.len()),
            o.ais[k % o.ais.len()].name()
        );
    }

    let mut lens: Vec<u32> = decided.iter().map(|r| r.secs).collect();
    lens.sort_unstable();
    if !lens.is_empty() {
        let q = |f: usize| lens[(lens.len() - 1) * f / 100];
        println!(
            "\nmatch length (decided): p10 {} s, median {} s, p90 {} s, max {} s",
            q(10),
            q(50),
            q(90),
            q(100)
        );
    }

    println!("\nearly leader goes on to win (decided matches, ties excluded):");
    for t in [30usize, 60, 120, 180, 300] {
        let (mut n_lead, mut won) = (0, 0);
        for r in &decided {
            if r.secs as usize > t
                && let Some(l) = leader(r, t)
            {
                n_lead += 1;
                won += usize::from(r.winner == Some(l));
            }
        }
        println!("  at {t:>3} s: {won:>4}/{n_lead:<4} {}", pct(won, n_lead));
    }

    // Comeback: the winner trailed the leader by at least 5 points of board share at half time.
    let mut comebacks = 0;
    for r in &decided {
        let half = (r.secs / 2) as usize;
        let w = usize::from(r.winner.unwrap());
        let Some(&ws) = r.shares[w].get(half) else {
            continue;
        };
        let best = r
            .shares
            .iter()
            .filter_map(|s| s.get(half))
            .copied()
            .max()
            .unwrap_or(0);
        if best >= ws + 50 {
            comebacks += 1;
        }
    }
    println!(
        "\ncomebacks (winner was >=5 pts of share behind at half time): {comebacks} {}",
        pct(comebacks, decided.len())
    );
}
