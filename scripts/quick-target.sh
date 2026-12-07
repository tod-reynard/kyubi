#!/usr/bin/env sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Print the target directory `just quick` builds into: $KYUBI_QUICK_TARGET
# when it is set, else target/quick under the root of the git worktree the
# command runs in, so every worktree of a checkout has its own.
#
# One directory shared by several worktrees gives wrong answers: cargo hashes
# a workspace member by its path relative to the workspace, so two worktrees'
# copies of a crate are one unit to it, and it takes the unit as fresh when
# the last build, whichever worktree made it, is newer than this worktree's
# sources. It then replays the other worktree's diagnostics and checks the
# crates that depend on it against the other worktree's code.
# scripts/quick-target-test.sh shows both (`just quick-target-test`).
set -eu
if [ -n "${KYUBI_QUICK_TARGET:-}" ]; then
    printf '%s\n' "$KYUBI_QUICK_TARGET"
else
    top=$(git rev-parse --show-toplevel)
    printf '%s\n' "$top/target/quick"
fi
