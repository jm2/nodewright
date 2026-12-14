// SPDX-License-Identifier: GPL-3.0-or-later
//! A client mirror fed through the encoded protocol must match the server's world.

use proto::{
    Deframer, DroneFrame, DroneView, Mirror, Publisher, ServerMsg, Structure, decode, encode, frame,
};
use sim::{DroneKind, NodeState, Ruleset, World, cell, pt};

fn assert_matches(m: &Mirror, w: &World) {
    for y in 0..=w.h {
        for x in 0..=w.w {
            let want = w.node(pt(x, y)).map(|n| {
                let st = match n.state {
                    NodeState::Unpowered => 0,
                    NodeState::Powered => 1,
                    NodeState::Dark => 2,
                };
                (n.owner, st)
            });
            let got = m.node(x, y).map(|n| (n.owner, n.state));
            assert_eq!(got, want, "node at ({x},{y})");
        }
    }
    for y in 0..w.h {
        for x in 0..w.w {
            assert_eq!(m.owner(x, y), w.owner(cell(x, y)), "cell ({x},{y})");
            assert_eq!(
                m.shards[m.cell_index(x, y)],
                w.shard_at(cell(x, y)),
                "shard ({x},{y})"
            );
        }
    }
    for p in &w.players {
        let v = &m.players[usize::from(p.id)];
        assert_eq!(
            (v.alive, v.energy, v.cells_owned, v.shards),
            (p.alive, p.energy, p.cells_owned, p.shards)
        );
    }
    assert_eq!(m.tick, w.tick);
}

/// Round-trip a message through bytes, as the network would.
fn wire(s: &Structure, key: bool) -> Structure {
    let msg = if key {
        ServerMsg::Keyframe(s.clone())
    } else {
        ServerMsg::Delta(s.clone())
    };
    match decode::<ServerMsg>(&encode(&msg)).unwrap() {
        ServerMsg::Keyframe(s) | ServerMsg::Delta(s) => s,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn mirrors_track_a_real_match_including_a_late_joiner() {
    let rules = Ruleset::default();
    let starts = sim::maps::ring_starts(16, 16, 3, rules.core_size);
    let mut world = World::new(rules, 16, 16, 11, &starts);
    let mut ais: Vec<ai::Expander> = (0..3).map(|p| ai::Expander::new(p, 11)).collect();
    let mut publisher = Publisher::new(&world);
    let mut early = Mirror::new(16, 16);
    early.apply_keyframe(&wire(&publisher.keyframe(&world), true));
    let mut late: Option<Mirror> = None;

    for t in 0..60 * 90 {
        let mut cmds = Vec::new();
        for a in &mut ais {
            for c in a.think(&world) {
                cmds.push((a.me, c));
            }
        }
        world.step(&cmds);
        publisher.collect_events(&world);
        if t % 2 == 1 {
            // A 30 Hz snapshot.
            let d = wire(&publisher.delta(&world), false);
            early.apply_delta(&d);
            if let Some(m) = late.as_mut() {
                m.apply_delta(&d);
            }
            if t == 60 * 40 + 1 {
                let mut m = Mirror::new(16, 16);
                m.apply_keyframe(&wire(&publisher.keyframe(&world), true));
                late = Some(m);
            }
            assert_matches(&early, &world);
        }
    }
    assert!(world.nodes().count() > 30, "the match should have grown");
    assert!(!early.events.is_empty());
    assert_matches(late.as_ref().unwrap(), &world);
}

fn dv(id: u32, x: u32) -> DroneView {
    DroneView {
        id,
        owner: 0,
        kind: 0,
        x,
        y: 0,
        hp: 255,
    }
}

#[test]
fn drone_frames_split_and_drop_only_on_a_complete_frame() {
    let mut m = Mirror::new(4, 4);
    m.apply_drones(DroneFrame {
        tick: 10,
        part: 0,
        parts: 1,
        drones: vec![dv(1, 0), dv(2, 0)],
    });
    assert_eq!(m.drones.len(), 2);
    // Tick 12 in two parts: part 0 has drone 1 only. Drone 2 must survive
    // until the frame is complete.
    m.apply_drones(DroneFrame {
        tick: 12,
        part: 0,
        parts: 2,
        drones: vec![dv(1, 1024)],
    });
    assert_eq!(m.drones.len(), 2);
    m.apply_drones(DroneFrame {
        tick: 12,
        part: 1,
        parts: 2,
        drones: vec![],
    });
    assert_eq!(
        m.drones.len(),
        1,
        "drone 2 is gone once tick 12 is complete"
    );
    // Interpolation runs between the samples either side (x 0 -> 1024 = one
    // cell).
    let t = m.drones[&1];
    let (x, _) = t.pos(11.0);
    assert!((x - 0.5).abs() < 1e-9);
    // A stale datagram is ignored.
    m.apply_drones(DroneFrame {
        tick: 11,
        part: 0,
        parts: 1,
        drones: vec![],
    });
    assert_eq!(m.drones.len(), 1);
}

#[test]
fn deframer_reassembles_split_and_joined_frames() {
    let a = frame(&ServerMsg::Refused {
        reason: "full".into(),
    });
    let b = frame(&ServerMsg::Refused {
        reason: "x".repeat(300),
    });
    let bytes: Vec<u8> = a.iter().chain(b.iter()).copied().collect();
    let mut d = Deframer::default();
    let mut got = Vec::new();
    for chunk in bytes.chunks(7) {
        d.push(chunk);
        while let Some(f) = d.next_frame().unwrap() {
            got.push(decode::<ServerMsg>(&f).unwrap());
        }
    }
    assert_eq!(got.len(), 2);
    assert_eq!(
        got[1],
        ServerMsg::Refused {
            reason: "x".repeat(300)
        }
    );
}

#[test]
fn preview_world_rebuilds_claims_drones_and_energy_from_the_mirror() {
    let rules = Ruleset::default();
    let mut world = World::new(rules.clone(), 12, 12, 1, &[cell(1, 1), cell(9, 9)]);
    world.force_drone(1, DroneKind::Lancer, cell(4, 7));
    let mut p = Publisher::new(&world);
    let mut m = Mirror::new(12, 12);
    m.apply_keyframe(&{
        p.delta(&world);
        p.keyframe(&world)
    });
    for f in Publisher::drone_frames(&world) {
        m.apply_drones(f);
    }
    let w = m.preview_world(rules).unwrap();
    assert_eq!(w.players[0].energy, world.players[0].energy);
    assert_eq!(w.drones.len(), 1);
    let d = &w.drones[0];
    assert_eq!(
        (d.owner, d.kind, d.pos),
        (1, DroneKind::Lancer, cell(4, 7).centre())
    );
    for y in 0..12 {
        for x in 0..12 {
            assert_eq!(w.owner(cell(x, y)), world.owner(cell(x, y)));
        }
    }
    assert_eq!(w.share_permille(0), world.share_permille(0));
}

#[test]
fn the_match_clock_and_sudden_death_reach_the_mirror() {
    let rules = Ruleset {
        win: sim::WinRules {
            stall_ms: 1000,
            sudden_death_ms: 2000,
            ..sim::WinRules::LAST_STANDING
        },
        ..Ruleset::default()
    };
    let mut w = World::new(rules, 12, 12, 7, &[cell(1, 1), cell(9, 9)]);
    let mut p = Publisher::new(&w);
    let mut m = Mirror::new(w.w, w.h);
    let through = |s: Structure, m: &mut Mirror| {
        let bytes = encode(&ServerMsg::Delta(s));
        let ServerMsg::Delta(s) = decode(&bytes).unwrap() else {
            panic!("not a delta")
        };
        m.apply_delta(&s);
    };
    through(p.delta(&w), &mut m);
    assert_eq!(m.clock.stall_at, w.stall_deadline());
    assert!(m.clock.stall_at.is_some() && m.clock.sudden_death_ends.is_none());
    while w.sudden_death_end().is_none() {
        w.step(&[]);
        p.collect_events(&w);
    }
    through(p.delta(&w), &mut m);
    let ends = w.sudden_death_end().unwrap();
    assert_eq!(
        (m.clock.stall_at, m.clock.sudden_death_ends),
        (None, Some(ends))
    );
    assert!(m.events.contains(&proto::EventView::SuddenDeath { ends }));
}

#[test]
fn drone_tracks_interpolate_over_their_history_and_guess_a_little_past_it() {
    let mut m = Mirror::new(8, 8);
    // Ticks 10, 12, 14, 16, 18 at x = 0, 20, 40, 60, 80: only the last
    // TRACK_LEN are kept.
    for k in 0..5u32 {
        m.apply_drones(DroneFrame {
            tick: 10 + 2 * k,
            part: 0,
            parts: 1,
            drones: vec![dv(1, 20 * k)],
        });
    }
    let t = m.drones[&1];
    assert_eq!(t.samples().len(), proto::TRACK_LEN);
    assert_eq!(t.samples()[0].0, 12);
    let x = |tick: f64| t.pos(tick).0 * 1024.0;
    // Inside the history: exact, whichever pair of samples it falls between.
    for (tick, want) in [(12.0, 20.0), (13.0, 30.0), (15.5, 55.0), (18.0, 80.0)] {
        assert!((x(tick) - want).abs() < 1e-9, "tick {tick}");
    }
    // Before it, hold at the oldest sample.
    assert!((x(5.0) - 20.0).abs() < 1e-9);
    // A late frame: carry on for one step's worth (2 ticks), then hold.
    assert!((x(19.0) - 90.0).abs() < 1e-9);
    assert!((x(25.0) - 100.0).abs() < 1e-9);
}

#[test]
fn a_full_drone_datagram_fits_a_typical_mtu() {
    // Generous bounds: two million drones made in a match, 127 players,
    // boards up to 2,000 cells across.
    let worst = DroneView {
        id: (1 << 21) - 1,
        owner: 127,
        kind: 2,
        x: 2000 * 1024,
        y: 2000 * 1024,
        hp: 255,
    };
    let f = DroneFrame {
        tick: u32::MAX,
        part: 0,
        parts: 1,
        drones: vec![worst; proto::DRONES_PER_DATAGRAM],
    };
    let n = encode(&f).len();
    assert!(n <= 1100, "{n} bytes");
}

#[test]
fn orders_cross_the_wire_and_reach_the_mirror() {
    use proto::{ClientMsg, Cmd};
    for at in [Some(pt(5, 6)), None] {
        let c = sim::Command::Focus {
            kind: DroneKind::Sapper,
            at,
        };
        let wire = Cmd::from_sim(c);
        let bytes = encode(&ClientMsg::Command(wire));
        let ClientMsg::Command(back) = decode(&bytes).unwrap() else {
            panic!("not a command")
        };
        assert_eq!(back.to_sim(), Some(c));
    }
    let mut w = World::new(Ruleset::default(), 8, 8, 1, &[cell(1, 1), cell(5, 5)]);
    let mut p = Publisher::new(&w);
    let mut m = Mirror::new(w.w, w.h);
    let order = sim::Command::Focus {
        kind: DroneKind::Lancer,
        at: Some(pt(4, 4)),
    };
    w.step(&[(1, order)]);
    m.apply_delta(&p.delta(&w));
    assert_eq!(m.players[1].focus, [None, Some((4, 4)), None]);
}
