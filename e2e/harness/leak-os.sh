#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The network-leak harness's OS-level tier on Linux
# (docs/testing-and-automation.md, 11). `leak.sh --os` starts it when the
# user is root or `sudo -n` works; CI's leak-os-linux job runs it. It
# changes system state while it runs (a network namespace and a file under
# /etc/netns), so run it only in CI or with the owner's go-ahead.
#
# It makes a network namespace with only `lo` and a `dummy0` interface
# that carries the default routes, IPv4 and IPv6, and a resolv.conf whose
# nameserver is reached through `dummy0`. Anything the harness sends off
# loopback leaves by `dummy0`, where tcpdump captures it, and goes nowhere.
# Inside, as the invoking user, it runs:
#
# 1. the leak tier (leak.sh) with KYUBI_LEAK_OS=1, so each probe runs under
#    strace and its verdict requires every connection to go to the one
#    loopback address the run allows; tcpdump on dummy0 must capture
#    nothing;
# 2. the canaries (leak.sh --canaries): a probe connection to TEST-NET-1
#    and a system lookup of a `.invalid` name, each of which the verdict
#    must FAIL; tcpdump must capture the connection's packets.
#
# Prints `RAN tier=leak-os tests=N` or `FAILED tier=leak-os reason=...`,
# and keeps the captures and strace logs in $TARGET/leak/os/.

set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
OUT="$TARGET/leak/os"
NS="kyubi-leak-$$"

fail() {
    echo "leak-os: $2" >&2
    echo "FAILED tier=leak-os reason=$1"
    exit 1
}

if [ "$(id -u)" -eq 0 ]; then
    SUDO=""
    SUDO_E=""
else
    SUDO="sudo -n"
    # The tests keep the caller's whole environment (cargo's fingerprints
    # read some of it), so the step that starts them preserves it.
    SUDO_E="sudo -n -E"
    $SUDO true 2> /dev/null || {
        echo "SKIPPED tier=leak-os reason=not-elevated"
        exit 0
    }
fi
for tool in ip tcpdump strace setpriv; do
    command -v "$tool" > /dev/null 2>&1 || $SUDO sh -c "command -v $tool" > /dev/null 2>&1 \
        || fail "missing-$tool" "$tool is not installed"
done
STRACE=$(command -v strace)
# The tests run as the user who asked, never as root.
RUN_UID=${SUDO_UID:-$(id -u)}
RUN_GID=${SUDO_GID:-$(id -g)}

rm -rf "$OUT"
mkdir -p "$OUT"

# Build outside the namespace, where cargo may reach its registry; inside,
# cargo runs offline.
cd "$ROOT" || exit 1
cargo nextest run --locked --workspace --no-run > "$OUT/build.log" 2>&1 \
    || { tail -n 40 "$OUT/build.log"; fail build "the tests did not build"; }

TCPDUMP_PID=""
cleanup() {
    [ -n "$TCPDUMP_PID" ] && $SUDO kill -INT "$TCPDUMP_PID" 2> /dev/null
    $SUDO ip netns del "$NS" 2> /dev/null
    $SUDO rm -rf "/etc/netns/$NS"
}
trap cleanup EXIT INT TERM

$SUDO ip netns add "$NS" || fail namespace "ip netns add failed"
$SUDO ip -n "$NS" link set lo up
$SUDO ip -n "$NS" link add dummy0 type dummy
# No duplicate-address detection or router solicitations, so the kernel
# itself sends as little as it can on dummy0.
$SUDO ip netns exec "$NS" sysctl -qw net.ipv6.conf.dummy0.accept_dad=0 \
    net.ipv6.conf.dummy0.router_solicitations=0 net.ipv6.conf.dummy0.accept_ra=0
$SUDO ip -n "$NS" addr add 192.0.2.1/24 dev dummy0
$SUDO ip -n "$NS" addr add 2001:db8::1/64 dev dummy0 nodad
$SUDO ip -n "$NS" link set dummy0 up
$SUDO ip -n "$NS" route add default dev dummy0
$SUDO ip -n "$NS" -6 route add default dev dummy0
# `ip netns exec` mounts this over /etc/resolv.conf inside the namespace.
$SUDO mkdir -p "/etc/netns/$NS"
echo "nameserver 192.0.2.53" | $SUDO tee "/etc/netns/$NS/resolv.conf" > /dev/null

# Starts tcpdump on dummy0 into $1 and waits until it listens. The kernel's
# own IPv6 multicast housekeeping (MLD, solicitations) is filtered out.
capture() {
    : > "$OUT/$1.err"
    $SUDO ip netns exec "$NS" tcpdump -Z root -i dummy0 -n -U -w "$OUT/$1.pcap" \
        'not (icmp6 and ip6 dst net ff02::/16)' 2> "$OUT/$1.err" &
    TCPDUMP_PID=$!
    i=0
    until grep -q 'listening on' "$OUT/$1.err"; do
        i=$((i + 1))
        [ "$i" -gt 100 ] && fail capture "tcpdump did not start: $(cat "$OUT/$1.err")"
        sleep 0.1
    done
}

stop_capture() {
    sleep 1
    $SUDO kill -INT "$TCPDUMP_PID" 2> /dev/null
    wait "$TCPDUMP_PID" 2> /dev/null
    TCPDUMP_PID=""
    $SUDO chown "$RUN_UID:$RUN_GID" "$OUT/$1.pcap" 2> /dev/null
}

packets() {
    tcpdump -r "$OUT/$1.pcap" -n 2> /dev/null | wc -l
}

# Runs leak.sh with $@ inside the namespace as the user, offline.
in_namespace() {
    $SUDO_E ip netns exec "$NS" setpriv --reuid="$RUN_UID" --regid="$RUN_GID" --clear-groups \
        env PATH="$PATH" HOME="$HOME" \
        CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
        CARGO_TARGET_DIR="$TARGET" CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never \
        KYUBI_LEAK_OS=1 KYUBI_LEAK_OS_DIR="$OUT/sensor" KYUBI_LEAK_STRACE="$STRACE" \
        sh "$HERE/leak.sh" "$@"
}

ok=1
reasons=""

capture clean
in_namespace > "$OUT/clean.txt" 2>&1 || { ok=0; reasons="$reasons leak-tier"; }
stop_capture clean
cat "$OUT/clean.txt"
clean_packets=$(packets clean)
echo "leak-os: dummy0 during the clean runs: $clean_packets packet(s) (expects 0)"
if [ "$clean_packets" -ne 0 ]; then
    tcpdump -r "$OUT/clean.pcap" -n 2> /dev/null | head -n 20
    ok=0
    reasons="$reasons capture-not-empty"
fi

capture canaries
in_namespace --canaries > "$OUT/canaries.txt" 2>&1 || { ok=0; reasons="$reasons canary-verdict"; }
stop_capture canaries
cat "$OUT/canaries.txt"
canary_packets=$(packets canaries)
echo "leak-os: dummy0 during the canaries: $canary_packets packet(s) (expects at least 1)"
[ "$canary_packets" -ge 1 ] || { ok=0; reasons="$reasons canary-not-captured"; }

tests=$(($(grep -c '^LEAK ' "$OUT/clean.txt") + $(grep -c '^LEAK ' "$OUT/canaries.txt")))
if [ "$ok" -eq 1 ]; then
    echo "RAN tier=leak-os tests=$tests"
else
    echo "FAILED tier=leak-os reason=$(echo "$reasons" | sed 's/^ //; s/ /,/g')"
    exit 1
fi
