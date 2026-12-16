# 0008: LAN discovery: mDNS, QR code, manual address

- **Status:** proposed

## Decision

- **mDNS/DNS-SD:** the host advertises `_nodewright._udp` with
  TXT records for:
  - protocol major version;
  - game name;
  - players and slots;
  - ruleset id;
  - certificate fingerprint.
- **Desktop and Android:** a Rust mDNS crate.
  - Android needs a Wi-Fi multicast lock, or `NsdManager` via JNI.
- **iOS:** use the system Bonjour API (`NWBrowser`/`NWListener`) through a
  small shim. Raw multicast sockets on iOS need a special Apple entitlement,
  while Bonjour needs only the local-network usage description and the
  service type declared in `Info.plist`.
- **QR code:** the host screen shows a QR code with the address, port and
  certificate fingerprint. Phones scan it with the camera. It also works where
  multicast is blocked (guest Wi-Fi).
- **Manual:** IP and port entry, with a short "join code" form that encodes
  the address.

## Implementation notes (2026-12-13)

- The advert's open-seat count leaves out seats the host's own players take
  (`ServerConfig::reserved_seats`).
- When no seat is open (the lobby is full, or the match has started) the
  advert is withdrawn, so browsers only list games they can join. If a seat
  opens again it is announced under a fresh instance name.
- The count isn't updated in place: with `mdns-sd` 0.22, registering over our
  own live record on a host with several interfaces reads as a name conflict,
  and the game shows up twice under two names. The menu shows each game's
  seat total, not a live count of open seats.
- Joiners see the `name` property, so the daemon's own conflict renames
  (a " (2)" suffix on the instance or host name) don't reach the player.

## Implementation notes (2026-12-16)

- Android: the client takes the Wi-Fi multicast lock through JNI
  (`WifiManager.createMulticastLock`, crates/client/src/android.rs), not
  `NsdManager`, so desktop and Android share the `mdns-sd` code. It's held
  only while the Join page (or `--discover`) is browsing or a game hosted
  on the LAN is open, as Android advises, since it keeps the Wi-Fi radio
  from filtering multicast.

## Consequences

Three join paths cover home networks, venues that block multicast, and
mixed desktop/phone groups. The QR path needs camera permission on mobile.
