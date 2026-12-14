#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Render the app icons from the SVG sources in assets/icon/:
#   nodewright.ico   Windows (16-256 px), embedded in the .exe
#   nodewright.icns  macOS (16-1024 px), for Nodewright.app
#   nodewright.png   256 px, for Linux desktops
# The 16-32 px sizes come from nodewright-small.svg, which drops the detail
# that turns to mush at that size. Needs ImageMagick with SVG support.
set -euo pipefail
cd "$(dirname "$0")/../assets/icon"
work=$(mktemp -d -p "${TMPDIR:-/var/tmp}" nw-icons.XXXX)
trap 'rm -rf "$work"' EXIT

render() { # SIZE -> $work/SIZE.png
    local src=nodewright.svg
    [ "$1" -le 32 ] && src=nodewright-small.svg
    magick -background none -density 384 "$src" -resize "$1x$1" "PNG32:$work/$1.png"
}
for s in 16 24 32 48 64 128 256 512 1024; do render "$s"; done

magick "$work"/{16,24,32,48,64,128,256}.png nodewright.ico
cp "$work/256.png" nodewright.png

# An .icns file is a list of (type, length, PNG data) entries.
python3 -I - "$work" nodewright.icns <<'PY'
import struct, sys
work, out = sys.argv[1], sys.argv[2]
entries = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256),
           ("ic09", 512), ("ic10", 1024), ("ic11", 32), ("ic12", 64), ("ic13", 256), ("ic14", 512)]
body = b""
for kind, size in entries:
    png = open(f"{work}/{size}.png", "rb").read()
    body += kind.encode() + struct.pack(">I", len(png) + 8) + png
open(out, "wb").write(b"icns" + struct.pack(">I", len(body) + 8) + body)
PY
ls -l nodewright.ico nodewright.icns nodewright.png
