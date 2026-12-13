# 0003: Fixed-tick, integer-math, seeded, data-driven simulation

- **Status:** proposed

## Context

The host runs the authoritative simulation (ADR 0004), so cross-machine
lockstep determinism isn't strictly required for play. We still want
determinism because it gives us:
- replays from a seed plus a command log;
- reproducible bug reports and AI tests;
- desync and cheating checks (hashes);
- the option of host migration from a snapshot plus the command log (ADR
  0007);
- the option to switch to lockstep later for huge maps.

Floating-point results can differ across CPUs, compilers and optimisation
flags, especially between x86 and ARM phones.

## Decision

- **Fixed tick:** 60 Hz (about 16.7 ms), chosen by the owner on 2026-12-13
  over the 20 Hz first proposed. The ruleset is written in **real units**
  (rates per second, durations in ms), and the sim converts them at a given
  tick rate:
  - durations round up to whole ticks;
  - per-second rates are split across ticks so every second adds up exactly
    (tested at 20, 30, 60 and 144 Hz).

  The tick rate is therefore one ruleset setting.
- **Measured cost** (prototype, 2026-12-13, release build, one desktop core):
  - 16 players on 64×64: about 0.1 ms per tick;
  - 16 players on 256×256: about 0.8–1.9 ms per tick, about 5–11% of a core
    at 60 Hz, mostly whole-board claim recomputation, which can be made
    incremental.
- **Integers only** in `sim`:
  - positions in 1/1024 cell units (`i32`);
  - energy in milli-units (`i64`);
  - angles as integer headings;
  - distances from integer square-root and lookup tables;
  - `f32`/`f64` are banned in `sim`, enforced by a clippy lint
    (`float_arithmetic`).
- **Seeded RNG:** one PCG32 stream per match, seeded at match start and
  advanced only by `sim`. Iteration orders are explicit, using sorted ids
  and `Vec`s or `BTreeMap`s, never `HashMap` iteration.
- **Data-driven:** all numbers come from a `Ruleset` loaded from RON, with
  serde, an id and a content hash.
- **State hash:** a stable hash of the full state every N ticks, used in tests
  and as a cheap desync detector in the protocol.

## Consequences

- Writing gameplay code is a little more awkward (no floats).
- Same seed plus same commands gives the same result on any platform. A CI
  job runs the same match on x86-64 and aarch64 and compares the hashes.
