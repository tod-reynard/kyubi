#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The Tor side of the end-to-end harness's `tor` and `tor-live` tiers (D44;
# docs/testing-and-automation.md, "A private Tor network"). Runs as root
# inside the harness's WSL2 distribution on Windows, or natively on Linux.
#
#   tor-net.sh private <run-dir> <hs-port>
#       starts the chutney network e2e/chutney/kyubi, writes the helper's
#       network file <run-dir>/arti.json, and hosts 127.0.0.1:<hs-port> as an
#       onion service on that network; prints `onion <name>`
#   tor-net.sh live <run-dir> <hs-port>
#       hosts 127.0.0.1:<hs-port> as an onion service on the public Tor
#       network; prints `onion <name>`. Only `just e2e --tier tor-live` runs it
#   tor-net.sh stop <run-dir>
#   tor-net.sh log <run-dir>    prints the onion host's and chutney's logs
#
# Everything lives under <run-dir>, which `stop` deletes. No tor process
# listens on anything but loopback: chutney binds 127.0.0.1 by default, and
# the onion host has no SOCKS port.
set -eu

CHUTNEY=/opt/chutney/venv/bin/chutney
HERE=$(cd "$(dirname "$0")" && pwd)
NETWORK="$HERE/../chutney/kyubi"

cmd=$1
run=$2

# Waits for the onion host's hostname file and its first descriptor upload.
wait_onion() {
    i=0
    until [ -s "$run/hs/hostname" ] && grep -q 'Uploaded hidden service descriptor' "$run/onion-info.log" 2> /dev/null; do
        i=$((i + 1))
        if [ "$i" -ge "$1" ] || ! kill -0 "$(cat "$run/onion.pid")" 2> /dev/null; then
            echo "the onion service did not come up; its log follows" >&2
            cat "$run/onion.log" >&2 || true
            exit 1
        fi
        sleep 1
    done
    echo "onion $(cat "$run/hs/hostname")"
}

start_onion() {
    mkdir -p "$run/hs" "$run/onion-data"
    chmod 0700 "$run/hs" "$run/onion-data"
    {
        cat "$run/onion-base.torrc"
        echo "DataDirectory $run/onion-data"
        echo "SocksPort 0"
        echo "Log notice file $run/onion.log"
        echo "Log info file $run/onion-info.log"
        echo "HiddenServiceDir $run/hs"
        echo "HiddenServicePort 80 127.0.0.1:$1"
    } > "$run/onion.torrc"
    nohup tor -f "$run/onion.torrc" > "$run/onion.stdout" 2>&1 < /dev/null &
    echo $! > "$run/onion.pid"
}

case "$cmd" in
private)
    port=$3
    rm -rf "$run"
    mkdir -p "$run"
    export CHUTNEY_DATA_DIR="$run/net"
    "$CHUTNEY" init --disable-ipv6 true --net-from-script-path "$NETWORK" > "$run/chutney.log" 2>&1
    if ! "$CHUTNEY" bootstrap >> "$run/chutney.log" 2>&1; then
        echo "chutney did not bootstrap; its log follows" >&2
        tail -n 60 "$run/chutney.log" >&2
        exit 1
    fi
    # chutney's arti.toml is an arti_client::TorClientConfig for this
    # network; the helper takes it as JSON and sets its own directories.
    python3 -c 'import json, sys, tomllib
c = tomllib.load(open(sys.argv[1], "rb"))
c.pop("storage", None)
json.dump(c, open(sys.argv[2], "w"))' "$run/net/nodes/arti.toml" "$run/arti.json"
    # The onion host joins the same network: the client node's network
    # lines, without its ports and paths.
    client=$(ls -d "$run"/net/nodes/*c | head -n 1)
    grep -E '^(TestingTorNetwork|DirAuthority|DirAllowPrivateAddresses|EnforceDistinctSubnets|AuthDirMaxServersPerAddr|ClientBootstrap|ClientDNSRejectInternalAddresses|ClientRejectInternalAddresses|CountPrivateBandwidth|ExtendAllowPrivateAddresses|AddressDisableIPv6|UseMicrodescriptors)' \
        "$client/torrc" > "$run/onion-base.torrc"
    start_onion "$port"
    wait_onion 400
    ;;
live)
    port=$3
    rm -rf "$run"
    mkdir -p "$run"
    : > "$run/onion-base.torrc"
    start_onion "$port"
    wait_onion 600
    ;;
stop)
    if [ -f "$run/onion.pid" ]; then
        kill "$(cat "$run/onion.pid")" 2> /dev/null || true
    fi
    if [ -d "$run/net" ]; then
        CHUTNEY_DATA_DIR="$run/net" "$CHUTNEY" stop > /dev/null 2>&1 || true
    fi
    sleep 1
    if [ -f "$run/onion.pid" ]; then
        kill -9 "$(cat "$run/onion.pid")" 2> /dev/null || true
    fi
    rm -rf "$run"
    ;;
log)
    for f in "$run/onion.log" "$run/onion-info.log" "$run/chutney.log"; do
        [ -f "$f" ] && { echo "== $f"; cat "$f"; }
    done
    ;;
*)
    echo "usage: tor-net.sh private|live <run-dir> <hs-port> | stop <run-dir> | log <run-dir>" >&2
    exit 2
    ;;
esac
