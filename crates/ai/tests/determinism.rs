// SPDX-License-Identifier: GPL-3.0-or-later
//! The same seed and the same commands must give the same state hash.

#[test]
fn same_seed_same_hash() {
    let a = ai::run_match(16, 16, 4, 42, 3000, |_| {});
    let b = ai::run_match(16, 16, 4, 42, 3000, |_| {});
    assert_eq!(a.state_hash(), b.state_hash());
    assert_eq!(a.tick, b.tick);
}

#[test]
fn hash_trace_is_stable_tick_by_tick() {
    let mut ta = Vec::new();
    let mut tb = Vec::new();
    ai::run_match(12, 12, 2, 9, 1500, |w| ta.push(w.state_hash()));
    ai::run_match(12, 12, 2, 9, 1500, |w| tb.push(w.state_hash()));
    assert_eq!(ta, tb);
}

#[test]
fn different_seeds_diverge() {
    let a = ai::run_match(16, 16, 4, 1, 3000, |_| {});
    let b = ai::run_match(16, 16, 4, 2, 3000, |_| {});
    assert_ne!(a.state_hash(), b.state_hash());
}

#[test]
fn sixteen_players_run() {
    let w = ai::run_match(64, 64, 16, 5, 2400, |_| {});
    assert_eq!(w.players.len(), 16);
    assert!(w.players.iter().filter(|p| p.alive).count() >= 1);
}

#[test]
fn ground_drones_stay_out_of_rival_claims_in_real_matches() {
    for seed in 1..=4 {
        ai::run_match(16, 16, 4, seed, 4000, |w| {
            for d in &w.drones {
                let o = w.owner(d.pos.cell());
                assert!(
                    o.is_none() || o == Some(d.owner),
                    "seed {seed} tick {}: drone {} in a rival cell",
                    w.tick,
                    d.id
                );
            }
        });
    }
}
