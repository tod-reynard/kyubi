#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs CI's Windows automation build of one commit where `kyubi-ctl
# launch` takes it, so a live session needs no local build (`just ctl-fetch`;
# docs/testing-and-automation.md, CI-built binaries for live sessions):
#
#   ctl-fetch.sh [<commit>]          download the artifact
#                                    automation-windows-<sha> of ci.yml's
#                                    gui-windows job for <commit> (HEAD by
#                                    default) with `gh run download`
#   ctl-fetch.sh --from <dir> [<commit>]
#                                    install from a directory that already
#                                    holds the artifact's files
#
# It writes <target>/kyubi-ctl/bin/dev/: kyubi.exe and its build-ID sidecar
# kyubi.build-id (the SHA-256 that `kyubi-ctl` compares for `stale_build`),
# kyubi-ctl.exe, kyubi-e2e-seed.exe (for `just e2e-up --fetched`) and
# `fetched`, the commit the files were built from. Run the fetched kyubi-ctl
# as target/kyubi-ctl/bin/dev/kyubi-ctl.exe. The binaries find the worktree
# they sit in at run time, so its harness port and fixture file are theirs.
# Only runs of a push to this repository are used, never a pull request's.
set -eu

die() {
    echo "ctl-fetch: $*" >&2
    exit 2
}

from=""
commit=HEAD
while [ $# -gt 0 ]; do
    case "$1" in
    --from) from=$2; shift 2 ;;
    -*) die "unknown option $1" ;;
    *) commit=$1; shift ;;
    esac
done

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) ;;
*) die "CI builds the automation binaries for Windows only; run \`just automation-build\` here" ;;
esac

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN="$TARGET/kyubi-ctl/bin/dev"
sha=$(git -C "$ROOT" rev-parse --verify "$commit^{commit}") || die "no commit $commit"
name=automation-windows-$sha
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ -z "$from" ]; then
    command -v gh > /dev/null 2>&1 || die "gh is not installed"
    # Every completed run of ci.yml for the commit from a push; the first
    # one that holds the artifact wins.
    runs=$(gh run list --workflow ci.yml --commit "$sha" --event push --limit 20 \
        --json databaseId,status --jq '.[] | select(.status == "completed") | .databaseId')
    [ -n "$runs" ] || die "no completed ci run for $sha from a push; has the commit been pushed and its run finished?"
    for run in $runs; do
        if gh run download "$run" --name "$name" --dir "$work/dl" > /dev/null 2>&1; then
            from=$work/dl
            echo "ctl-fetch: downloaded $name from run $run"
            break
        fi
    done
    [ -n "$from" ] || die "no run for $sha holds the artifact $name (the gui-windows job may have failed before its upload, or the artifact expired after 14 days)"
fi

for f in kyubi.exe kyubi.build-id kyubi-ctl.exe kyubi-e2e-seed.exe commit; do
    [ -f "$from/$f" ] || die "$from lacks $f"
done
[ "$(tr -d '\r\n' < "$from/commit")" = "$sha" ] ||
    die "the files in $from were built from $(cat "$from/commit"), not $sha"
sum=$(sha256sum < "$from/kyubi.exe")
sum=${sum%% *}
[ "$sum" = "$(tr -d '\r\n' < "$from/kyubi.build-id")" ] ||
    die "kyubi.exe does not match its build-ID sidecar"

mkdir -p "$BIN"
for f in kyubi.exe kyubi-ctl.exe kyubi-e2e-seed.exe; do
    # A copy under another name first, then a rename: a half-written
    # binary never sits under the name launch reads.
    cp "$from/$f" "$BIN/$f.part"
    mv -f "$BIN/$f.part" "$BIN/$f"
done
printf '%s\n' "$sum" > "$BIN/kyubi.build-id"
printf '%s\n' "$sha" > "$BIN/fetched"
echo "ctl-fetch: installed the automation build of $sha in $BIN"
echo "ctl-fetch: run $BIN/kyubi-ctl.exe; start the harness with \`just e2e-up --fetched\`"
