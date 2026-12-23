# Changelog

Notable changes to Nodewright, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [Semantic Versioning](https://semver.org/). A release's section is
its release notes: release.yml publishes it with the packages
(docs/packaging.md).

## [Unreleased]

## [0.1.2] - 2026-12-23

The Android package is signed with a one-off key again, as the project's
own signing key still doesn't exist. Android won't install it over 0.1.0
or 0.1.1: uninstall the previous version first, which deletes its
settings. The same goes for the release after this one.

### Added

- Anti-aliasing (4× MSAA) toggle in Settings and `--no-msaa` on the command
  line, taking effect live so high-resolution and integrated GPUs can trade
  edge smoothing for frame rate.

### Fixed

- Fullscreen on Android now hides the system bars and desktop dock/taskbar and
  extends to the edges of the display.
- Quitting or closing the window on Android now removes the task from desktop
  taskbars and exits the process cleanly so subsequent launches start a fresh
  process instead of failing in a cached process.
- Reduced shadow-pass overhead on Android (two shadow cascades, skipping ground
  and pure-emissive meshes) and fixed a per-frame lattice material upload and
  capture-ripple mesh leak.

## [0.1.1] - 2026-12-22

The Android package is signed with a one-off key again, as the project's
own signing key still doesn't exist. Android won't install it over 0.1.0:
uninstall that first, which deletes its settings. The same goes for the
release after this one.

### Added

- Alt+Enter on Android 14 and later: a game running in a window, as on a
  Googlebook, goes full screen, and back to the window.

### Fixed

- The claimed cells' fills, the lattice and the glows were missing on phones
  with an Adreno 8xx GPU, such as those with a Snapdragon 8 Elite.
- 3D objects and territory borders flickered on Intel GPUs using Mesa's
  Vulkan driver.

## [0.1.0] - 2026-12-19

The first release.

The Android package is signed with a one-off key, as the project's own
signing key doesn't exist yet. Later releases will be signed with the
project's key, and Android won't install one over this one: uninstall
0.1.0 first, which deletes its settings.

### Added

- Skirmishes against AI players: three levels, four styles, boards from
  12×12 to 64×64 and four ways to win.
- LAN games: host one, find games on the network or join by address, and
  get your seat back after a dropped connection (an AI plays it after a
  minute away). `nodewright-server` hosts without a window.
- A minimap, and badges at the screen's edge pointing to attacks off screen.
- Mouse, keyboard, gamepad and touch controls; Alt+Enter switches
  fullscreen.
- Packages for Linux (.deb, .rpm, Arch, Flatpak), Windows (zip and
  installer, x86_64 and Arm), macOS (Apple silicon) and Android, with
  SHA-256 checksums and build provenance for each (SECURITY.md).

[Unreleased]: https://github.com/jm2/nodewright/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/jm2/nodewright/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/jm2/nodewright/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/jm2/nodewright/releases/tag/v0.1.0
