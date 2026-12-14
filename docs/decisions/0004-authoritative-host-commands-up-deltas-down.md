# 0004: Authoritative server inside the host client; commands up, deltas down

- **Status:** proposed

## Context

- Hosting is client-side: the player who creates the game hosts it.
  Dedicated servers are optional.
- 16+ players, some on phones and some on Wi-Fi.
- Late join, reconnect and (optionally) fog of war are wanted.

## Decision

- The **server is a library** (`net::server`). The hosting client runs it on
  its own thread. The host's own player connects to it through an in-process
  channel and goes through the same command path as everyone else. The
  headless `server` binary runs the same library.
- **Commands up:** clients send intents only ("place node at P", "spawn drone
  type T at C", "order drone D: hunt"), stamped with the client's last
  acknowledged tick. The server validates them, schedules them for the next
  tick and rejects illegal ones with a reason.
- **Deltas down:** at the **snapshot rate**, which is separate from the 60 Hz
  tick, the server sends each client the changes since that client's last
  acknowledged snapshot that it's allowed to see. The default rate is 30 Hz;
  the host can choose 60 Hz (good wired LAN) or 20 Hz (phone host, weak
  Wi-Fi). Each snapshot contains:
  - territory and node changes, all of them (they're small);
  - drones inside the client's interest area (all of them when fog is off),
    with exact positions (in sim units);
  - events (claims, explosions, alerts).

  Reliable ordered streams carry structural changes. Unreliable datagrams
  carry drone positions, superseded by newer ones. A full keyframe goes out on
  join, on reconnect and on request.
- Clients predict only cosmetics: drone interpolation and the node-placement
  preview, which uses `sim` code locally. The server is the only authority on
  game state.

## Alternatives

- **Deterministic lockstep (commands only).** Least bandwidth, but every
  client waits for the slowest. Late join needs a full re-sim. Fog of war
  leaks, because every client holds every state. A single desync breaks the
  match. That's a poor fit for 16 players on mixed devices.
- **Peer-to-peer.** No single authority, harder NAT traversal and much harder
  cheat prevention.

## Consequences

- The host needs more upload bandwidth and CPU, which caps phone hosts (ADR
  0007).
- The protocol carries state, so a spectator or a replay viewer is just
  another client.
