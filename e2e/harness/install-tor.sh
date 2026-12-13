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
#
# tor is pinned per distribution (docs/dependencies.md, Harness programs):
# Debian 13, the harness's WSL2 distribution, and Ubuntu 26.04, the image of
# CI's Linux runners, whose own build of tor the `e2e` job installs so the
# tier runs there. Any other runtime installs nothing, and the tier reports
# SKIPPED reason=no-tor-runtime.
set -eu

os_id=$(. /etc/os-release 2> /dev/null && printf '%s:%s' "${ID:-}" "${VERSION_ID:-}") || os_id=unknown
case "$os_id" in
debian:13) TOR_VERSION=0.4.9.15-0+deb13u1 ;;
ubuntu:26.04) TOR_VERSION=0.4.9.11-0ubuntu0.26.04.1 ;;
*)
    echo "install-tor: no tor is pinned for $os_id; the tor tiers will be skipped" >&2
    exit 0
    ;;
esac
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

# Without apt-get, or without the pinned version in its archive, nothing is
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
