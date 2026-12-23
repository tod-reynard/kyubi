#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# What ci.yml runs for this push (D93), printed as lines for $GITHUB_OUTPUT:
#
#   run=all    every job
#   run=docs   documentation alone changed: the `fmt` job alone
#   run=caches `gate` passed on this very commit, but master's build caches
#              are to be saved anew: the jobs that save one (D228)
#   run=none   `gate` already passed on this very commit, on the branch it
#              landed through, or the commit is master itself, to which
#              `just land` moves a lock it may not delete: nothing to repeat
#
# Master's run also saves the build caches every other run reads, which no
# other branch can do for them. So a commit that passed already still runs
# the jobs that save one on master when a lockfile or the toolchain changed,
# or a cache is missing: evicted from the repository's 10 GB, or never saved,
# as in a new fork. Whether the commit passed is never guessed: anything
# uncertain about that runs every job. It needs the history (a checkout
# with fetch-depth 0), uv, and GH_TOKEN with `checks: read` and
# `actions: read`.
set -euo pipefail

# The keys rust-cache gives the caches of ci.yml's jobs, without their hashes.
caches=(
  clippy-Linux clippy-Windows_NT test-Linux test-Windows_NT
  e2e-Linux gui-linux-Linux
)

answer() {
  echo "run=$1"
  echo "run=$1: $2" >&2
  exit 0
}

case "$GITHUB_EVENT_NAME" in
  push) base=origin/master ;;
  pull_request) base=origin/$GITHUB_BASE_REF ;;
  *) answer all "started by $GITHUB_EVENT_NAME" ;;
esac

if [ "$GITHUB_REF" = refs/heads/master ]; then
  base=$BEFORE
  passed=$(gh api "repos/$GITHUB_REPOSITORY/commits/$GITHUB_SHA/check-runs?check_name=gate&filter=all" \
    --jq '[.check_runs[] | select(.conclusion == "success" and .app.slug == "github-actions")] | length') || passed=0
  if [ "$passed" -gt 0 ]; then
    git diff --quiet "$base" HEAD -- Cargo.toml tor/Cargo.toml \
      Cargo.lock tor/Cargo.lock rust-toolchain.toml .cargo ||
      answer caches "the dependencies, their profiles or the toolchain changed, so the caches are saved anew"
    saved=$(gh api "repos/$GITHUB_REPOSITORY/actions/caches?ref=refs/heads/master&per_page=100" \
      --jq '.actions_caches[].key') || answer caches "the caches could not be listed"
    for cache in "${caches[@]}"; do
      grep -q "^v0-rust-$cache-" <<< "$saved" || answer caches "the cache $cache is missing"
    done
    answer none "gate passed on $GITHUB_SHA already"
  fi
fi

if [ "$(git rev-parse HEAD)" = "$(git rev-parse "$base")" ]; then
  answer none "this commit is on $base already"
fi

docs=$(KYUBI_CHECK_BASE=$base uv run --no-project python scripts/check-plan.py --docs-only)
if [ "$docs" = true ]; then
  answer docs "documentation alone changed since $base"
fi
answer all "more than documentation changed since $base"
