#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build release archives into dist/ (docs/building.md):
#   nodewright-VERSION-linux-x86_64.tar.gz
#   nodewright-VERSION-windows-x86_64.zip   (cross-built with MinGW-w64)
#   nodewright-VERSION-source.tar.gz        (the source of exactly this build)
# Usage: scripts/package.sh [linux] [windows]   (default: both)
# Needs cargo-about for the licence notices. These are quick local builds; the
# release's packages come from release.yml and the scripts it runs
# (docs/packaging.md): package-linux.sh, package-windows.sh, bundle-macos.sh,
# build-android.sh and dist.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
platforms=("$@")
[ ${#platforms[@]} -eq 0 ] && platforms=(linux windows)

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "warning: uncommitted changes; the source archive is of HEAD, not of what's built" >&2
fi
mkdir -p dist
notices=dist/THIRD-PARTY-LICENSES.txt
scripts/notices.sh "$notices"
git archive --format=tar.gz --prefix="nodewright-$version/" -o "dist/nodewright-$version-source.tar.gz" HEAD

stage() { # DIR: the files every platform ships
    mkdir -p "$1"
    cp README.md LICENSE "$notices" "$1/"
}

for p in "${platforms[@]}"; do
    case $p in
    linux)
        target=x86_64-unknown-linux-gnu
        cargo build --locked --profile dist --target $target --bin nodewright --bin nodewright-server
        name=nodewright-$version-linux-x86_64
        rm -rf "dist/$name"; stage "dist/$name"
        cp target/$target/dist/{nodewright,nodewright-server} "dist/$name/"
        cp packaging/linux/io.github.jm2.Nodewright.{desktop,metainfo.xml} "dist/$name/"
        cp assets/icon/nodewright.png "dist/$name/io.github.jm2.Nodewright.png"
        cp assets/icon/nodewright.svg "dist/$name/io.github.jm2.Nodewright.svg"
        tar -C dist -czf "dist/$name.tar.gz" "$name"
        ;;
    windows)
        target=x86_64-pc-windows-gnu
        cargo build --locked --profile dist --target $target --bin nodewright --bin nodewright-server
        name=nodewright-$version-windows-x86_64
        rm -rf "dist/$name"; stage "dist/$name"
        cp target/$target/dist/{nodewright,nodewright-server}.exe "dist/$name/"
        (cd dist && rm -f "$name.zip" && zip -qr "$name.zip" "$name")
        ;;
    *) echo "unknown platform: $p (linux, windows)" >&2; exit 1 ;;
    esac
    rm -rf "dist/$name"
done
ls -l dist/
