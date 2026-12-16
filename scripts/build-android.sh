#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the Android app: dist/nodewright-VERSION-android.apk
# Usage: scripts/build-android.sh [--abi arm64-v8a|x86_64]... [--profile dist|release]
#   Default: both ABIs (phones, and x86_64 emulators), the dist profile.
# Needs the Android SDK (build-tools, a platform) and NDK, and cargo-about
# for the licence notices; see docs/building.md. Signs with a debug key unless NODEWRIGHT_KEYSTORE is set
# (with NODEWRIGHT_KEYSTORE_PASS and NODEWRIGHT_KEY_ALIAS).
set -euo pipefail
cd "$(dirname "$0")/.."

abis=(); profile=dist
while [ $# -gt 0 ]; do
    case $1 in
    --abi) abis+=("$2"); shift 2 ;;
    --profile) profile=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
    esac
done
[ ${#abis[@]} -eq 0 ] && abis=(arm64-v8a x86_64)

# The SDK: $ANDROID_HOME if it exists, else Android Studio's default place.
sdk=${ANDROID_HOME:-}
[ -d "$sdk" ] || sdk=$HOME/Android/Sdk
[ -d "$sdk" ] || { echo "no Android SDK: set ANDROID_HOME" >&2; exit 1; }
ndk=${ANDROID_NDK_ROOT:-${ANDROID_NDK_HOME:-}}
[ -d "$ndk" ] || ndk=$(ls -d "$sdk"/ndk/* 2>/dev/null | sort -V | tail -1)
[ -d "$ndk" ] || { echo "no Android NDK: install one with the SDK manager" >&2; exit 1; }
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
api_target=${platform##*android-}
api_min=26 # AAudio, which the sound output needs
host=$(uname -s | tr '[:upper:]' '[:lower:]')-x86_64
llvm=$ndk/toolchains/llvm/prebuilt/$host/bin
export ANDROID_HOME=$sdk ANDROID_SDK_ROOT=$sdk ANDROID_NDK_ROOT=$ndk ANDROID_NDK_HOME=$ndk

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
IFS=.- read -r major minor patch _ <<<"$version"
code=$((major * 10000 + minor * 100 + patch))

work=target/android
rm -rf "$work/apk"; mkdir -p "$work/apk" dist

for abi in "${abis[@]}"; do
    case $abi in
    arm64-v8a) triple=aarch64-linux-android ;;
    x86_64) triple=x86_64-linux-android ;;
    *) echo "unknown ABI $abi (arm64-v8a, x86_64)" >&2; exit 2 ;;
    esac
    rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
    env=${triple//-/_}
    clang=$llvm/$triple$api_min-clang
    export "CARGO_TARGET_${env^^}_LINKER=$clang" "CC_$env=$clang" "CXX_$env=$clang++" "AR_$env=$llvm/llvm-ar"
    cargo build --profile "$profile" --target "$triple" -p nodewright-android
    mkdir -p "$work/apk/lib/$abi"
    cp "target/$triple/$profile/libnodewright.so" "$work/apk/lib/$abi/"
done

sed "s/@VERSION@/$version/g" packaging/android/AndroidManifest.xml > "$work/AndroidManifest.xml"
"$tools/aapt2" compile --dir packaging/android/res -o "$work/res.zip"
"$tools/aapt2" link -o "$work/unsigned.apk" -I "$platform/android.jar" \
    --manifest "$work/AndroidManifest.xml" "$work/res.zip" \
    --min-sdk-version "$api_min" --target-sdk-version "$api_target" \
    --version-code "$code" --version-name "$version"
mkdir -p "$work/apk/assets"
cp LICENSE "$work/apk/assets/"
# The licence of every crate in the app, as the desktop archives carry
# (scripts/package.sh). A release must have it; a quick test build may skip it.
if command -v cargo-about >/dev/null; then
    notices=$work/apk/assets/THIRD-PARTY-LICENSES.txt
    cargo about generate -c packaging/about.toml --workspace packaging/about.hbs -o "$notices"
    { printf -- '-%.0s' {1..80}; printf '\n'; cat packaging/fira-mono-OFL.txt; } >> "$notices"
elif [ "$profile" = dist ]; then
    echo "needs cargo-about for the licence notices: cargo install cargo-about" >&2
    exit 1
else
    echo "warning: no cargo-about, so this build has no third-party licence notices" >&2
fi
(cd "$work/apk" && zip -qr ../unsigned.apk lib assets)
"$tools/zipalign" -f -P 16 4 "$work/unsigned.apk" "$work/aligned.apk"

ks=${NODEWRIGHT_KEYSTORE:-$work/debug.keystore}
pass=${NODEWRIGHT_KEYSTORE_PASS:-android}
alias=${NODEWRIGHT_KEY_ALIAS:-androiddebugkey}
if [ ! -f "$ks" ] && [ -z "${NODEWRIGHT_KEYSTORE:-}" ]; then
    keytool -genkeypair -keystore "$ks" -storepass android -keypass android \
        -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Nodewright debug" >/dev/null
fi
out=dist/nodewright-$version-android.apk
"$tools/apksigner" sign --ks "$ks" --ks-pass "pass:$pass" --ks-key-alias "$alias" --out "$out" "$work/aligned.apk"
ls -l "$out"
