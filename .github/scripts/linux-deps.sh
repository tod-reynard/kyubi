#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# System libraries GPUI links on Linux (xkbcommon, Wayland, X11, Vulkan,
# fontconfig). The list is inferred from GPUI's platform crates and not yet
# checked against gpui-component's CI.
set -euo pipefail
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libvulkan-dev libfontconfig-dev libfreetype-dev libx11-xcb-dev \
  libxcb1-dev libdbus-1-dev nasm
