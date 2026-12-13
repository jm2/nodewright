# Architecture decision records

One file per decision: `NNNN-short-title.md`. Each record has a status:

- *proposed*: drafted, not yet agreed with the owner;
- *accepted*;
- *superseded by NNNN*.

| # | Decision | Status |
|---|---|---|
| [0001](0001-license-gpl-3-or-later.md) | License: GPL-3.0-or-later, with an app-store permission | accepted (license); proposed (exception) |
| [0002](0002-rust-workspace-engine-agnostic-sim.md) | Rust workspace with an engine-agnostic simulation crate | proposed |
| [0003](0003-deterministic-fixed-tick-sim.md) | Fixed 60 Hz tick, integer math, seeded, data-driven simulation | proposed (60 Hz accepted) |
| [0004](0004-authoritative-host-commands-up-deltas-down.md) | Authoritative server in the host client; commands up, deltas down | proposed |
| [0005](0005-transport-quic-with-websocket-fallback.md) | Transport: QUIC (quinn), with WebSocket fallback | proposed |
| [0006](0006-protocol-versioning-and-ruleset-at-join.md) | Protocol versioning; ruleset sent at join | proposed |
| [0007](0007-hosting-policies.md) | Hosting: host leaving, phone host, fairness, reconnect, NAT | proposed |
| [0008](0008-lan-discovery.md) | LAN discovery: mDNS, QR code, manual address | proposed |
| [0009](0009-client-engine.md) | Client engine: Bevy for now, Godot as fallback | accepted |
| [0010](0010-no-fixed-player-limit.md) | No fixed player limit; 16+ players at launch | accepted (owner requirement) |
| [0011](0011-render-decoupled-high-refresh.md) | Rendering decoupled from the sim; high refresh rate, rich visuals | goal accepted; approach proposed |
