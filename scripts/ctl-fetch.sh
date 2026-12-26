#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs CI's automation build of one commit, for the system this runs on,
# where `kyubi-ctl launch` takes it, so a live session needs no local build
# (`just ctl-fetch`; docs/testing-and-automation.md, CI-built binaries for
# live sessions):
#
#   ctl-fetch.sh [<commit>]          download the artifact
#                                    automation-<os>-<sha> for <commit> (HEAD
#                                    by default) with `gh run download`
#   ctl-fetch.sh --from <dir> [<commit>]
#                                    install from a directory that already
#                                    holds the artifact's files
#
# on-ci.yml makes the artifact on request (`-f setup=automation`), and ci.yml's
# gui-windows job makes the Windows one. It can be downloaded as soon as it is
# uploaded, while the rest of the run goes on.
#
# It writes <target>/kyubi-ctl/bin/dev/: kyubi and its build-ID sidecar
# kyubi.build-id (the SHA-256 that `kyubi-ctl` compares for `stale_build`),
# kyubi-decoder and kyubi-player, which decode what was received, kyubi-ctl,
# kyubi-e2e-seed (for `just e2e-up --fetched`), each with .exe on Windows, and
# `fetched`, the commit the files were built from. Run the fetched kyubi-ctl
# from there. The binaries find the worktree they sit in at
# run time, so its harness port and fixture file are theirs. Only builds of
# this clone's own repository (origin's) are used, never those of a pull
# request from a fork.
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
MINGW* | MSYS* | CYGWIN*) os=windows exe=.exe ;;
Linux) os=linux exe= ;;
*) die "CI builds the automation binaries for Windows and Linux only; run \`just automation-build\` here" ;;
esac

ROOT=$(cd "$(dirname "$0")/.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
BIN="$TARGET/kyubi-ctl/bin/dev"
sha=$(git -C "$ROOT" rev-parse --verify "$commit^{commit}") || die "no commit $commit"
name=automation-$os-$sha
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

if [ -z "$from" ]; then
    command -v gh > /dev/null 2>&1 || die "gh is not installed"
    GH_REPO=$(cd "$ROOT" && uv run --no-project python scripts/origin_repo.py) || die "origin names no GitHub repository"
    export GH_REPO
    # A fork's pull request runs in this repository too, but its artifacts
    # carry the fork's head repository.
    run=$(gh api "repos/{owner}/{repo}/actions/artifacts?name=$name&per_page=20" --jq "
        [.artifacts[] | select(.expired == false and .workflow_run.head_sha == \"$sha\"
            and .workflow_run.head_repository_id == .workflow_run.repository_id)][0].workflow_run.id // empty")
    [ -n "$run" ] || die "CI has no build $name. Make one, about 10 minutes, with: just gh workflow run on-ci.yml --ref <branch at $sha> -f os=$os -f setup=automation -f run=true"
    gh run download "$run" --name "$name" --dir "$work/dl" || die "could not download $name from run $run"
    from=$work/dl
    echo "ctl-fetch: downloaded $name from run $run"
fi

for f in "kyubi$exe" kyubi.build-id "kyubi-decoder$exe" "kyubi-player$exe" "kyubi-ctl$exe" "kyubi-e2e-seed$exe" commit; do
    [ -f "$from/$f" ] || die "$from lacks $f"
done
[ "$(tr -d '\r\n' < "$from/commit")" = "$sha" ] ||
    die "the files in $from were built from $(cat "$from/commit"), not $sha"
sum=$(sha256sum < "$from/kyubi$exe")
sum=${sum%% *}
[ "$sum" = "$(tr -d '\r\n' < "$from/kyubi.build-id")" ] ||
    die "kyubi$exe does not match its build-ID sidecar"

mkdir -p "$BIN"
for f in "kyubi$exe" "kyubi-decoder$exe" "kyubi-player$exe" "kyubi-ctl$exe" "kyubi-e2e-seed$exe"; do
    # A copy under another name first, then a rename: a half-written
    # binary never sits under the name launch reads.
    cp "$from/$f" "$BIN/$f.part"
    chmod +x "$BIN/$f.part" # an artifact keeps no file modes
    mv -f "$BIN/$f.part" "$BIN/$f"
done
printf '%s\n' "$sum" > "$BIN/kyubi.build-id"
printf '%s\n' "$sha" > "$BIN/fetched"
echo "ctl-fetch: installed the automation build of $sha in $BIN"
echo "ctl-fetch: run $BIN/kyubi-ctl$exe; start the harness with \`just e2e-up --fetched\`"
