# Changelog

Notable changes to Nodewright, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [Semantic Versioning](https://semver.org/). A release's section is
its release notes: release.yml publishes it with the packages
(docs/packaging.md).

## [Unreleased]

## [0.1.7] - 2026-12-29

### Added

- Clipboard paste (`Command+V` on macOS, `Ctrl+V` on Windows and Linux) in the
  Name and Join Address text fields.
- Standard macOS window shortcuts: `Command+W` to close and `Command+M` to
  minimize.
- Optional macOS lint and test job in CI.

### Fixed

- macOS LAN discovery: advertise and browse through native Bonjour (`dns_sd.h`
  in `libSystem.dylib`) instead of raw UDP 5353 `mdns-sd` so macOS Local
  Network Privacy honors `Info.plist`'s `NSBonjourServices`, triggers the
  authorization prompt cleanly, updates open seats in place, and surfaces
  `kDNSServiceErr_PolicyDenied` (and blocked UDP probe sends on any platform)
  in both the host lobby and Join LAN game menu.
- macOS keybindings: use `Command+Enter` (instead of `Option+Enter`) to toggle
  fullscreen on macOS while keeping `Alt+Enter` on Windows, Linux, and Android;
  suppress `Command`/`Control` chords from inserting characters into text
  fields or triggering menu navigation, camera controls, and tool hotkeys.

## [0.1.6] - 2026-12-29

### Fixed

- Android 17 (API 37): declare `android.permission.ACCESS_LOCAL_NETWORK` and
  request it at runtime when hosting, browsing, or joining LAN games (and
  re-probe / re-announce automatically once granted), plus acquire the Wi-Fi
  multicast lock before hosting starts.
- Windows Defender Firewall: keep an explicit non-zero wildcard TCP listener
  open while hosting or browsing LAN games so Windows shows its "Allow access"
  prompt instead of ignoring ephemeral port `0` / immediately-closed probes.
- QUIC LAN hosting reliability (Android and Windows): disable UDP segmentation
  offload (`GSO`/`USO`) and backport upstream `quinn-udp` fixes for Android
  `sendmsg` `EIO` cmsg fallback (`quinn#2719`), Windows wildcard IPv4
  `WSAEINVAL` `IP_PKTINFO` retry (`quinn#2957`), Windows USO probe cleanup
  (`quinn#2824`), per-socket `WSARecvMsg` resolution (`quinn#2825`), and
  IPv6-only `IPV6_V6ONLY` querying (`quinn#2922`).

## [0.1.5] - 2026-12-27

### Fixed

- Android / Mali Vulkan: backport upstream `wgpu-hal` descriptor pool
  fragmentation recovery (`gfx-rs/wgpu#10264` / `#11397`), fixing the crash
  2–3 seconds after launch (`VK_ERROR_FRAGMENTED_POOL` hitting `unreachable!()`
  at `wgpu-hal-30.0.2/src/vulkan/descriptor.rs:208`) on Mali GPUs (such as
  Pixel 6a Mali-G78) and Adreno, along with `poolSizeCount == 0` hardening
  (`gfx-rs/wgpu#10985`) and `VK_EXT_image_robustness` fallback
  (`gfx-rs/wgpu#10291`).

## [0.1.4] - 2026-12-27

### Added

- LAN server browser improvements on the Join LAN game page: explicit
  **Local network** (with live scanning status, open-seat count and host IP,
  and a **Refresh** action) and **Direct connect** sections, backed by dual
  mDNS + UDP broadcast discovery (UDP port 47421) deduplicated by certificate
  fingerprint.
- Host page, lobby, and `nodewright-server` now display the host's reachable
  LAN IP address(es) alongside the UDP port.

### Fixed

- LAN discovery: rank discovered host addresses by matching local subnet
  instead of lexicographical order (avoiding Docker/WSL/Hyper-V/APIPA virtual
  NICs beating LAN IPs), log discovery degradation warnings instead of
  dropping them, and re-probe on Android right after acquiring the Wi-Fi
  multicast lock.
- Windows & macOS firewall/local-network prompts: nudge Windows Defender
  Firewall proactively when hosting or browsing on the LAN (UDP-only binds
  otherwise stay silent), add Private/Domain inbound UDP rules during
  all-users Inno Setup installs (cleaned up on uninstall), and declare
  `NSBonjourServices` (`_nodewright._udp`) in `Info.plist` for macOS Sequoia
  Local Network Privacy.
- Windows ARM64: prevent DXGI from hijacking `Alt+Enter` into exclusive
  fullscreen and deadlocking on minimize or focus loss when running on
  Qualcomm's proprietary Adreno Vulkan driver (which creates its DXGI
  swapchain without `MakeWindowAssociation(DXGI_MWA_NO_ALT_ENTER)`), by
  guarding `Alt+Enter` ahead of DXGI's `WH_GETMESSAGE` hook (including after
  swapchain reconfiguration or focus regain) and keeping rendering on the
  window thread.
- Disable GPU light clustering unconditionally (Nodewright uses only
  directional and ambient lighting), avoiding unused per-frame compute/indirect
  passes, `wgpu` 30.0.2's dropped `map_async` readback callbacks on surface
  reconfigure (`gfx-rs/wgpu#11111`), and Bevy 0.20's crash in
  `prepare_clusters_for_gpu_clustering` on `DeviceLost`
  (`bevyengine/bevy#25609`).
- Disable Bevy's GPU mesh preprocessing and indirect drawing on all Android
  GPUs and on Qualcomm's proprietary Windows ARM64 Adreno drivers (Snapdragon
  X1-45/X1-85), avoiding startup shader-compiler crashes on Mali-G715
  (`gfx-rs/wgpu#10290`) and PowerVR C-Series (`bevyengine/bevy#25788`), as
  well as dropped alpha-blended draws, flickering meshes, and GPU freezes on
  Qualcomm Adreno (`bevyengine/bevy#24777`, `#26405`, `#26691`, `#26928`,
  `gfx-rs/wgpu#11387`, `#11388`).
- Strip `InstanceFlags::VALIDATION_INDIRECT_CALL` in non-Windows release
  builds (`bevyengine/bevy#26405`), where DX12 cannot be selected.
- Sample the claimed-cells texture with `textureSampleLevel` and nearest
  filtering instead of `textureLoad`, avoiding `wgpu-hal` 30's
  `OpImageQueryLevels` robustness polyfill on Mali GPUs.
- Android: mute audio while the app is suspended in the background, set
  `android:allowBackup="false"` on the app manifest, and record fatal panics
  and `wgpu` `RenderError`s in Android's crash buffer and native tombstones
  instead of silently exiting via `EXIT_SELF`.

## [0.1.3] - 2026-12-27

This is the first release whose Android package is signed with Nodewright's
permanent project signing key (certificate SHA-256, compare with
`apksigner verify --print-certs`:
`73be90021fa4773228f2a8476f4a66320a22cc0bb1efd51d5323bac6e2a7b968`). Android
won't install it over 0.1.0, 0.1.1 or 0.1.2 (which were signed with one-off
keys): uninstall the previous version first, which deletes its settings, and
future releases will update in place.

### Changed

- Updated dependencies, including `mdns-sd` 0.23.1 (mDNS discovery and
  conflict-handling fixes) and `jni` 0.22.5 (Android JNI string-decoding and
  binding fixes).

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

[Unreleased]: https://github.com/jm2/nodewright/compare/v0.1.7...HEAD
[0.1.7]: https://github.com/jm2/nodewright/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/jm2/nodewright/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/jm2/nodewright/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/jm2/nodewright/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/jm2/nodewright/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/jm2/nodewright/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/jm2/nodewright/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/jm2/nodewright/releases/tag/v0.1.0
