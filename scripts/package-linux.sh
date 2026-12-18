#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a Linux package of this machine's architecture into dist/:
#   scripts/package-linux.sh deb   dist/nodewright-amd64.deb or -arm64.deb (cargo-deb)
#   scripts/package-linux.sh rpm   dist/nodewright-x86_64.rpm or -aarch64.rpm (cargo-generate-rpm)
# The package metadata is in crates/client/Cargo.toml. Needs cargo-about and
# the packaging tool; release.yml pins their versions (docs/packaging.md).
set -euo pipefail
cd "$(dirname "$0")/.."
kind=${1:-}
case $kind in
deb) command -v cargo-deb >/dev/null || { echo "needs cargo-deb: cargo install --locked cargo-deb" >&2; exit 1; } ;;
rpm) command -v cargo-generate-rpm >/dev/null || { echo "needs cargo-generate-rpm: cargo install --locked cargo-generate-rpm" >&2; exit 1; } ;;
*) echo "usage: scripts/package-linux.sh deb|rpm" >&2; exit 2 ;;
esac

cargo build --locked --profile dist --bin nodewright --bin nodewright-server
scripts/notices.sh dist/THIRD-PARTY-LICENSES.txt
case $kind in
deb)
    out=dist/nodewright-$(dpkg --print-architecture).deb
    cargo deb --locked -p client --profile dist --no-build --output "$out"
    dpkg-deb --field "$out" Package Version Architecture Depends Recommends
    ;;
rpm)
    out=dist/nodewright-$(uname -m).rpm
    cargo generate-rpm -p crates/client --profile dist --output "$out"
    rpm -qp --requires --recommends "$out" 2>/dev/null || true
    ;;
esac
ls -l "$out"
