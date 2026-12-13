# 0005: Transport: QUIC via quinn, with WebSocket fallback

- **Status:** proposed

## Context

We need both reliable ordered streams and unreliable datagrams (ADR 0004),
encryption, and connection migration (phones moving between Wi-Fi networks),
on every platform. Some networks block UDP, and a browser client may come
later.

## Decision

- **Primary:** QUIC through `quinn`, a pure-Rust implementation with no
  platform dependencies. Each session uses:
  - one bidirectional stream for control and commands;
  - one unidirectional stream from the server for reliable world deltas;
  - QUIC datagrams (RFC 9221) for drone positions.
- **TLS:** the host generates a self-signed certificate per session. Its
  fingerprint is shared through discovery (mDNS TXT record or QR code) and
  pinned by joiners, so there's no CA. Manual entry by IP uses
  trust-on-first-use with a visible fingerprint.
- **Fallback:** WebSocket (over TLS when available) carrying the same framed
  messages, with "datagrams" sent reliably. Used when UDP fails and by a
  future browser build.
- **Abstraction:** `net` exposes a `Transport` trait with `send_reliable`,
  `send_unreliable` and `recv`, so a WebTransport backend can be added later
  without protocol changes.

## Consequences

- One protocol everywhere. The transport is negotiated, not the protocol.
- QUIC gives encryption for free; LAN play doesn't need a separate security
  story.
- WebSocket fallback games lose unreliable delivery, which is acceptable
  because the deltas are small.

## Implementation notes (2026-12-13)

- The `net` crate implements the QUIC path. The WebSocket fallback is not
  built yet.
- Crypto is one stack: rustls with its default **aws-lc-rs** provider, used
  by quinn, rcgen and our fingerprint verifier.
  - rustls 0.23.48 deprecated its *ring* provider, which lacks post-quantum
    key exchange.
  - aws-lc-rs needs cmake and a C compiler to build. It supports Android and
    iOS.
- Server to client:
  - Handshake replies (`Welcome`/`Refused`) go back on the control stream.
  - Lobby, keyframe, delta and rejection messages go on a server-opened
    unidirectional stream.
  - Drone frames go as datagrams.
- The world stream is reliable and ordered, so each delta is taken against
  the previous snapshot. Per-client acks aren't needed until fog of war
  makes deltas differ per client.
