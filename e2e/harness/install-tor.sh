#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs the private Tor network's pieces for the end-to-end harness's
# `tor` tier (D44; docs/testing-and-automation.md, "A private Tor network"):
# the Debian `tor` package at a pinned version, and chutney at a pinned
# commit in a virtual environment. Runs as root inside the harness's own WSL2
# distribution on Windows (Q81) or on a Linux CI runner. Idempotent.
#
# The Debian package would start a tor daemon on the public Tor network the
# moment it is installed. Its units are masked and policy-rc.d refuses every
# start first, so no tor process runs here except the ones the harness
# starts, on the private network or, for `tor-live` only, as the onion
# service host.
set -eu

TOR_VERSION=0.4.9.15-0+deb13u1
CHUTNEY_COMMIT=d82e6a36ba961543fbf846b3673216ac24aa4b13
CHUTNEY_URL=https://gitlab.torproject.org/tpo/core/chutney.git
DEST=/opt/chutney

# No package may start a service during this install.
POLICY=/usr/sbin/policy-rc.d
policy_created=0
if [ ! -e "$POLICY" ]; then
    printf '#!/bin/sh\nexit 101\n' > "$POLICY"
    chmod 0755 "$POLICY"
    policy_created=1
fi
if command -v systemctl > /dev/null 2>&1; then
    systemctl mask tor.service tor@default.service > /dev/null 2>&1 || true
fi

# Only a Debian 13 runtime has the pinned package. Elsewhere nothing is
# installed, and the `tor` tier reports SKIPPED reason=no-tor-runtime.
if ! command -v apt-get > /dev/null 2>&1; then
    echo "install-tor: no apt-get here; the tor tiers will be skipped" >&2
    [ "$policy_created" = 1 ] && rm -f "$POLICY"
    exit 0
fi
installed=$(dpkg-query -W -f '${Version}' tor 2> /dev/null || true)
if [ "$installed" != "$TOR_VERSION" ]; then
    apt-get update -qq
    if ! apt-cache madison tor | grep -q " $TOR_VERSION "; then
        echo "install-tor: tor $TOR_VERSION is not available here; the tor tiers will be skipped" >&2
        [ "$policy_created" = 1 ] && rm -f "$POLICY"
        exit 0
    fi
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        "tor=$TOR_VERSION" git python3 python3-venv ca-certificates curl
fi
if command -v systemctl > /dev/null 2>&1; then
    systemctl stop tor.service tor@default.service > /dev/null 2>&1 || true
fi
[ "$policy_created" = 1 ] && rm -f "$POLICY"

if [ -x "$DEST/venv/bin/chutney" ] && [ "$(git -C "$DEST/src" rev-parse HEAD 2> /dev/null)" = "$CHUTNEY_COMMIT" ]; then
    echo "chutney $CHUTNEY_COMMIT already installed at $DEST"
else
    rm -rf "$DEST"
    mkdir -p "$DEST"
    git -c advice.detachedHead=false clone -q "$CHUTNEY_URL" "$DEST/src"
    git -C "$DEST/src" -c advice.detachedHead=false checkout -q "$CHUTNEY_COMMIT"
    python3 -m venv "$DEST/venv"
    "$DEST/venv/bin/pip" install -q "$DEST/src"
fi
tor --version | head -n 1
echo "chutney $(git -C "$DEST/src" rev-parse --short HEAD) at $DEST/venv/bin/chutney"
