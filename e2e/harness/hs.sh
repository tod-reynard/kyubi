#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Starts and stops a throwaway tuwunel for the end-to-end harness. Runs inside
# the harness's WSL2 distribution on Windows, or natively on Linux.
#
#   hs.sh start <run-dir> <port> <token> <config-template>
#   hs.sh stop  <run-dir>
#   hs.sh log   <run-dir>   prints the server log, for the artifacts
#
# The server's database, log and pid file live under <run-dir>, a directory
# inside the distribution that `stop` deletes.
set -eu

cmd=$1
run=$2

case "$cmd" in
start)
    port=$3
    token=$4
    template=$5
    mkdir -p "$run/db"
    sed -e "s|@DATABASE@|$run/db|" -e "s|@PORT@|$port|" -e "s|@TOKEN@|$token|" \
        "$template" > "$run/tuwunel.toml"
    nohup /opt/tuwunel/current/tuwunel -c "$run/tuwunel.toml" \
        > "$run/tuwunel.log" 2>&1 < /dev/null &
    echo $! > "$run/pid"
    i=0
    until curl -fsS "http://127.0.0.1:$port/_matrix/client/versions" > /dev/null 2>&1; do
        i=$((i + 1))
        if [ "$i" -ge 150 ] || ! kill -0 "$(cat "$run/pid")" 2>/dev/null; then
            echo "tuwunel did not become healthy; its log follows" >&2
            cat "$run/tuwunel.log" >&2
            exit 1
        fi
        sleep 0.2
    done
    echo "healthy http://127.0.0.1:$port"
    ;;
stop)
    if [ -f "$run/pid" ]; then
        kill "$(cat "$run/pid")" 2>/dev/null || true
        i=0
        while kill -0 "$(cat "$run/pid")" 2>/dev/null && [ "$i" -lt 50 ]; do
            i=$((i + 1))
            sleep 0.1
        done
        kill -9 "$(cat "$run/pid")" 2>/dev/null || true
    fi
    rm -rf "$run"
    ;;
log)
    cat "$run/tuwunel.log"
    ;;
*)
    echo "usage: hs.sh start <run-dir> <port> <token> <template> | stop <run-dir> | log <run-dir>" >&2
    exit 2
    ;;
esac
