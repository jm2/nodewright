// SPDX-License-Identifier: GPL-3.0-or-later
//! Rules tests. The capture and adjacency cases mirror experiments confirmed
//! in the original (docs/mechanics.md §2).

use sim::world::ring;
use sim::{Cell, Command, DroneKind, Event, NodeState, Reject, Ruleset, WinRules, World, cell, pt};

/// 12x12 board: player 0's 2x2 core at (1,1), player 1's at (9,9).
fn world() -> World {
    World::new(Ruleset::default(), 12, 12, 7, &[cell(1, 1), cell(9, 9)])
}

fn owned(w: &World, who: u16) -> Vec<Cell> {
    let mut v = Vec::new();
    for y in 0..w.h {
        for x in 0..w.w {
            if w.owner(cell(x, y)) == Some(who) {
                v.push(cell(x, y));
            }
        }
    }
    v
}

/// Run the world for `secs` seconds of game time.
fn run_secs(w: &mut World, secs: u32) {
    for _ in 0..secs * w.rules.tick_hz {
        w.step(&[]);
    }
}

fn power_all(w: &mut World, who: u16, pts: &[(u16, u16)]) {
    for &(x, y) in pts {
        w.force_node(pt(x, y), who, NodeState::Powered);
    }
    w.update_claims();
}

#[test]
fn cores_start_claimed() {
    let w = world();
    assert_eq!(
        owned(&w, 0),
        vec![cell(1, 1), cell(2, 1), cell(1, 2), cell(2, 2)]
    );
    assert_eq!(owned(&w, 1).len(), 4);
}

#[test]
fn nodes_need_an_orthogonal_neighbour() {
    let mut w = world();
    // The core ring of player 0 spans points (1..=3, 1..=3).
    assert_eq!(w.check(0, Command::PlaceNode { at: pt(4, 1) }), Ok(()));
    assert_eq!(
        w.check(0, Command::PlaceNode { at: pt(4, 4) }),
        Err(Reject::NotAdjacent),
        "diagonal"
    );
    assert_eq!(
        w.check(0, Command::PlaceNode { at: pt(5, 1) }),
        Err(Reject::NotAdjacent),
        "two steps"
    );
    assert_eq!(
        w.check(0, Command::PlaceNode { at: pt(2, 2) }),
        Ok(()),
        "interior point of own core"
    );
    assert_eq!(
        w.check(0, Command::PlaceNode { at: pt(3, 3) }),
        Err(Reject::Occupied)
    );
    // Chains: an unpowered node counts as a neighbour.
    w.apply(0, Command::PlaceNode { at: pt(4, 1) }).unwrap();
    assert_eq!(w.check(0, Command::PlaceNode { at: pt(5, 1) }), Ok(()));
}

#[test]
fn e1_full_boundary_without_centre_captures() {
    let mut w = world();
    // 2x2 block of cells (5..7, 5..7): 8 boundary points, centre (6,6) left empty.
    power_all(
        &mut w,
        0,
        &[
            (5, 5),
            (6, 5),
            (7, 5),
            (7, 6),
            (7, 7),
            (6, 7),
            (5, 7),
            (5, 6),
        ],
    );
    for c in [cell(5, 5), cell(6, 5), cell(5, 6), cell(6, 6)] {
        assert_eq!(w.owner(c), Some(0));
    }
}

#[test]
fn e2_corners_alone_do_not_capture() {
    let mut w = world();
    power_all(&mut w, 0, &[(5, 5), (7, 5), (7, 7), (5, 7), (6, 7)]);
    assert_eq!(owned(&w, 0).len(), 4, "only the core");
}

#[test]
fn single_cell_from_four_corners() {
    let mut w = world();
    power_all(&mut w, 0, &[(6, 6), (7, 6), (6, 7), (7, 7)]);
    assert_eq!(w.owner(cell(6, 6)), Some(0));
}

#[test]
fn e3_l_shape_captures_without_any_full_rectangle() {
    let mut w = world();
    // 3x3 block at (5..8, 5..8) minus its top-right cell (7,5): 12 boundary points.
    let boundary = [
        (5, 5),
        (6, 5),
        (7, 5),
        (7, 6),
        (8, 6),
        (8, 7),
        (8, 8),
        (7, 8),
        (6, 8),
        (5, 8),
        (5, 7),
        (5, 6),
    ];
    power_all(&mut w, 0, &boundary);
    let got: Vec<Cell> = owned(&w, 0).into_iter().filter(|c| c.x >= 5).collect();
    assert_eq!(got.len(), 8);
    assert_eq!(w.owner(cell(7, 5)), None);
}

#[test]
fn knocking_out_one_boundary_node_releases_the_region() {
    let mut w = world();
    let b = ring(cell(5, 5), 2);
    for p in &b {
        w.force_node(*p, 0, NodeState::Powered);
    }
    w.update_claims();
    assert_eq!(owned(&w, 0).len(), 8);
    w.force_node(pt(7, 6), 0, NodeState::Dark);
    w.update_claims();
    assert_eq!(owned(&w, 0).len(), 4);
}

#[test]
fn rival_cells_inside_a_loop_keep_their_owner() {
    let mut w = world();
    // Player 1 owns cell (6,6); player 0 then encloses the 3x3 block around it.
    power_all(&mut w, 1, &[(6, 6), (7, 6), (6, 7), (7, 7)]);
    assert_eq!(w.owner(cell(6, 6)), Some(1));
    for p in ring(cell(5, 5), 3) {
        w.force_node(p, 0, NodeState::Powered);
    }
    w.update_claims();
    assert_eq!(w.owner(cell(6, 6)), Some(1));
    assert_eq!(w.owner(cell(5, 5)), Some(0));
}

#[test]
fn board_edge_is_not_a_wall() {
    let mut w = world();
    // A "U" of nodes open to the top edge of the board does not enclose.
    power_all(&mut w, 0, &[(4, 0), (4, 1), (5, 1), (6, 1), (6, 0)]);
    assert_eq!(w.owner(cell(4, 0)), None);
    assert_eq!(w.owner(cell(5, 0)), None);
    // Nodes on the edge itself do close it.
    power_all(&mut w, 0, &[(5, 0)]);
    assert_eq!(w.owner(cell(4, 0)), Some(0));
    assert_eq!(w.owner(cell(5, 0)), Some(0));
}

#[test]
fn rigger_powers_placed_nodes_and_claims_follow() {
    let mut w = world();
    // Extend the core one column right: points (4,1), (4,2), (4,3).
    for p in [pt(4, 1), pt(4, 2), pt(4, 3)] {
        w.apply(0, Command::PlaceNode { at: p }).unwrap();
    }
    w.apply(
        0,
        Command::Spawn {
            kind: DroneKind::Rigger,
            at: cell(1, 1),
        },
    )
    .unwrap();
    run_secs(&mut w, 20);
    assert_eq!(w.owner(cell(3, 1)), Some(0));
    assert_eq!(w.owner(cell(3, 2)), Some(0));
}

#[test]
fn sapper_knocks_out_a_rival_node_and_the_core_drains() {
    let rules = Ruleset {
        core_integrity_ms: 2_500,
        ..Ruleset::default()
    };
    let mut w = World::new(rules, 8, 8, 3, &[cell(1, 1), cell(5, 5)]);
    w.players[0].energy = 1_000_000;
    w.apply(
        0,
        Command::Spawn {
            kind: DroneKind::Sapper,
            at: cell(1, 1),
        },
    )
    .unwrap();
    let mut eliminated = false;
    for _ in 0..100 * w.rules.tick_hz {
        w.step(&[]);
        if !w.players[1].alive {
            eliminated = true;
            break;
        }
    }
    assert!(eliminated, "player 1 should lose their core");
    assert!(w.players[0].alive);
    assert_eq!(owned(&w, 1).len(), 0);
}

#[test]
fn lancer_destroys_a_rival_drone() {
    let mut w = world();
    w.players[0].energy = 1_000_000;
    w.players[1].energy = 1_000_000;
    // An idle rival rigger standing on neutral ground.
    w.force_drone(1, DroneKind::Rigger, cell(6, 6));
    w.apply(
        0,
        Command::Spawn {
            kind: DroneKind::Lancer,
            at: cell(1, 1),
        },
    )
    .unwrap();
    run_secs(&mut w, 50);
    assert!(w.drones.iter().all(|d| d.owner == 0));
}

#[test]
fn income_rises_with_share_with_diminishing_returns() {
    let r = Ruleset::default();
    let b = |s| r.share_bonus(s);
    assert_eq!(b(0), 0);
    assert!(b(100) > b(50) && b(500) > b(250) && b(1000) > b(500));
    // Concave: each extra 10% is worth less than the one before.
    assert!(b(100) - b(0) > b(600) - b(500));
}

#[test]
fn rejected_commands_change_nothing() {
    let w = world();
    let before = w.state_hash();
    let rej = w.check(
        0,
        Command::Spawn {
            kind: DroneKind::Lancer,
            at: cell(9, 9),
        },
    );
    assert_eq!(rej, Err(Reject::NotOwnCell));
    assert_eq!(before, w.state_hash());
}

#[test]
fn drones_inside_their_own_claim_are_safe_from_ground_lancers() {
    let mut w = world();
    w.players[0].energy = 1_000_000;
    w.force_drone(1, DroneKind::Rigger, cell(9, 9)); // inside player 1's core
    w.apply(
        0,
        Command::Spawn {
            kind: DroneKind::Lancer,
            at: cell(1, 1),
        },
    )
    .unwrap();
    run_secs(&mut w, 50);
    assert_eq!(w.drones.iter().filter(|d| d.owner == 1).count(), 1);
}

#[test]
fn ground_drones_never_enter_rival_claims() {
    let mut w = world();
    // Player 0 owns a wall of cells at x = 5..7, y = 0..12 (full height),
    // splitting the board; player 1's sapper must not cross it.
    for y in 0..=12 {
        for x in 5..=7 {
            w.force_node(pt(x, y), 0, NodeState::Powered);
        }
    }
    w.update_claims();
    assert_eq!(w.owner(cell(5, 6)), Some(0));
    w.force_drone(1, DroneKind::Sapper, cell(10, 6));
    w.force_drone(1, DroneKind::Lancer, cell(9, 5));
    w.force_drone(0, DroneKind::Rigger, cell(2, 8)); // bait on the far side
    for _ in 0..75 * w.rules.tick_hz {
        w.step(&[]);
        for d in w.drones.iter().filter(|d| d.owner == 1) {
            let o = w.owner(d.pos.cell());
            assert!(
                o.is_none() || o == Some(1),
                "drone {} entered a rival cell at {:?}",
                d.id,
                d.pos.cell()
            );
        }
    }
}

#[test]
fn closing_a_loop_destroys_rival_drones_inside() {
    let mut w = world();
    let victim = w.force_drone(1, DroneKind::Lancer, cell(6, 6));
    let own = w.force_drone(0, DroneKind::Rigger, cell(6, 5));
    for p in ring(cell(5, 5), 3) {
        w.force_node(p, 0, NodeState::Powered);
    }
    w.update_claims();
    assert!(
        !w.drones.iter().any(|d| d.id == victim),
        "rival drone should be destroyed"
    );
    assert!(w.drones.iter().any(|d| d.id == own), "own drone survives");
}

#[test]
fn claiming_a_cell_collects_its_shard() {
    let rules = Ruleset {
        shards_at_start: 0,
        shard_every_ms: 0,
        ..Ruleset::default()
    };
    let mut w = World::new(rules, 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    w.force_shard(cell(6, 6));
    assert!(w.shard_at(cell(6, 6)));
    power_all(&mut w, 0, &[(6, 6), (7, 6), (6, 7), (7, 7)]);
    assert!(!w.shard_at(cell(6, 6)));
    assert_eq!(w.players[0].shards, 1);
}

#[test]
fn shards_appear_over_time_on_neutral_cells() {
    let rules = Ruleset {
        shards_at_start: 2,
        shard_every_ms: 5_000,
        ..Ruleset::default()
    };
    let mut w = World::new(rules, 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    let count = |w: &World| {
        (0..12)
            .flat_map(|y| (0..12).map(move |x| cell(x, y)))
            .filter(|&c| w.shard_at(c))
            .count()
    };
    assert_eq!(count(&w), 2);
    run_secs(&mut w, 15);
    assert_eq!(count(&w), 5);
}

#[test]
fn per_second_rates_are_exact_at_any_tick_rate() {
    for hz in [20, 30, 60, 144] {
        let r = Ruleset {
            tick_hz: hz,
            ..Ruleset::default()
        };
        for per_sec in [1, 7, 100, 2_000, 12_345] {
            let total: i64 = (0..hz * 3).map(|t| r.per_tick(per_sec, t)).sum();
            assert_eq!(total, per_sec * 3, "hz {hz} rate {per_sec}");
        }
    }
}

#[test]
fn same_match_length_in_seconds_at_20_and_60_hz() {
    // Income over 10 s matches across tick rates.
    for hz in [20, 60] {
        let rules = Ruleset {
            tick_hz: hz,
            shards_at_start: 0,
            ..Ruleset::default()
        };
        let mut w = World::new(rules, 12, 12, 1, &[cell(1, 1), cell(9, 9)]);
        let e0 = w.players[0].energy;
        run_secs(&mut w, 10);
        let share = w.share_permille(0);
        let expect = 10 * (w.rules.base_income + w.rules.share_bonus(share));
        assert_eq!(w.players[0].energy - e0, expect, "hz {hz}");
    }
}

#[test]
fn released_cells_inside_a_rival_loop_are_claimed_at_once() {
    let mut w = world();
    // Player 1's cell (6,6) sits inside player 0's 3x3 loop.
    power_all(&mut w, 1, &[(6, 6), (7, 6), (6, 7), (7, 7)]);
    for p in ring(cell(5, 5), 3) {
        w.force_node(p, 0, NodeState::Powered);
    }
    w.update_claims();
    assert_eq!(w.owner(cell(6, 6)), Some(1));
    // Knock out one of player 1's nodes: its cell is released and, being
    // inside player 0's walls, becomes player 0's in the same tick.
    w.force_node(pt(6, 6), 1, NodeState::Dark);
    w.step(&[]);
    assert_eq!(w.owner(cell(6, 6)), Some(0));
}

#[test]
fn simultaneous_placements_alternate_between_players() {
    // Both players can reach point (6,4); whoever acts first this tick gets it.
    let contest = |skip: u32| {
        let mut w = world();
        w.force_node(pt(5, 4), 0, NodeState::Powered);
        w.force_node(pt(7, 4), 1, NodeState::Powered);
        for _ in 0..skip {
            w.step(&[]);
        }
        let at = pt(6, 4);
        // The order of the command list doesn't matter, only the tick.
        let rejected = w.step(&[
            (1, Command::PlaceNode { at }),
            (0, Command::PlaceNode { at }),
        ]);
        assert_eq!(rejected.len(), 1);
        assert_eq!(rejected[0].2, Reject::Occupied);
        w.node(at).unwrap().owner
    };
    assert_eq!(contest(0), 0);
    assert_eq!(contest(1), 1);
    assert_eq!(contest(2), 0);
}

/// Player 0 also claims the 3x3 block at (5,5): 13 cells (90‰) against player 1's 4 (27‰).
fn lopsided(rules: Ruleset) -> World {
    let mut w = World::new(rules, 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    for p in ring(cell(5, 5), 3) {
        w.force_node(p, 0, NodeState::Powered);
    }
    w.update_claims();
    assert_eq!((w.share_permille(0), w.share_permille(1)), (90, 27));
    w
}

#[test]
fn dominion_needs_the_share_held_for_the_whole_time() {
    let rules = Ruleset {
        win: WinRules {
            dominion_permille: 50,
            dominion_hold_ms: 1000,
            ..WinRules::default()
        },
        ..Ruleset::default()
    };
    let mut w = lopsided(rules);
    for _ in 0..59 {
        w.step(&[]);
    }
    assert_eq!(w.result, None);
    w.step(&[]);
    assert_eq!(w.result, Some((Some(0), sim::WinBy::Dominion)));
}

#[test]
fn time_limit_goes_to_the_largest_share_and_a_tie_plays_on() {
    let rules = Ruleset {
        win: WinRules {
            time_limit_ms: 2000,
            ..WinRules::default()
        },
        ..Ruleset::default()
    };
    let mut w = lopsided(rules.clone());
    run_secs(&mut w, 2);
    assert_eq!(w.result, Some((Some(0), sim::WinBy::Time)));

    let mut tied = World::new(rules, 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    run_secs(&mut tied, 3);
    assert_eq!(tied.result, None);
}

#[test]
fn a_finished_match_rejects_commands_and_stands_still() {
    let rules = Ruleset {
        win: WinRules {
            time_limit_ms: 1000,
            ..WinRules::default()
        },
        ..Ruleset::default()
    };
    let mut w = lopsided(rules);
    run_secs(&mut w, 1);
    assert!(w.result.is_some());
    let (tick, hash) = (w.tick, w.state_hash());
    let rejected = w.step(&[(1, Command::PlaceNode { at: pt(8, 9) })]);
    assert_eq!(rejected[0].2, Reject::MatchOver);
    assert_eq!((w.tick, w.state_hash()), (tick, hash));
}

fn stalling(stall_ms: u32, sudden_death_ms: u32) -> Ruleset {
    Ruleset {
        win: WinRules {
            stall_ms,
            stall_gain_permille: 10,
            sudden_death_ms,
            ..WinRules::default()
        },
        ..Ruleset::default()
    }
}

#[test]
fn a_stalemate_starts_sudden_death_and_the_largest_share_wins_it() {
    let mut w = lopsided(stalling(2000, 1000));
    let mut steps = 0;
    while w.sudden_death_end().is_none() {
        w.step(&[]);
        steps += 1;
        assert!(steps <= 121, "no sudden death after {steps} ticks");
    }
    assert!(steps >= 120, "sudden death after only {steps} ticks");
    assert_eq!(w.stall_deadline(), None);
    let ends = w.sudden_death_end().unwrap();
    assert!(w.events.contains(&Event::SuddenDeath { ends }));
    for _ in 0..59 {
        w.step(&[]);
    }
    assert_eq!(w.result, None);
    w.step(&[]);
    assert_eq!(w.result, Some((Some(0), sim::WinBy::SuddenDeath)));
}

#[test]
fn gaining_ground_puts_off_the_stalemate() {
    let mut w = World::new(stalling(2000, 1000), 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    run_secs(&mut w, 1);
    let first = w.stall_deadline().expect("stall clock runs");
    // Player 0 claims nine more cells (62‰): ground gained, so the clock restarts.
    for p in ring(cell(5, 5), 3) {
        w.force_node(p, 0, NodeState::Powered);
    }
    w.update_claims();
    w.step(&[]);
    let later = w.stall_deadline().expect("stall clock runs");
    assert!(later > first, "{later} > {first}");
    // A gain under the step doesn't count.
    w.force_owner(cell(0, 11), Some(1));
    w.step(&[]);
    assert_eq!(w.stall_deadline(), Some(later));
}

#[test]
fn a_tie_at_the_end_of_sudden_death_plays_on() {
    let mut w = World::new(stalling(1000, 1000), 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    run_secs(&mut w, 3);
    assert!(w.sudden_death_end().is_some());
    assert_eq!(w.result, None);
}

#[test]
fn a_stall_of_zero_never_starts_sudden_death() {
    let mut w = World::new(stalling(0, 1000), 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    run_secs(&mut w, 5);
    assert_eq!((w.stall_deadline(), w.sudden_death_end()), (None, None));
}

/// 16x16, three players: 0 at (1,1), a near rival 1 at (6,1) and a far rival
/// 2 at (12,12).
fn three() -> World {
    let mut w = World::new(
        Ruleset::default(),
        16,
        16,
        5,
        &[cell(1, 1), cell(6, 1), cell(12, 12)],
    );
    w.players[0].energy = 1_000_000;
    w
}

fn target_owner(w: &World, id: u32) -> Option<u16> {
    let d = w.drones.iter().find(|d| d.id == id)?;
    match d.target? {
        sim::world::Target::Node(p) => w.node(p).map(|n| n.owner),
        _ => None,
    }
}

#[test]
fn sappers_go_for_the_nearest_node_unless_focused_elsewhere() {
    let mut w = three();
    let id = w.force_drone(0, DroneKind::Sapper, cell(1, 1));
    w.step(&[]);
    assert_eq!(target_owner(&w, id), Some(1), "unfocused: the near rival");

    let order = Command::Focus {
        kind: DroneKind::Sapper,
        at: Some(pt(13, 13)),
    };
    w.step(&[(0, order)]);
    assert_eq!(
        w.players[0].focus[DroneKind::Sapper.index()],
        Some(pt(13, 13))
    );
    assert_eq!(target_owner(&w, id), Some(2), "focused on the far core");

    let clear = Command::Focus {
        kind: DroneKind::Sapper,
        at: None,
    };
    w.step(&[(0, clear)]);
    assert_eq!(
        target_owner(&w, id),
        Some(1),
        "cleared: back to the nearest"
    );
}

#[test]
fn focused_lancers_guard_their_post_and_only_fight_near_it() {
    let mut w = three();
    let prey = w.force_drone(1, DroneKind::Rigger, cell(8, 8));
    let order = |at| Command::Focus {
        kind: DroneKind::Lancer,
        at: Some(at),
    };
    w.step(&[(0, order(pt(2, 12)))]);
    let lancer = w.force_drone(0, DroneKind::Lancer, cell(2, 2));
    run_secs(&mut w, 30);
    let at = w.drones.iter().find(|d| d.id == lancer).unwrap().pos;
    assert!(
        at.dist2(pt(2, 12).pos()) <= 1024 * 1024,
        "waits at its post: {at:?}"
    );
    assert!(
        w.drones.iter().any(|d| d.id == prey),
        "ignores a rival far from it"
    );

    // Move the post next to the rival: now it's fair game.
    w.step(&[(0, order(pt(8, 10)))]);
    run_secs(&mut w, 30);
    assert!(
        !w.drones.iter().any(|d| d.id == prey),
        "engages near its post"
    );
}

#[test]
fn focus_points_must_be_on_the_board_and_cost_nothing() {
    let mut w = three();
    let off = Command::Focus {
        kind: DroneKind::Rigger,
        at: Some(pt(17, 3)),
    };
    assert_eq!(w.check(0, off), Err(Reject::OutOfBoard));
    let on = Command::Focus {
        kind: DroneKind::Rigger,
        at: Some(pt(16, 16)),
    };
    let before = w.players[0].energy;
    w.apply(0, on).unwrap();
    assert_eq!(w.players[0].energy, before);
    assert_ne!(
        three().state_hash(),
        w.state_hash(),
        "orders are game state"
    );
}
