# 0001: License GPL-3.0-or-later

- **Status:**
  - License: accepted (owner decision, 2026-12-12).
  - App-store exception: proposed.

## Context

The project must be fully open source. The owner chose GPL-3.0-or-later,
which keeps derivatives open.

One target is iOS. Apple's App Store terms add usage restrictions that conflict
with GPL section 10 ("no further restrictions"). GPL apps have been pulled
from the store for this reason before. The project can still ship on iOS if
**every copyright holder** grants an additional permission (allowed by GPLv3
section 7) for app-store distribution. That's easiest to arrange now, while
the owner holds all of the copyright.

## Decision

- All code: **GPL-3.0-or-later**, with the full text in `LICENSE` and a
  `SPDX-License-Identifier: GPL-3.0-or-later` header in every source file.
- *Proposed:* add a short **additional permission** (section 7) to `LICENSE`
  that allows distributing binaries through app stores whose terms conflict
  with section 10, provided the corresponding source stays available under the
  GPL. Contributions are accepted under the same terms, recorded with a DCO
  sign-off plus a line in `CONTRIBUTING.md`, rather than a CLA that assigns
  copyright.
- Dependencies must be GPLv3-compatible (MIT, Apache-2.0, BSD, Zlib, MPL-2.0,
  LGPL). This is checked in CI with `cargo-deny`.
- Game assets (models, sound, music) default to **CC BY-SA 4.0**, which is
  one-way compatible with GPLv3. That's to be confirmed when we have assets.

## Consequences

- Android, desktop and Linux distributions can ship the game without any
  special arrangement.
- iOS shipping depends on the exception being in place before outside
  contributions arrive. Adding it later would need every contributor's
  agreement.
- Commercial forks must stay open.
