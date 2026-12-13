# Nodewright

An open-source real-time territory game on a lattice: grow a network of
nodes, close loops to claim cells, and field drones to power, defend and
break territory. It's a spiritual successor to a 1997 Mac game, written
clean-room from observed play. See [docs/mechanics.md](docs/mechanics.md) for
what we learned about the original, and [docs/design.md](docs/design.md) for
what we're building.

Status: early prototype. Working so far:
- `crates/sim`: the headless rules simulation.
- `crates/ai`: a scripted AI.
- `crates/tools`: a match runner with an ASCII view, and the balance runner.
- `crates/proto`: the wire protocol and the client's world mirror.
- `crates/net`: the authoritative server, QUIC links and LAN discovery.

The graphical client (`crates/client`, Bevy) is in progress.

```sh
cargo test                       # rules and determinism tests
cargo run --release --bin simrun -- --size 12 --players 2 --seed 3
cargo run --release --bin balance -- --seeds 256 --rotate all   # AI-vs-AI stats, see docs/balance.md
cargo run --release --bin nodewright-server -- --humans 2 --ai 2  # headless LAN host
cargo test -p net --test discovery -- --ignored                   # mDNS check (needs multicast)
```

Building the networking needs cmake and a C compiler (for aws-lc-rs).

- Design: [docs/design.md](docs/design.md)
- Decisions: [docs/decisions/](docs/decisions/README.md)
- Open questions about the original: [docs/open-questions.md](docs/open-questions.md)
- Research tooling: [research/tooling.md](research/tooling.md)

License: GPL-3.0-or-later (see [LICENSE](LICENSE) and ADR 0001).
