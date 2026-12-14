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
- **Interpolation:** the client keeps the last few snapshots and draws
  moving things a little behind the newest, interpolating positions and
  headings. The delay is one snapshot interval plus an adaptive jitter
  buffer (see the implementation notes): about 60 ms at the default 30 Hz
  on LAN or locally.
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
- Displayed drone positions lag authoritative state by about 60 ms at the
  default snapshot rate, and immediate local feedback masks that for the
  player's own actions.
- Engine choice (ADR 0009) is weighed partly on the tools it gives artists for
  rich visuals.

## Implementation notes (2026-12-13)

- Drones are drawn on a playback clock (`client/src/playback.rs`), not at
  "newest frame plus time since it arrived". The first version did the
  latter, and every uneven arrival went straight to the screen: drones ran at
  0.5× to 1.9× speed from one frame to the next and stalled when a frame was
  late (the owner saw it as stutter). Arrivals are uneven even locally: the
  client only checks for them once a frame, and the server thread wakes when
  the OS lets it.
  - The clock averages each arrival's offset from local time, and how far
    arrivals stray from that average. It draws one snapshot interval, plus 1
    tick, plus 3× the average stray, behind the average arrival.
  - Between frames it runs at the tick rate, leaning at most 10% faster or
    slower to close any error. It jumps only when far off (the start of a
    match, or after a stall), and it waits one interval past the newest
    frame when frames stop coming.
  - Each drone keeps its last 4 samples (`proto::TRACK_LEN`). If its frame
    is late, it carries on along its last step for up to that step's length,
    then holds.
  - Measured in a 1v1 at 60 and 144 Hz: the drawn clock's rate stays within
    1% of real time on 98% of frames (it was 0.5× to 1.9×). Frame-to-frame
    drone speed varies 4% on average (was 20%), and that's the sim's own
    corners and stops. No stalled frames.
- Drone positions travel exactly, in sim units (protocol major 1). Rounding
  to 1/64 of a cell made a drone's speed alternate between about 0.8× and
  1.6× of true from one snapshot to the next.
- Heading: each model turns smoothly towards its direction of travel.
- The territory is one texture with a block of texels per cell, patterned per
  player. Only changed cells are repainted, and the texture is left untouched
  (no re-upload) when a snapshot changes no cells. Claim borders are rebuilt
  per player only when that player's cells change.
- Measured on an AMD RX 6400 (an entry-level GPU) at 1920×1080, release
  build, 16 players on 64×64 with bloom and shadows on: about 350 fps both
  zoomed in and at the strategic view. Shadows cost about 20% and bloom about
  12%; both can be turned off (`--no-shadows`, `--no-bloom`). The frame-time
  readout is in the HUD's bottom-left corner.
- Instancing hasn't been needed yet: Bevy batches identical mesh and material
  pairs on the GPU.
