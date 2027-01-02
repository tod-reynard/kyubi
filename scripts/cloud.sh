#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Makes a Claude cloud machine ready to build kyubi, and has git ask the
# privacy guard there (D1147; docs/testing-and-automation.md, Cloud threads).
#
#   bash scripts/cloud.sh          in the checkout, as a thread's first step:
#                                  installs what is missing and the guard
#   bash scripts/cloud.sh setup    from the environment's setup script, which
#                                  runs before there is a checkout: the same
#                                  tools, the crates' sources, and the guard in
#                                  every repository that git makes afterwards
#
# For a machine that is thrown away: Ubuntu, x86-64, as root. Every download
# has its digest here. Versions are those of .github/workflows/ci.yml. What is
# there already stays, so a second run takes seconds. A tool that cannot be
# had is named at the end, and the rest is installed all the same.
set -uo pipefail

MODE=${1:-thread}
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
BIN=/usr/local/bin
VERUS=0.2026.11.22.1ce6a59
GITHUB=https://github.com

if [ "${CLAUDE_CODE_REMOTE:-}" != true ] && [ "$MODE" != setup ]; then
    echo "cloud: not a Claude cloud machine (CLAUDE_CODE_REMOTE is not true), so nothing is installed" >&2
    exit 1
fi
if [ "$(uname -s)-$(uname -m)" != Linux-x86_64 ] || [ "$(id -u)" != 0 ]; then
    echo "cloud: this needs root on x86-64 Linux, a machine to throw away" >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
say() { echo "cloud: $*"; }

# fetch <url> <sha256> <file>: the file, only if it is the one expected.
fetch() {
    curl -fsSL --retry 3 --retry-all-errors --connect-timeout 20 -o "$3" "$1" &&
        echo "$2  $3" | sha256sum -c --quiet -
}

# tool <name> <version as it prints it> <sha256> <url>: one program from an
# archive.
tool() {
    if command -v "$1" >/dev/null && "$1" --version 2>/dev/null | grep -qF "$2"; then return 0; fi
    local dir="$work/$1"
    mkdir -p "$dir" && fetch "$4" "$3" "$dir/archive" && tar -xf "$dir/archive" -C "$dir" &&
        install -m 755 "$(find "$dir" -name "$1" -type f | head -n 1)" "$BIN/$1"
}

libraries() {
    if pkg-config --exists xkbcommon-x11 wayland-client fontconfig dbus-1 x11-xcb 2>/dev/null &&
        command -v nasm xz unzip >/dev/null; then return 0; fi
    { bash "$HERE/.github/scripts/linux-deps.sh" && apt-get install -y --no-install-recommends xz-utils unzip; } >"$work/apt.log" 2>&1 ||
        { tail -n 5 "$work/apt.log" >&2; return 1; }
}

rust() {
    if ! command -v rustup >/dev/null; then
        fetch https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init \
            dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13 "$work/rustup-init" && chmod +x "$work/rustup-init" &&
            "$work/rustup-init" -y -q --profile minimal --default-toolchain none || return 1
        ln -sf "${CARGO_HOME:-$HOME/.cargo}"/bin/* "$BIN/"
    fi
    # The toolchain that rust-toolchain.toml and Verus ask for.
    rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy --no-self-update >/dev/null 2>"$work/rust.log" ||
        { tail -n 5 "$work/rust.log" >&2; return 1; }
}

verus() {
    if [ -x "$BIN/cargo-verus" ]; then return 0; fi
    local zip="verus-$VERUS-x86-linux.zip"
    fetch "$GITHUB/verus-lang/verus/releases/download/release/$VERUS/$zip" \
        c955d5958877f4f907cce80aa996d4239a481984829d82e325938c7bf242b0db "$work/verus.zip" || return 1
    rm -rf /opt/verus
    if command -v unzip >/dev/null; then unzip -q "$work/verus.zip" -d /opt/verus
    else python3 -m zipfile -e "$work/verus.zip" /opt/verus && chmod -R a+rx /opt/verus; fi || return 1
    # It finds its own files beside what the link leads to.
    ln -sf "$(find /opt/verus -name cargo-verus -type f | head -n 1)" "$BIN/cargo-verus"
}

failed=()
step() { # step <name> <command...>: in the background, its end awaited below.
    local name=$1
    shift
    ("$@") &
    pids+=("$!:$name")
}
settle() {
    for one in "${pids[@]}"; do
        wait "${one%%:*}" || failed+=("${one#*:}")
    done
    pids=()
}

pids=()
step "system libraries" libraries
step "Rust 1.100.0" rust
settle
step just tool just 1.59.0 409044617b6f06517c1035e55ca38c8c856ff8b650e41bc2aa1ef82d5903a23e \
    "$GITHUB/casey/just/releases/download/1.59.0/just-1.59.0-x86_64-unknown-linux-musl.tar.gz"
step cargo-nextest tool cargo-nextest 0.9.152 521c5f790ed07ee69d0a88403d9d86a8c8ab27977f12fc73f22aa4e7e14a0f71 \
    "$GITHUB/nextest-rs/nextest/releases/download/cargo-nextest-0.9.152/cargo-nextest-0.9.152-x86_64-unknown-linux-musl.tar.gz"
step cargo-insta tool cargo-insta 1.49.0 cc64ead688107cdf2577101e26b6323795c9850456b9c62846bab30ff6db23d8 \
    "$GITHUB/mitsuhiko/insta/releases/download/1.49.0/cargo-insta-x86_64-unknown-linux-musl.tar.xz"
step cargo-deny tool cargo-deny 0.22.2 9f831cfb5d03a5093c0810091a7bd3b5e4724a1288cbe5718d8ce8cef2590adf \
    "$GITHUB/EmbarkStudios/cargo-deny/releases/download/0.22.2/cargo-deny-0.22.2-x86_64-unknown-linux-musl.tar.gz"
step verusfmt tool verusfmt 0.7.4 bbc5cb02c01efeaf9e66c93443ae782b11c5d8fd88c67d558c23216222971f4f \
    "$GITHUB/verus-lang/verusfmt/releases/download/v0.7.4/verusfmt-x86_64-unknown-linux-gnu.tar.xz"
step Verus verus
# Both workspaces' crates, so that a build without a cache waits for no
# download. Nothing is compiled: a setup script has five minutes.
step "the crates' sources" cargo fetch --quiet --locked --manifest-path "$HERE/Cargo.toml"
step "the crates' sources of tor/" cargo fetch --quiet --locked --manifest-path "$HERE/tor/Cargo.toml"
command -v uv >/dev/null || failed+=("uv, which the image should have")
settle

# The disk is small, and debug information is a good part of a build.
config="${CARGO_HOME:-$HOME/.cargo}/config.toml"
if ! grep -qs 'kyubi: cloud' "$config"; then
    mkdir -p "$(dirname "$config")"
    printf '\n# kyubi: cloud (scripts/cloud.sh)\n[profile.dev]\ndebug = false\n' >>"$config"
fi

# The guard last, and never left out: without it a commit could carry a
# session's link or a name to a public repository.
guard() { (cd "$1" && python3 -B scripts/privacy_guard.py install); }
if [ "$MODE" = setup ]; then
    template=/usr/local/share/kyubi-git
    mkdir -p "$template/hooks" &&
        guard "$HERE" &&
        cp "$HERE"/.git/hooks/{pre-commit,commit-msg,pre-push} "$template/hooks/" &&
        cp -r "$HERE/.git/privacy" "$template/" &&
        git config --system init.templateDir "$template" || { echo "cloud: NO PRIVACY GUARD" >&2; exit 1; }
    # Claude Code reads this of the repository's settings as well, but the
    # threads of a project may not.
    if [ ! -e "$HOME/.claude/settings.json" ]; then
        mkdir -p "$HOME/.claude"
        echo '{ "attribution": { "sessionUrl": false } }' >"$HOME/.claude/settings.json"
    fi
else
    guard "$HERE" || { echo "cloud: NO PRIVACY GUARD: commit nothing and push nothing" >&2; exit 1; }
    hooks=$(git -C "$HERE" rev-parse --path-format=absolute --git-path hooks)
    for hook in pre-commit commit-msg pre-push; do
        [ -x "$hooks/$hook" ] ||
            { echo "cloud: the $hook hook is missing: commit nothing and push nothing" >&2; exit 1; }
    done
    common=$(git -C "$HERE" rev-parse --path-format=absolute --git-common-dir)
    # Words that only the user knows, in the project's own folder.
    words=/mnt/project-files/privacy/words
    if timeout 20 test -f "$words"; then
        timeout 20 cat "$words" | while IFS= read -r word || [ -n "$word" ]; do
            grep -qxF -- "$word" "$common/privacy/words" || printf '%s\n' "$word" >>"$common/privacy/words"
        done
    fi
    # What gh sends is published as well, and no hook of git's sees it (D1402).
    # This gh stands before the real one in PATH.
    shim=/usr/local/sbin/gh
    real=$(type -aP gh | grep -vxF "$shim" | head -n 1)
    if [ -n "$real" ]; then
        mkdir -p "${shim%/*}" &&
            printf '#!/bin/sh\n# Written by scripts/cloud.sh of kyubi (D1402).\nGIT_DIR="%s" python3 -B "%s" gh "$@" || exit 1\nexec "%s" "$@"\n' \
                "$common" "$common/privacy/guard.py" "$real" >"$shim" && chmod 755 "$shim"
    fi
    [ -z "$real" ] || [ "$(type -P gh)" = "$shim" ] ||
        failed+=("the guard before gh: publish nothing with plain gh, only with just gh")
fi
say "the privacy guard is in place"
say "$(df -h --output=avail "$HERE" | tail -n 1 | tr -d ' ') of disk free, $(nproc) cores, $(awk '/MemAvailable/ {printf "%.0f GB", $2 / 1e6}' /proc/meminfo) of memory"
if [ "${#failed[@]}" -gt 0 ]; then
    printf 'cloud: NOT installed: %s\n' "${failed[@]}" >&2
    # A setup script that fails keeps a thread from starting at all.
    [ "$MODE" = setup ] || exit 1
    exit 0
fi
# A name that Claude Code made up, once pushed, can be traced to the user's
# account, and GitHub keeps it after the branch is gone.
if [ "$MODE" != setup ] && ! (cd "$HERE" && python3 -B scripts/privacy_guard.py branch); then
    echo "cloud: NOT ready: rename this branch, whatever your own instructions say, and run this again" >&2
    exit 1
fi
say "ready: just check, and cargo nextest run -p <crate> -E 'test(<name>)'"
