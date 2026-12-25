#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# System libraries GPUI links on Linux (xkbcommon, Wayland, X11, Vulkan,
# fontconfig), D-Bus, and NASM for aws-lc-sys. Inferred from GPUI's platform
# crates, then checked on 2026-12-07 against gpui-component v0.11.0's CI
# (script/install-linux.sh at e97fe43, the tag kyubi pins). Its extra
# libraries serve what kyubi does not build: libwebkit2gtk-4.1-dev (the
# webview; no wry in Cargo.lock), libasound2-dev (no alsa-sys), libssl-dev
# (no openssl-sys) and libzstd-dev (zstd-sys builds its own). The rest are
# compilers and Vulkan's validation layers, which the build does not need
# here. Every kyubi CI job on ubuntu-26.04 builds with this list.
set -euo pipefail
# The container app.yml builds in runs as root and has no sudo.
command -v sudo >/dev/null || sudo() { "$@"; }
# The runner image lists Microsoft's package server too, which nothing here
# uses, and one refusal from it (403, run 50005186422, 2026-12-17) fails the
# whole update.
{ grep -rlZ packages.microsoft.com /etc/apt/sources.list.d || true; } | xargs -0r $(command -v sudo || true) rm -f
sudo apt-get -o Acquire::Retries=3 update
sudo apt-get install -y --no-install-recommends \
  pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libvulkan-dev libfontconfig-dev libfreetype-dev libx11-xcb-dev \
  libxcb1-dev libdbus-1-dev nasm
