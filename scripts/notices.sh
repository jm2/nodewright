#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Write the third-party licence notices that every build ships: each crate
# compiled in (cargo-about, packaging/about.toml), then the bundled font's
# licence. Usage: scripts/notices.sh OUT   (OUT from the repository's root)
# With NODEWRIGHT_NOTICES set, copy that file instead: release.yml makes the
# notices once, so every package of a release ships the same file.
set -euo pipefail
[ $# -eq 1 ] || { echo "usage: scripts/notices.sh OUT" >&2; exit 2; }
out=$1
made=${NODEWRIGHT_NOTICES:-}
if [ -n "$made" ]; then
    [ -s "$made" ] || { echo "NODEWRIGHT_NOTICES is set, but $made is missing or empty" >&2; exit 1; }
    made=$(cd "$(dirname "$made")" && pwd)/$(basename "$made")
fi
cd "$(dirname "$0")/.."
mkdir -p "$(dirname "$out")"
if [ -n "$made" ]; then
    [ "$made" -ef "$out" ] || cp "$made" "$out"
    exit 0
fi
command -v cargo-about >/dev/null || { echo "needs cargo-about: cargo install --locked cargo-about --features cli" >&2; exit 1; }
cargo about generate --locked -c packaging/about.toml --workspace packaging/about.hbs -o "$out"
{ printf -- '-%.0s' {1..80}; printf '\n'; cat packaging/fira-mono-OFL.txt; } >> "$out"
