#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the Arch Linux package with makepkg, from the sources scripts/dist.sh
# makes (packaging/arch/PKGBUILD): dist/nodewright-x86_64.pkg.tar.zst (or
# -aarch64). Run it as an ordinary user, as makepkg requires, with the
# PKGBUILD's dependencies installed (scripts/install-build-deps.sh arch).
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/dist.sh
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cp "dist/nodewright-$version.tar.gz" "dist/nodewright-$version-vendor.tar.xz" dist/THIRD-PARTY-LICENSES.txt packaging/arch/
(cd packaging/arch && makepkg --force --cleanbuild --noconfirm --nodeps)
pkg=$(ls packaging/arch/nodewright-"${version//-/_}"-*-"$(uname -m)".pkg.tar.zst)
cp "$pkg" "dist/nodewright-$(uname -m).pkg.tar.zst"
ls -l "dist/nodewright-$(uname -m).pkg.tar.zst"
