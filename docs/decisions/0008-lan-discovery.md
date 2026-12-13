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

## Consequences

Three join paths cover home networks, venues that block multicast, and
mixed desktop/phone groups. The QR path needs camera permission on mobile.
