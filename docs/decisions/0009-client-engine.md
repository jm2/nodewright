# 0009: Client engine: Bevy, with Godot as fallback

- **Status:** accepted: **Bevy for now** (owner decision, 2026-12-13). Godot
  with gdext remains the fallback if mobile or visual-effects work in Bevy
  proves too costly; ADR 0002 keeps that switch limited to the `client`
  crate.

## Context

The client needs 3D rendering with orbit and zoom, a UI, touch input, audio,
and builds for Linux, Windows, macOS, Android and iOS (and possibly the web).
The rules and networking live in Rust crates (ADR 0002) regardless.

## Options

| | **Bevy** (Rust ECS engine) | **Godot 4** + godot-rust (gdext) |
|---|---|---|
| Language fit | Native Rust; `sim`, `net` and `ai` link in directly | Rust through GDExtension bindings; UI in Godot scenes or GDScript |
| Desktop | Good | Mature |
| Mobile | Works on iOS and Android, but tooling and touch are less polished; more work is ours | Mature export pipelines for iOS and Android |
| Web | WebGL2 and WebGPU builds | Web export exists, with caveats |
| UI | Code-first; ecosystem still settling | Strong editor and UI system |
| Stability | Pre-1.0; breaking releases every few months | Stable 4.x line |
| Contributors | Rust-only workflow | Artists and designers can use the editor |
| Rich visuals | PBR, HDR, bloom, SSAO and anti-aliasing built in; effects and shaders written in code (WGSL) and community crates; no visual tooling | Mature renderer (Forward+ on desktop, a separate mobile renderer); visual shader editor and particle editor for artists |
| High refresh rate | Yes (frame pacing and present modes configurable) | Yes (V-Sync modes, frame cap, physics/render split) |
| License | MIT/Apache, GPL-compatible | MIT, GPL-compatible |

## Proposal

Start with **Bevy** for the prototype client. It keeps one language and one
build system, and our visual needs are modest (a lattice, simple models,
overlays). Pin a Bevy version and upgrade deliberately. Re-evaluate after the
first touch-input and iOS spike. If mobile turns out too costly, switch the
client to Godot with gdext; because of ADR 0002, only the `client` crate
changes.

### Update for the richer-visuals requirement

Both engines can render at high refresh rates. Because the simulation is fixed
at 60 Hz and interpolated (ADR 0011), smoothness comes from our architecture
rather than the engine. The "visually rich" goal **shifts the balance
towards Godot**: its editor, visual shaders and particle tools let artists
work without writing Rust, while in Bevy every effect is code. The proposal
stays a Bevy prototype spike, but with an explicit check: if the visual
effects spike in Bevy takes much more effort than the same effect in Godot,
we switch.

## Follow-ups

- Pin a Bevy version for the first client and record it here.
- Early spikes:
  - touch input and an iOS build;
  - one rich effect (the capture ripple with bloom), timed against the same
    effect in Godot as a sanity check.

## Implementation notes (2026-12-13)

- **Version:** Bevy 0.20 (`crates/client`). 0.20 changes that tripped us:
  buttons are headless widgets (`ui_widgets::Button` firing `Activate`, with
  `Hovered` and `Pressed` in place of `Interaction`), and `BorderRadius` is a
  field of `Node`.
- **Spike result:** the capture ripple with bloom, the glowing claim walls
  and the light columns took a few dozen lines each: emissive materials over
  HDR bloom and the TonyMcMapface tonemapper, no custom shaders. That's well
  within the effort bar set above, so we stay on Bevy for now. Particle-heavy
  effects (drone hits, sapping) are the next test of the bar.
- **Offscreen frames:** `--screenshot PATH --after SECS` renders to an image
  through `ScheduleRunnerPlugin` with winit disabled, so frames can be checked
  on machines with no display (and in CI). winit's `Continuous` mode doesn't
  tick without a window, which is why winit is swapped out rather than
  reconfigured.
- **Real-window checks without a desktop:** Xvfb plus Mesa's lavapipe Vulkan
  driver runs the windowed client at 13–20 fps, enough to drive it with
  xdotool. Without a window manager the window never gets focus, so give it
  focus explicitly (`xdotool windowfocus`) or keyboard input is dropped.
- Touch input works (2026-12-14), tried on the Android emulator; see
  design.md §6 and docs/building.md. An iOS build is still to come.
