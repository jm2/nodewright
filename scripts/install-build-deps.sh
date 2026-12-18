#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install what building a Linux package needs, as root in a fresh container
# (release.yml): scripts/install-build-deps.sh deb|rpm|arch
#   deb   Debian or Ubuntu: then cargo-deb, scripts/package-linux.sh deb
#   rpm   Fedora (and its rustup): then scripts/package-linux.sh rpm
#   arch  Arch Linux (and its rust): then scripts/package-arch.sh
# Also the tools scripts/check-linux-install.sh runs.
set -euo pipefail
case ${1:-} in
deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends build-essential pkg-config curl ca-certificates \
        git xz-utils dpkg-dev libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev \
        appstream desktop-file-utils
    ;;
rpm)
    dnf install -y --setopt=install_weak_deps=False git gcc gcc-c++ make pkgconf-pkg-config \
        rustup rpm-build alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel \
        appstream desktop-file-utils
    ;;
arch)
    pacman -Syu --noconfirm --needed git rust alsa-lib systemd-libs wayland libxkbcommon \
        vulkan-icd-loader hicolor-icon-theme appstream desktop-file-utils
    ;;
*) echo "usage: scripts/install-build-deps.sh deb|rpm|arch" >&2; exit 2 ;;
esac
