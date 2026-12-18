#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Source tarballs for distro packages (packaging/arch/PKGBUILD), in dist/:
#   nodewright-VERSION.tar.gz           the source of HEAD (git archive)
#   nodewright-VERSION-vendor.tar.xz    every crate in Cargo.lock, so the
#                                       package builds offline
#   THIRD-PARTY-LICENSES.txt            the notices the package installs
# Needs cargo-about.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "warning: uncommitted changes; the tarball is of HEAD, not of the working tree" >&2
fi
mkdir -p dist
git archive --format=tar.gz --prefix="nodewright-$version/" -o "dist/nodewright-$version.tar.gz" HEAD
tmp=$(mktemp -d "${TMPDIR:-/var/tmp}/nw-dist.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
tar -xzf "dist/nodewright-$version.tar.gz" -C "$tmp"
(cd "$tmp/nodewright-$version" && cargo vendor --locked --versioned-dirs -q vendor >/dev/null)
tar -cJf "dist/nodewright-$version-vendor.tar.xz" -C "$tmp/nodewright-$version" vendor
scripts/notices.sh dist/THIRD-PARTY-LICENSES.txt
ls -l "dist/nodewright-$version.tar.gz" "dist/nodewright-$version-vendor.tar.xz" dist/THIRD-PARTY-LICENSES.txt
