# 0006: Protocol versioning; ruleset sent at join

- **Status:** proposed

## Context

The original required identical versions for network play. We want old
clients to fail clearly, rulesets (balance, mods) to change without new
binaries, and replays to remain playable.

## Decision

- **Handshake:** the client sends a `Hello` with:
  - `protocol_major` and `protocol_minor`;
  - its build id;
  - its capabilities (a feature bitset).

  The server accepts the same major version and any minor version. Minor
  versions only add optional fields and message types, which old peers
  ignore. A major mismatch gets a clear "update required: need X" message.
- **Encoding:** a length-prefixed binary format via `postcard`/serde. Every
  message carries a type tag. Unknown tags and trailing fields are skipped.
- **Ruleset at join:** the server sends the ruleset id and hash. A client
  that doesn't have that exact ruleset downloads it from the host
  (compressed RON, typically under 100 KB). The client uses it for local
  previews. The host's ruleset is always authoritative.
- **Maps** are sent the same way.
- Replays record protocol version, ruleset hash, map hash, seed and the
  command log.

## Consequences

- Balance patches and mods need no binary updates and can't desync anyone.
- Ruleset downloads must be size-capped and parsed safely, since they're
  untrusted input from the host.
