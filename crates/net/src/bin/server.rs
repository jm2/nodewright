// SPDX-License-Identifier: GPL-3.0-or-later
//! nodewright-server [--port P] [--humans N] [--ai N] [--size S] [--seed X] [--snapshot-hz HZ]
//!                   [--name NAME] [--no-advertise] [--start-delay MS]
//!
//! A headless host. It runs the same server library a hosting client
//! embeds, waits until every human seat is filled, plays the match and exits
//! when it's over.

use std::time::Duration;

use net::{SeatKind, ServerConfig};

fn main() {
    let mut cfg = ServerConfig {
        advertise: true,
        ..ServerConfig::default()
    };
    let (mut port, mut humans, mut ais) = (net::DEFAULT_PORT, 2usize, 0usize);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        let mut used = 2;
        match args[i].as_str() {
            "--port" => port = v.parse().expect("port"),
            "--humans" => humans = v.parse().expect("humans"),
            "--ai" => ais = v.parse().expect("ai"),
            "--size" => {
                cfg.w = v.parse().expect("size");
                cfg.h = cfg.w;
            }
            "--seed" => cfg.seed = v.parse().expect("seed"),
            "--snapshot-hz" => cfg.snapshot_hz = v.parse().expect("snapshot hz"),
            "--name" => cfg.name = v,
            "--start-delay" => cfg.start_delay_ms = v.parse().expect("start delay"),
            "--no-advertise" => {
                cfg.advertise = false;
                used = 1;
            }
            a => panic!("unknown argument {a}"),
        }
        i += used;
    }
    cfg.seats = std::iter::repeat_n(SeatKind::Human, humans)
        .chain(std::iter::repeat_n(SeatKind::Ai, ais))
        .collect();
    cfg.bind = Some(std::net::SocketAddr::from(([0, 0, 0, 0], port)));
    let server = net::start(cfg.clone()).unwrap_or_else(|e| {
        eprintln!("can't start: {e}");
        std::process::exit(1);
    });
    let addr = server.addr.expect("bound");
    let fp = server.fingerprint.expect("certificate");
    println!(
        "Hosting \"{}\" on port {}: {humans} human seat(s), {ais} AI",
        cfg.name,
        addr.port()
    );
    println!(
        "Certificate fingerprint {} (full: {})",
        fp.short(),
        fp.to_hex()
    );
    if cfg.advertise {
        println!("Advertised on the LAN as _nodewright._udp");
    }
    // Watch the game as a spectator would: via a local link that holds no seat.
    while !server.finished() {
        std::thread::sleep(Duration::from_millis(200));
    }
}
