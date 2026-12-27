// SPDX-License-Identifier: GPL-3.0-or-later
//! nodewright-server [--port P] [--humans N] [--ai N] [--level easy|normal|hard]
//!                   [--size S] [--seed X] [--snapshot-hz HZ]
//!
//!                   [--name NAME] [--no-advertise] [--start-delay MS]
//!                   [--grace SECS] [--no-stand-in]
//!
//! AI seats play at `--level` (default normal), each with a style picked
//! from the seed. A player whose connection drops keeps their seat: after
//! `--grace` seconds (default 60) an AI plays it until they reconnect,
//! unless `--no-stand-in` leaves it idle.
//!
//! A headless host. It runs the same server library a hosting client
//! embeds, waits until every human seat is filled, plays the match and exits
//! when it's over.

use std::time::Duration;

use net::{SeatKind, ServerConfig};

const USAGE: &str =
    "usage: nodewright-server [--port P] [--humans N] [--ai N] [--level easy|normal|hard]
                         [--size S] [--seed X] [--snapshot-hz HZ] [--name NAME]
                         [--no-advertise] [--start-delay MS] [--grace SECS] [--no-stand-in]";

fn main() {
    let mut cfg = ServerConfig {
        advertise: true,
        ..ServerConfig::default()
    };
    let (mut port, mut humans, mut ais) = (net::DEFAULT_PORT, 2usize, 0usize);
    let mut level = ai::Level::Normal;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        let mut used = 2;
        match args[i].as_str() {
            "--port" => port = v.parse().expect("port"),
            "--humans" => humans = v.parse().expect("humans"),
            "--ai" => ais = v.parse().expect("ai"),
            "--level" => {
                level = ai::Level::ALL
                    .into_iter()
                    .find(|l| l.name().eq_ignore_ascii_case(&v))
                    .expect("level: easy, normal or hard")
            }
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
            "--grace" => {
                let secs: u32 = v.parse().expect("grace seconds");
                cfg.grace_ms = secs.saturating_mul(1000);
            }
            "--no-stand-in" => {
                cfg.stand_in = false;
                used = 1;
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            a => {
                eprintln!("unknown option {a}\n{USAGE}");
                std::process::exit(2);
            }
        }
        i += used;
    }
    cfg.seats = std::iter::repeat_n(SeatKind::Human, humans)
        .chain(ai::Profile::mixed(level, cfg.seed, ais).map(SeatKind::Ai))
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
        println!(
            "Advertised on the LAN as _nodewright._udp and UDP {}",
            net::discovery::DISCOVERY_PORT
        );
    }
    if let Some(w) = &server.discovery_warning {
        eprintln!("warning: {w}");
    }
    let addrs: Vec<String> = server
        .lan_addrs()
        .into_iter()
        .map(net::discovery::address_text)
        .collect();
    if !addrs.is_empty() {
        println!(
            "Players can pick it from Join LAN game, or join by address: {}",
            addrs.join(", ")
        );
    }
    // Watch the game as a spectator would: via a local link that holds no seat.
    while !server.finished() {
        std::thread::sleep(Duration::from_millis(200));
    }
}
