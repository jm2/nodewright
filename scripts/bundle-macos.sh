#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build Nodewright.app into dist/, and zip it or put it in a disk image:
#   dist/nodewright-macos.zip            (default: universal, a zip)
#   dist/nodewright-macos-aarch64.dmg    (--arch aarch64 --dmg, as release.yml)
# Usage: scripts/bundle-macos.sh [--arch universal|aarch64|x86_64] [--dmg]
# Runs on a Mac with Xcode's command line tools, rustup and cargo-about;
# macOS can't be built from Linux (docs/building.md). nodewright-server is
# inside the app, in Contents/MacOS.
set -euo pipefail
cd "$(dirname "$0")/.."
arch=universal dmg=
while [ $# -gt 0 ]; do
    case $1 in
    --arch) arch=$2; shift 2 ;;
    --dmg) dmg=1; shift ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done
case $arch in
universal) targets=(aarch64-apple-darwin x86_64-apple-darwin) suffix= ;;
aarch64 | x86_64) targets=("$arch-apple-darwin") suffix=-$arch ;;
*) echo "unknown --arch $arch (universal, aarch64, x86_64)" >&2; exit 2 ;;
esac

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
rustup target add "${targets[@]}"
for t in "${targets[@]}"; do
    cargo build --locked --profile dist --target "$t" --bin nodewright --bin nodewright-server
done

app=dist/Nodewright.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for bin in nodewright nodewright-server; do
    inputs=()
    for t in "${targets[@]}"; do inputs+=("target/$t/dist/$bin"); done
    lipo -create -output "$app/Contents/MacOS/$bin" "${inputs[@]}"
done
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
cp assets/icon/nodewright.icns "$app/Contents/Resources/"
scripts/notices.sh "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
cp LICENSE README.md "$app/Contents/Resources/"

# Ad-hoc signature: enough to run on Apple silicon. Gatekeeper still warns
# until it's signed with a Developer ID and notarized (docs/building.md).
codesign --force --sign - "$app/Contents/MacOS/nodewright-server"
codesign --force --sign - "$app/Contents/MacOS/nodewright" "$app"
codesign --verify --strict "$app"

name=nodewright-macos$suffix
if [ -n "$dmg" ]; then
    # The app beside a link to Applications, to drag it onto.
    stage=$(mktemp -d "${TMPDIR:-/tmp}/nw-dmg.XXXXXX")
    trap 'rm -rf "$stage"' EXIT
    cp -R "$app" "$stage/"
    ln -s /Applications "$stage/Applications"
    rm -f "dist/$name.dmg"
    hdiutil create -volname Nodewright -srcfolder "$stage" -fs HFS+ -format UDZO -ov "dist/$name.dmg"
    hdiutil verify "dist/$name.dmg"
    ls -l "dist/$name.dmg"
else
    rm -f "dist/$name.zip"
    ditto -c -k --keepParent "$app" "dist/$name.zip"
    ls -l "dist/$name.zip"
fi
