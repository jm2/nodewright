#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Check that a release tag and the source agree before anything is built
# (release.yml runs this; docs/packaging.md):
#   - the tag is vX.Y.Z or vX.Y.Z-PRE;
#   - Cargo.toml's version is X.Y.Z[-PRE] (the Android, macOS and Windows
#     builds and the .deb and .rpm take theirs from it);
#   - packaging/arch/PKGBUILD's pkgver is the same (with _ for -);
#   - the metainfo's newest <release> is this version, with a date;
#   - CHANGELOG.md has a non-empty "## [X.Y.Z...]" section.
# Usage: scripts/release-check.sh vX.Y.Z           (prints problems, fails on any)
#        scripts/release-check.sh vX.Y.Z --notes F (also writes the changelog section to F)
set -euo pipefail
cd "$(dirname "$0")/.."
tag=${1:-}
notes=
[ "${2:-}" = --notes ] && notes=${3:?--notes needs a file}
semver='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$'
[[ $tag =~ $semver ]] || { echo "the tag must be vX.Y.Z or vX.Y.Z-PRE; got '$tag'" >&2; exit 1; }
version=${tag#v}
bad=0
fail() { echo "$*" >&2; bad=1; }

cargo=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ "$cargo" = "$version" ] || fail "Cargo.toml's version is $cargo, not $version"

pkgver=$(sed -n 's/^pkgver=//p' packaging/arch/PKGBUILD)
[ "$pkgver" = "${version//-/_}" ] || fail "packaging/arch/PKGBUILD's pkgver is $pkgver, not ${version//-/_}"

metainfo=packaging/linux/io.github.jm2.Nodewright.metainfo.xml
release=$(grep -m1 -o '<release [^>]*>' "$metainfo" || true)
[[ $release == *"version=\"$version\""* ]] ||
    fail "the newest <release> in $metainfo is '${release:-none}', not version $version"
[[ $release =~ date=\"[0-9]{4}-[0-9]{2}-[0-9]{2}\" ]] || fail "the newest <release> in $metainfo has no date"

section=$(awk -v v="$version" '
    index($0, "## [" v "]") == 1 { on = 1; next }
    on && (/^## \[/ || /^\[[^]]+\]: /) { exit }
    on { print }' CHANGELOG.md)
if [ -z "$(tr -d '[:space:]' <<< "$section")" ]; then
    fail "CHANGELOG.md has no '## [$version]' section, or it's empty"
elif [ -n "$notes" ]; then
    printf '%s\n' "$section" | sed -e '/./,$!d' > "$notes"
fi
exit $bad
