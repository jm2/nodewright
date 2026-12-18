# Changelog

Notable changes to Nodewright, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [Semantic Versioning](https://semver.org/). A release's section is
its release notes: release.yml publishes it with the packages
(docs/packaging.md).

## [Unreleased]

Nothing is released yet. The first release will have:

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
  installer, x86_64 and Arm), macOS (Apple silicon) and Android.
