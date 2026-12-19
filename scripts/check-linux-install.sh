#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Check an installed Linux package (release.yml, after installing it with
# the distribution's package manager, which resolves its dependencies): the
# files are where desktops look, the desktop entry and AppStream metadata
# validate, and both programs start, so every library they link is there.
set -euo pipefail
id=io.github.jm2.Nodewright
for f in /usr/bin/nodewright /usr/bin/nodewright-server \
    /usr/share/applications/$id.desktop /usr/share/metainfo/$id.metainfo.xml \
    /usr/share/icons/hicolor/{128x128,256x256,512x512}/apps/$id.png \
    /usr/share/icons/hicolor/scalable/apps/$id.svg; do
    [ -s "$f" ] || { echo "missing: $f" >&2; exit 1; }
done
# Debian keeps licences with the documentation; Fedora and Arch apart.
[ -s /usr/share/doc/nodewright/THIRD-PARTY-LICENSES.txt ] || [ -s /usr/share/licenses/nodewright/THIRD-PARTY-LICENSES.txt ] ||
    { echo "missing: the third-party licence notices" >&2; exit 1; }
desktop-file-validate /usr/share/applications/$id.desktop
appstreamcli validate --no-net --explain /usr/share/metainfo/$id.metainfo.xml
# --help prints the usage and exits 0, which needs the program to load and run.
for prog in nodewright nodewright-server; do
    if ! usage=$("$prog" --help 2>&1) || [[ $usage != "usage: $prog "* ]]; then
        printf '%s\n' "$usage" >&2
        echo "$prog doesn't start" >&2
        exit 1
    fi
done
echo "the installed package checks out"
