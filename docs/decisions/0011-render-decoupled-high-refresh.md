# 0011: Rendering decoupled from simulation; high refresh rate and rich visuals

- **Status:**
  - Goal: accepted (owner requirement, 2026-12-13).
  - Approach: proposed.

## Context

The owner wants smooth play at high refresh rates and much richer visuals
than the original. The simulation runs at a fixed 60 Hz (ADR 0003), and the
network sends snapshots at 30 Hz by default (ADR 0004). A client that showed
raw snapshot states would look choppy on a high-refresh display.

## Decision

- The client renders at the display's native or uncapped rate, independent
  of the tick. It supports variable refresh, and an optional frame cap saves
  battery.
- **Interpolation:** the client keeps the last two (or, online, the last few)
  snapshots. It draws moving things at `render_time = latest_snapshot_time −
  one snapshot interval`, interpolating positions and headings. That's
  33 ms at the default 30 Hz, and 17 ms at 60 Hz or for a local game. Online, an adaptive
  jitter buffer replaces the fixed one-tick delay. Snapshot positions are
  quantized in the protocol (ADR 0004), and interpolation hides that.
- **Client-only presentation:**
  - camera, UI, hover and placement previews, selection, and order lines;
  - all effects and animation, run on frame time.

  Previews use `sim` code locally (ADR 0002), so they match what the host
  will do.
- **Immediate feedback:** every command shows a local acknowledgement the
  same frame (ghost node, spawn flash). It's replaced by the authoritative
  result when the next delta arrives, or shown as rejected with the server's
  reason.
- **Tick rate:** 60 Hz. The ruleset is in real units, so changing it is a
  setting, not a redesign.
- **Expected click-to-result delay:**
  - about 30–40 ms on LAN at a 60 Hz snapshot rate;
  - about 50–60 ms at the default 30 Hz.

  That compares with about 80–100 ms for the 20 Hz first proposed.
- **Performance practice:**
  - instanced draws for lattice segments, nodes and drones;
  - territory as a texture updated per changed cell, not per frame;
  - effect counts budgeted per quality preset;
  - a frame-time HUD in development builds.

## Consequences

- Smoothness doesn't depend on network rate or tick rate.
- Displayed state lags authoritative state by one snapshot interval (17–33 ms
  on LAN), and immediate local feedback masks even that.
- Engine choice (ADR 0009) is weighed partly on the tools it gives artists for
  rich visuals.
