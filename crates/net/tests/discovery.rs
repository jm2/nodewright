// SPDX-License-Identifier: GPL-3.0-or-later
//! mDNS needs a multicast-capable network, which CI often lacks:
//! `cargo test -p net --test discovery -- --ignored`.

use std::time::{Duration, Instant};

use net::{SeatKind, ServerConfig};

#[test]
#[ignore]
fn a_hosted_game_shows_up_on_the_lan_with_its_fingerprint() {
    let name = format!("Discovery test {}", std::process::id());
    let server = net::start(ServerConfig {
        name: name.clone(),
        seats: vec![SeatKind::Human, SeatKind::Ai],
        bind: Some("0.0.0.0:0".parse().unwrap()),
        advertise: true,
        ..ServerConfig::default()
    })
    .unwrap();
    let mut browser = net::discovery::Browser::new().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    let found = loop {
        if let Some(f) = browser.poll().into_iter().find(|f| f.info.name == name) {
            break Some(f);
        }
        if Instant::now() > end {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let f = found.expect("the advert is seen within 10 s");
    assert_eq!(f.info.fingerprint, server.fingerprint);
    assert_eq!((f.info.free, f.info.seats), (1, 2));
    assert!(
        f.addrs
            .iter()
            .any(|a| a.port() == server.addr.unwrap().port())
    );
}
