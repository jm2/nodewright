# 0002: Rust workspace with an engine-agnostic simulation crate

- **Status:** proposed

## Context

We need one codebase across desktop (Linux, Windows, macOS) and mobile
(Android, iOS), with the same rules running in the hosting client, in an
optional dedicated server, in AI processes and in tests. The rules are
grid-based and integer-friendly. The client engine is the decision most
likely to change (ADR 0009).

## Decision

A single Cargo workspace:

| Crate | Contents | Depends on |
|---|---|---|
| `sim` | Rules, state, tick, claim detection, rulesets. No I/O, no engine, no threads, no floats | (none except `serde`) |
| `proto` | Message types, versioning, encoding | `sim` types |
| `net` | Transport, sessions, server loop, client connection | `proto`, `quinn`, WebSocket crate |
| `ai` | AI players that issue `sim` commands | `sim` |
| `server` | Headless binary: dedicated server and the AI harness | `net`, `ai` |
| `client` | Game client (engine-specific) | `net`, `sim` (prediction and preview) |
| `tools` | ASCII viewer, replay checker, map generator | `sim` |

`sim` compiles to `wasm32` and to every mobile target with no
platform-specific code.

## Alternatives

- **Logic inside the engine** (Godot scripts or Bevy systems directly). The
  rules would be tied to the engine, and there'd be no headless server or test
  harness without the engine.
- **C++.** Mature engines, but weaker memory safety, a harder build across
  five platforms, and fewer people willing to contribute.

## Consequences

- Rules tests run with `cargo test` in milliseconds.
- The client can switch engines without touching the rules.
- Bindings may be needed if the client ends up in a non-Rust engine (Godot
  through gdext).
