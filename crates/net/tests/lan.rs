// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end: real QUIC on loopback, a real-time server, protocol mirrors.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use net::{Fingerprint, Link, LinkEvent, SeatKind, ServerConfig, ServerHandle};
use proto::{ClientMsg, Cmd, Lobby, Mirror, SeatToken, ServerMsg};

struct Client {
    link: Box<dyn Link>,
    mirror: Option<Mirror>,
    you: Option<u16>,
    token: Option<SeatToken>,
    lobby: Option<Lobby>,
    closed: Option<String>,
    fingerprint: Option<Fingerprint>,
    rejected: Vec<String>,
}

impl Client {
    fn new(link: Box<dyn Link>) -> Client {
        Client {
            link,
            mirror: None,
            you: None,
            token: None,
            lobby: None,
            closed: None,
            fingerprint: None,
            rejected: Vec::new(),
        }
    }
    fn remote(addr: SocketAddr, pin: Option<Fingerprint>, name: &str) -> Client {
        Client::new(Box::new(net::connect(addr, pin, name)))
    }
    fn pump(&mut self) {
        while let Some(e) = self.link.try_recv() {
            match e {
                LinkEvent::Connected { fingerprint } => self.fingerprint = fingerprint,
                LinkEvent::Msg(ServerMsg::Welcome(w)) => {
                    self.you = Some(w.you);
                    self.token = Some(w.token);
                    self.mirror = Some(Mirror::new(w.w, w.h));
                }
                LinkEvent::Msg(ServerMsg::Keyframe(s)) => {
                    self.mirror.as_mut().unwrap().apply_keyframe(&s)
                }
                LinkEvent::Msg(ServerMsg::Delta(s)) => {
                    self.mirror.as_mut().unwrap().apply_delta(&s)
                }
                LinkEvent::Msg(ServerMsg::Lobby(l)) => self.lobby = Some(l),
                LinkEvent::Msg(ServerMsg::Rejected { reason, .. }) => self.rejected.push(reason),
                LinkEvent::Msg(ServerMsg::Refused { reason })
                | LinkEvent::Closed(reason)
                | LinkEvent::Lost(reason) => {
                    self.closed.get_or_insert(reason);
                }
                LinkEvent::Drones(f) => {
                    if let Some(m) = self.mirror.as_mut() {
                        m.apply_drones(f);
                    }
                }
            }
        }
    }
    fn started(&self) -> bool {
        self.lobby.as_ref().is_some_and(|l| l.started)
    }
    fn send(&mut self, c: Cmd) {
        self.link.send(ClientMsg::Command(c));
    }
}

/// Pump every client until `cond` holds or `secs` pass.
fn wait(
    clients: &mut [&mut Client],
    secs: u64,
    mut cond: impl FnMut(&[&mut Client]) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for c in clients.iter_mut() {
            c.pump();
        }
        if cond(clients) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn host(seats: Vec<SeatKind>) -> ServerHandle {
    host_with(ServerConfig {
        seats,
        ..ServerConfig::default()
    })
}

fn host_with(cfg: ServerConfig) -> ServerHandle {
    net::start(ServerConfig {
        w: 12,
        h: 12,
        bind: Some("127.0.0.1:0".parse().unwrap()),
        advertise: false,
        start_delay_ms: 100,
        ..cfg
    })
    .expect("server starts")
}

/// The seat as the lobby shows it: (away, AI standing in).
fn seat_state(c: &Client, seat: u16) -> Option<(bool, bool)> {
    let s = c.lobby.as_ref()?.seats.get(usize::from(seat))?;
    Some((s.away, s.stand_in))
}

#[test]
fn two_clients_play_over_quic_on_loopback() {
    let server = host(vec![SeatKind::Human, SeatKind::Human]);
    let (addr, fp) = (server.addr.unwrap(), server.fingerprint.unwrap());
    let mut a = Client::remote(addr, Some(fp), "Ada");
    let mut b = Client::remote(addr, None, "Bo");
    assert!(
        wait(&mut [&mut a, &mut b], 10, |c| c.iter().all(|c| c.started())),
        "both join and the match starts"
    );
    assert_eq!(
        b.fingerprint,
        Some(fp),
        "trust-on-first-use reports the host's certificate"
    );
    let (ya, yb) = (a.you.unwrap(), b.you.unwrap());
    assert_ne!(ya, yb);
    let (mut a, mut b) = if ya == 0 { (a, b) } else { (b, a) }; // `a` plays seat 0, core at (1,1)

    // Seat 0 extends its core by a node and sends a rigger to power it.
    a.send(Cmd::PlaceNode { x: 4, y: 1 });
    a.send(Cmd::Spawn {
        kind: 0,
        x: 2,
        y: 2,
    });
    // Seat 1 tries an illegal placement far from its own nodes.
    b.send(Cmd::PlaceNode { x: 0, y: 0 });
    let powered = |c: &Client| {
        c.mirror
            .as_ref()
            .unwrap()
            .node(4, 1)
            .is_some_and(|n| n.owner == 0 && n.state == 1)
    };
    assert!(
        wait(&mut [&mut a, &mut b], 20, |c| c.iter().all(|c| powered(c))),
        "both clients see the node powered"
    );
    assert!(
        a.mirror
            .as_ref()
            .unwrap()
            .drones
            .values()
            .any(|d| d.owner == 0),
        "the rigger arrives by datagram"
    );
    assert!(
        b.mirror
            .as_ref()
            .unwrap()
            .drones
            .values()
            .any(|d| d.owner == 0)
    );
    assert_eq!(b.rejected, vec!["NotAdjacent".to_string()]);

    // Seat 0 drops and rejoins under the same name: it gets its seat back,
    // with a new token, so a name never yields a token that still works.
    let old_token = a.token;
    drop(a);
    std::thread::sleep(Duration::from_millis(300));
    let mut again = Client::remote(addr, Some(fp), if ya == 0 { "Ada" } else { "Bo" });
    assert!(wait(&mut [&mut again], 10, |c| c[0]
        .mirror
        .as_ref()
        .is_some_and(|m| m.tick > 0)));
    assert_eq!(again.you, Some(0));
    assert!(again.token.is_some() && again.token != old_token);
    assert!(
        powered(&again),
        "the keyframe brings the rejoiner up to date"
    );
}

#[test]
fn full_games_and_wrong_certificates_are_refused() {
    let server = host(vec![SeatKind::Human, SeatKind::AI]);
    let addr = server.addr.unwrap();
    let mut a = Client::remote(addr, server.fingerprint, "Ada");
    assert!(wait(&mut [&mut a], 10, |c| c[0].you.is_some()));
    let mut full = Client::remote(addr, server.fingerprint, "Late");
    assert!(wait(&mut [&mut full], 10, |c| c[0].closed.is_some()));
    assert_eq!(full.closed.as_deref(), Some("The game is full."));
    let mut wrong = Client::remote(addr, Some(Fingerprint([7; 32])), "Eve");
    assert!(wait(&mut [&mut wrong], 10, |c| c[0].closed.is_some()));
    assert!(
        wrong.closed.as_ref().unwrap().contains("doesn't match"),
        "{:?}",
        wrong.closed
    );
}

#[test]
fn the_host_plays_locally_beside_a_remote_player() {
    let server = host(vec![SeatKind::Human, SeatKind::Human]);
    let mut me = Client::new(Box::new(server.join_local("Host")));
    let mut them = Client::remote(server.addr.unwrap(), server.fingerprint, "Guest");
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| c.started())));
    assert_eq!((me.you, them.you), (Some(0), Some(1)));
    let lobby = me.lobby.clone().unwrap();
    let names: Vec<&str> = lobby.seats.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Host", "Guest"]);
    // Both see the game advance.
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c.iter().all(|c| c
        .mirror
        .as_ref()
        .unwrap()
        .tick
        > 60)));
}

#[test]
fn a_paused_match_stands_still_and_refuses_commands() {
    let server = host(vec![SeatKind::Human, SeatKind::Human]);
    let mut me = Client::new(Box::new(server.join_local("Host")));
    let mut them = Client::remote(server.addr.unwrap(), server.fingerprint, "Guest");
    let tick = |c: &Client| c.mirror.as_ref().map_or(0, |m| m.tick);
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| c.started() && tick(c) > 0)));

    // The host's app goes to the background: everyone hears of it.
    server.set_paused(true);
    let paused = |c: &Client| c.lobby.as_ref().is_some_and(|l| l.paused);
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| paused(c))));
    // Let anything already sent arrive, then check the clock stands still.
    wait(&mut [&mut me, &mut them], 1, |_| false);
    let at = tick(&them);
    them.send(Cmd::PlaceNode { x: 0, y: 0 });
    wait(&mut [&mut me, &mut them], 1, |_| false);
    assert_eq!(tick(&them), at, "no ticks pass while paused");
    assert_eq!(them.rejected, vec![net::PAUSED.to_string()]);

    // Back in the foreground: play carries on from where it stopped.
    server.set_paused(false);
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| !paused(c) && tick(c) > at)));
    assert!(
        tick(&them) < at + 60 * 3,
        "the pause isn't caught up afterwards"
    );
}

#[test]
fn a_player_who_leaves_gets_their_seat_back_from_an_ai_stand_in() {
    let server = host(vec![SeatKind::Human, SeatKind::Human]);
    let (addr, fp) = (server.addr.unwrap(), server.fingerprint.unwrap());
    let mut me = Client::new(Box::new(server.join_local("Host")));
    let mut them = Client::remote(addr, Some(fp), "Guest");
    let tick = |c: &Client| c.mirror.as_ref().map_or(0, |m| m.tick);
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| c.started() && tick(c) > 0)));
    let (seat, token) = (them.you.unwrap(), them.token.unwrap());
    assert_ne!(token, [0; 16]);

    // They leave on purpose: an AI plays their seat straight away.
    drop(them);
    assert!(
        wait(&mut [&mut me], 10, |c| seat_state(c[0], seat)
            == Some((true, true))),
        "the seat is away with an AI standing in"
    );

    // Their token brings them back to the same seat, mid-match.
    let mut back = Client::new(Box::new(net::reconnect(addr, fp, "Guest", token)));
    assert!(wait(&mut [&mut me, &mut back], 10, |c| c[1].started()
        && tick(c[1]) > 0
        && seat_state(c[0], seat) == Some((false, false))));
    assert_eq!(back.you, Some(seat));
    assert_eq!(back.token, Some(token), "the seat keeps its token");
    assert!(back.closed.is_none());
}

#[test]
fn a_dropped_player_gets_an_ai_after_the_grace_period() {
    let server = host_with(ServerConfig {
        seats: vec![SeatKind::Human, SeatKind::Human],
        grace_ms: 600,
        ..ServerConfig::default()
    });
    let mut me = Client::new(Box::new(server.join_local("Host")));
    let mut them = Client::new(Box::new(server.join_local("Guest")));
    assert!(wait(&mut [&mut me, &mut them], 10, |c| c
        .iter()
        .all(|c| c.started())));
    let seat = them.you.unwrap();

    // The connection drops (a local link going is not a Leave).
    let gone = Instant::now();
    drop(them);
    assert!(wait(&mut [&mut me], 10, |c| seat_state(c[0], seat)
        == Some((true, false))));
    assert!(
        wait(&mut [&mut me], 10, |c| seat_state(c[0], seat)
            == Some((true, true))),
        "an AI stands in once the grace period is over"
    );
    assert!(gone.elapsed() >= Duration::from_millis(600));
}

#[test]
fn a_token_takes_its_seat_over_from_a_stale_connection_and_strangers_are_refused() {
    let server = host(vec![SeatKind::Human, SeatKind::Human]);
    let (addr, fp) = (server.addr.unwrap(), server.fingerprint.unwrap());
    let mut me = Client::new(Box::new(server.join_local("Host")));
    let mut old = Client::remote(addr, Some(fp), "Guest");
    assert!(wait(&mut [&mut me, &mut old], 10, |c| c
        .iter()
        .all(|c| c.started())));
    let (seat, token) = (old.you.unwrap(), old.token.unwrap());

    // The server still thinks the old connection is fine (say the phone
    // changed networks); the token wins, and the old one is closed.
    let mut new = Client::new(Box::new(net::reconnect(addr, fp, "Guest", token)));
    assert!(wait(&mut [&mut old, &mut new], 10, |c| c[0]
        .closed
        .is_some()
        && c[1].started()));
    assert_eq!(new.you, Some(seat));

    // A token this game never gave out gets no seat, even a free one.
    let mut stranger = Client::new(Box::new(net::reconnect(addr, fp, "Eve", [7; 16])));
    assert!(wait(&mut [&mut stranger], 10, |c| c[0].closed.is_some()));
    assert_eq!(
        stranger.closed.as_deref(),
        Some("That game has ended, or your seat in it was taken back by name.")
    );
    assert!(stranger.you.is_none());
}
