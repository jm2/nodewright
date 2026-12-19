#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the Windows zip, and with --installer the setup program, in an MSYS2
# CLANG64 (x86_64) or CLANGARM64 (aarch64) shell, for the matching gnullvm
# target, as releases do (docs/packaging.md):
#   dist/nodewright-windows-x86_64.zip   dist/nodewright-windows-x86_64-setup.exe
#   dist/nodewright-windows-aarch64.zip  dist/nodewright-windows-aarch64-setup.exe
# Usage: scripts/package-windows.sh [--installer]
# Needs the environment's toolchain (pacman -S $MINGW_PACKAGE_PREFIX-toolchain),
# Rust with the target (rustup target add x86_64-pc-windows-gnullvm, or
# aarch64-), cargo-about unless NODEWRIGHT_NOTICES names the notices file, and
# Inno Setup 6 for the installer ($ISCC, or its usual place). From Linux,
# scripts/package.sh windows cross-builds an x86_64 zip with MinGW-w64.
set -euo pipefail
cd "$(dirname "$0")/.."
installer=
case ${1:-} in
--installer) installer=1 ;;
"") ;;
*) echo "usage: scripts/package-windows.sh [--installer]" >&2; exit 2 ;;
esac

case ${MSYSTEM:-} in
CLANG64) triple=x86_64-pc-windows-gnullvm arch=x86_64 inno=x64 ;;
CLANGARM64) triple=aarch64-pc-windows-gnullvm arch=aarch64 inno=arm64 ;;
*) echo "run this in an MSYS2 CLANG64 or CLANGARM64 shell (MSYSTEM is ${MSYSTEM:-unset})" >&2; exit 1 ;;
esac
# MSYS2's clang links (rustc runs $arch-w64-mingw32-clang), and its bin
# folder holds the DLLs to bundle.
prefix_bin=$MSYSTEM_PREFIX/bin
export PATH="$prefix_bin:$PATH"
for tool in clang llvm-readobj; do
    [ -x "$prefix_bin/$tool.exe" ] || { echo "needs $tool: pacman -S $MINGW_PACKAGE_PREFIX-toolchain" >&2; exit 1; }
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --locked --profile dist --target "$triple" --bin nodewright --bin nodewright-server
name=nodewright-windows-$arch
stage=dist/$name
rm -rf "$stage" "dist/$name.zip"
mkdir -p "$stage"
cp "target/$triple/dist/nodewright.exe" "target/$triple/dist/nodewright-server.exe" README.md LICENSE "$stage/"

# The game opens no console window; the server is a console program.
subsystem() { llvm-readobj --file-headers "$1" | tr -d '\r' | sed -n 's/^ *Subsystem: *\([A-Z_]*\).*/\1/p'; }
[ "$(subsystem "$stage/nodewright.exe")" = IMAGE_SUBSYSTEM_WINDOWS_GUI ] || { echo "nodewright.exe isn't a GUI program" >&2; exit 1; }
[ "$(subsystem "$stage/nodewright-server.exe")" = IMAGE_SUBSYSTEM_WINDOWS_CUI ] || { echo "nodewright-server.exe isn't a console program" >&2; exit 1; }

# DLLs, read from the import tables (llvm-readobj runs nothing): one MSYS2
# has (the LLVM unwinder, say) goes next to the programs, with its own
# imports; the rest are Windows' own.
queue=("$stage"/*.exe)
declare -A seen=()
while [ ${#queue[@]} -gt 0 ]; do
    file=${queue[0]}
    queue=("${queue[@]:1}")
    imports=$(llvm-readobj --coff-imports "$file" | tr -d '\r' | sed -n 's/^ *Name: *\([^ ]*\.[dD][lL][lL]\) *$/\1/p')
    echo "${file##*/} imports:" $imports
    while read -r dll; do
        [ -n "$dll" ] || continue
        key=${dll,,}
        [ -z "${seen[$key]:-}" ] || continue
        seen[$key]=1
        if [ -f "$prefix_bin/$dll" ]; then
            cp "$prefix_bin/$dll" "$stage/"
            queue+=("$stage/$dll")
            echo "bundled $dll"
        fi
    done <<<"$imports"
done

scripts/notices.sh "$stage/THIRD-PARTY-LICENSES.txt"
ps=$(command -v pwsh || command -v powershell)
"$ps" -NoProfile -Command "Compress-Archive -Path '$(cygpath -w "$stage")' -DestinationPath '$(cygpath -w "dist/$name.zip")'"

if [ -n "$installer" ]; then
    iscc=${ISCC:-"/c/Program Files (x86)/Inno Setup 6/ISCC.exe"}
    [ -x "$iscc" ] || { echo "needs Inno Setup 6: set ISCC to ISCC.exe" >&2; exit 1; }
    numeric=${version%%[-+]*}.0 # Windows' version resource takes four numbers
    # MSYS2 would rewrite /D... arguments as paths.
    MSYS2_ARG_CONV_EXCL='*' "$iscc" /Qp "/DAppVersion=$version" "/DAppNumericVersion=$numeric" "/DSourceDir=$(cygpath -w "$PWD/$stage")" \
        "/DOutputDir=$(cygpath -w "$PWD/dist")" "/DOutputName=$name-setup" \
        "/DTargetArch=$inno" "$(cygpath -w packaging/windows/nodewright.iss)"
fi
rm -rf "$stage"
ls -l dist/"$name"*
