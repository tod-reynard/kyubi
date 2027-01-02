#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Copy into $1 the libraries the AppImage brings along (D800), with their
# copyright files, from the Debian container that built the programs: what
# kyubi links to and not every desktop has. Qt's desktops have
# libxkbcommon-x11, GNOME's need not. scripts/package.py lists what the
# programs may ask of the system instead.
set -euo pipefail
mkdir -p "$1"
# awk reads the list to its end: leaving at the match stops ldconfig with
# SIGPIPE when it is still writing, which pipefail makes an error (B1554).
for library in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  path=$(ldconfig -p | awk -v name="$library" '$1 == name && !seen++ { print $NF }')
  cp -L "$path" "$1/$library"
  package=$(dpkg -S "$(readlink -f "$path")" | cut -d: -f1)
  cp "/usr/share/doc/$package/copyright" "$1/$package.copyright"
done
# The C++ library is inside the programs (scripts/release_build.py).
package=$(dpkg -S "$(readlink -f "$(g++ -print-file-name=libstdc++.a)")" | cut -d: -f1)
cp "/usr/share/doc/$package/copyright" "$1/$package.copyright"
ls -l "$1"
