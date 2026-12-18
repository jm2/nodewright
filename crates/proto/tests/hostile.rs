// SPDX-License-Identifier: GPL-3.0-or-later
//! What a hostile peer can send can't hang, crash or balloon the other end:
//! a client takes a host's numbers with care, and a host refuses frames no
//! client needs.

use proto::{
    ClientMsg, Deframer, DroneFrame, DroneView, MAX_BOARD, MAX_CLIENT_FRAME, MAX_DRONES, Mirror,
    PlayerView, Structure, Welcome, WinView, frame,
};
use sim::Ruleset;

fn player(id: u16, core: (u16, u16)) -> PlayerView {
    PlayerView {
        id,
        alive: true,
        energy: 0,
        integrity: 0,
        cells_owned: 0,
        shards: 0,
        core,
        focus: [None; 3],
    }
}

fn welcome(w: u16, h: u16, tick_hz: u32) -> Welcome {
    Welcome {
        major: proto::PROTOCOL_MAJOR,
        minor: proto::PROTOCOL_MINOR,
        you: 0,
        ruleset_id: "x".into(),
        ruleset_hash: 0,
        w,
        h,
        tick_hz,
        snapshot_hz: 30,
        win: WinView::from_sim(Ruleset::default().win),
        token: [0; 16],
    }
}

#[test]
fn a_welcome_for_a_board_too_large_to_mirror_is_refused() {
    assert!(welcome(16, 16, 60).check().is_ok());
    assert!(welcome(MAX_BOARD, MAX_BOARD, 60).check().is_ok());
    assert!(welcome(u16::MAX, u16::MAX, 60).check().is_err());
    assert!(welcome(0, 16, 60).check().is_err());
    assert!(welcome(16, 16, 0).check().is_err());
}

#[test]
fn keyframe_runs_past_the_board_stop_at_its_end() {
    let mut m = Mirror::new(4, 4);
    let k = Structure {
        cells: vec![(3, Some(1)), (u32::MAX, Some(0)), (u32::MAX, None)],
        ..Structure::default()
    };
    let t = std::time::Instant::now();
    m.apply_keyframe(&k);
    assert!(t.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(m.owner(2, 0), Some(1));
    assert_eq!(m.owner(3, 0), Some(0));
    assert_eq!(m.owner(3, 3), Some(0));
}

#[test]
fn a_preview_needs_players_it_can_place() {
    let rules = Ruleset::default;
    let mut m = Mirror::new(16, 16);
    let mut k = Structure {
        players: vec![player(0, (2, 2)), player(1, (12, 12))],
        ..Structure::default()
    };
    m.apply_keyframe(&k);
    assert!(m.preview_world(rules()).is_some());

    // An id the list doesn't reach, or a core off the board: no preview,
    // rather than an index out of bounds.
    k.players = vec![player(7, (2, 2))];
    m.apply_keyframe(&k);
    assert!(m.preview_world(rules()).is_none());
    k.players = vec![player(0, (40, 2))];
    m.apply_keyframe(&k);
    assert!(m.preview_world(rules()).is_none());

    // Claims, nodes and drones of players that don't exist count as nobody's.
    k.players = vec![player(0, (2, 2))];
    k.cells = vec![(1, Some(300)), (255, None)];
    m.apply_keyframe(&k);
    m.apply_drones(DroneFrame {
        tick: 1,
        part: 0,
        parts: 1,
        drones: vec![DroneView {
            id: 1,
            owner: 9,
            kind: 0,
            x: 0,
            y: 0,
            hp: 255,
        }],
    });
    let w = m.preview_world(rules()).expect("a preview");
    assert_eq!(w.owner(sim::cell(0, 0)), None);
    assert!(w.drones.is_empty());
}

#[test]
fn drone_frames_cant_grow_the_mirror_without_bound() {
    let mut m = Mirror::new(8, 8);
    let frame = |tick, first: u32| DroneFrame {
        tick,
        part: 0,
        parts: u16::MAX,
        drones: (first..first + 80)
            .map(|id| DroneView {
                id,
                owner: 0,
                kind: 0,
                x: 0,
                y: 0,
                hp: 255,
            })
            .collect(),
    };
    // Parts of a frame that never completes, and more drones than any match.
    for i in 0..(MAX_DRONES as u32 / 80 + 10) {
        m.apply_drones(frame(1, i * 80));
    }
    assert!(m.drones.len() <= MAX_DRONES);
}

#[test]
fn a_host_reads_only_small_frames_from_a_client() {
    let hello = frame(&ClientMsg::Hello {
        major: proto::PROTOCOL_MAJOR,
        minor: proto::PROTOCOL_MINOR,
        build: "0.0.1".into(),
        name: "Ada".into(),
        resume: None,
    });
    let mut d = Deframer::with_limit(MAX_CLIENT_FRAME);
    d.push(&hello);
    assert!(d.next_frame().unwrap().is_some());

    // A frame header announcing more than the limit is refused at once,
    // before its body is buffered.
    let mut d = Deframer::with_limit(MAX_CLIENT_FRAME);
    d.push(&(MAX_CLIENT_FRAME as u32 + 1).to_le_bytes());
    assert!(d.next_frame().is_err());
}
