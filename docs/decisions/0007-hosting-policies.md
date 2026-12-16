# 0007: Hosting: host leaving, phone hosts, fairness, reconnect, NAT

- **Status:** proposed

## Host leaving mid-game

- **v1:** no live migration. The server sends periodic snapshots (every
  30 s) with a command-log tail to every client. If the host leaves on
  purpose, it can **hand off**: the host picks a successor; everyone keeps the
  last snapshot, the successor resumes the server from it, and the others
  reconnect to the successor's address (already known through discovery).
  If the host crashes, the remaining players get "host lost". Any of them can
  **resume from the last snapshot** as the new host, losing at most 30 s.
- **Later:** automatic migration using the same mechanism with an agreed
  successor order. Determinism (ADR 0003) lets the new host replay the
  command tail it already received.
- With fog of war, snapshots hold hidden information, so they're encrypted to
  the successor only. Fog games may simply not support resume at first.

## Phone as host

Allowed. The host's device class sets the default limits (for example, phone:
up to 8 players and 64×64 boards; desktop: no preset limit). Players can
override them with a warning. Phone OSes suspend background apps, so the host
pauses the match when the app is backgrounded. On iOS this pause is mandatory.

## Host advantage

The host's commands go through the same queue and the same tick scheduling
as everyone else's. An optional **input delay equaliser** (off by default on
LAN) adds a fixed delay to all commands, matched to the slowest player's round
trip, up to a cap. The host gets no extra information beyond what the
spectator/fog rules allow, since its client uses the same filtered delta
stream.

## Reconnect

Clients get a session token at join. On disconnect, the player's drones keep
their standing orders for a grace period (60 s by default). On reconnect, the
token restores the seat, the server sends a full keyframe and play resumes.
After the grace period, an AI can take over the seat, or the player is
removed (a lobby setting).

## Internet play (later)

- The protocol doesn't change; only how peers find and reach each other.
- Steps, in order:
  1. Manual address plus port forwarding (works on day one).
  2. A small open-source **rendezvous service** for lobby listing, with QUIC
     UDP hole punching.
  3. A **relay** fallback (the rendezvous service forwarding QUIC packets) for
     symmetric NATs.
- QUIC connection migration covers a phone switching networks.

## Implementation notes (2026-12-16)

- Pausing is built: `ServerHandle::set_paused` stops the game loop's
  ticks (so the match clocks, which count ticks, stop too) and resumes
  from the moment it's called, without catching up. The lobby message
  carries `paused`, so every client can say why play stopped; commands
  sent meanwhile are refused (`Rejected` with reason `Paused`) rather than
  queued, so nobody can line up moves to land together at the resume.
- The client pauses a match it hosts on Bevy's `AppLifecycle::WillSuspend`
  (the app gets one more frame after it) and resumes on `WillResume`.
  Desktops don't send these. A solo match pauses the same way, since it
  runs on the app's own server.
- Phone limits are built as a warning, not a cap: on a touch screen, the
  Skirmish and Host pages warn once a match is set up for more than 8
  players or a board over 64×64 (`PHONE_PLAYERS`, `PHONE_BOARD` in the
  client's menu). The defaults are within both.
- Reconnecting is built. The welcome carries a random 128-bit seat token;
  a `Hello` that shows it again gets that seat back, with a fresh keyframe,
  even from a new connection while the server still holds the old one (a
  phone that changed networks: the old connection is closed). A token the
  server doesn't know is refused ("That game has ended."), not given a
  free seat. Without a token, a dropped seat can still be rejoined under
  the same name (an app that was restarted).
- A seat whose player drops mid-match is shown as away. After the grace
  period (`ServerConfig::grace_ms`, 60 s), or at once if they left on
  purpose, an AI (the default profile) stands in until they come back
  (`stand_in`; off leaves the seat idle, drones keeping their orders).
  The lobby message's seats carry `away` and `stand_in`, and the
  standings show "(away)" or "(AI)". Removing the player instead of an
  AI standing in isn't built: it needs a resign command in the rules.
- The client tells a lost connection (the host stopped answering, or
  forgot the connection: `LinkEvent::Lost`) from one that was ended or
  refused (`Closed`). Lost mid-match, it says "Reconnecting..." and tries
  again every 2 s with the token, for up to 2 minutes. So a remote player
  whose phone froze the app, or whose host's app was frozen, gets back in
  when both are running again. The host's own player never disconnects.
- A deliberate leave now waits (up to a second, in the background) for
  the host to acknowledge it before closing, or it could read as a drop.
