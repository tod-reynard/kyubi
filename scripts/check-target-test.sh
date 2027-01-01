#!/usr/bin/env sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Test that `just check` gives each git worktree its own result
# (`just check-target-test`; docs/testing-and-automation.md, One target
# directory per worktree). A throwaway repository holds a workspace with one
# crate, `toy`, which uses `dep`, a crate outside the workspace that stands in
# for a registry dependency. Worktree `a` changes `toy` so that clippy warns
# about a variable named `only_in_a`; `b` leaves it alone; `c` adds its own
# warning, `only_in_c`. Every worktree's sources are made older than `a`'s
# build, as a worktree's are when another agent builds after it was checked
# out. Then:
#
# 1. the control: with one target directory shared by all, clippy in `b`
#    reports `a`'s warning, which is in no file of `b`. This is the failure
#    the per-worktree directory prevents; should cargo ever stop replaying,
#    the control fails and says so, since the later checks would then prove
#    nothing;
# 2. scripts/check-target.sh names a different directory under each
#    worktree's own root, and with it `a` gets its warning and `b` a clean
#    result;
# 3. a directory seeded from the shared one (scripts/check-seed.py, as
#    `just check` seeds a new worktree's from the main checkout's) has `dep`
#    fresh, so cargo does not check it again, and `b` is still clean while
#    `c`, with warnings denied as `just check` denies them, fails on its own
#    warning and not on `a`'s;
# 4. KYUBI_CHECK_TARGET, when set, is the directory.
#
# It needs git, cargo with clippy, and uv; the builds take a few seconds.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
resolve="$here/check-target.sh"
seed="$here/check-seed.py"
toolchain="$here/../rust-toolchain.toml"

unset KYUBI_CHECK_TARGET CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR
# Warnings stay warnings unless a check denies them, so each run's verdict is
# its printed diagnostics.
export CARGO_BUILD_WARNINGS=warn
export CARGO_TERM_COLOR=never
# No privacy guard in a repository for a moment (scripts/cloud.sh).
export GIT_TEMPLATE_DIR=

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fail() {
    echo "check-target-test: FAILED: $*" >&2
    exit 1
}

git_() {
    git -c user.name=test -c user.email=test@example.invalid -c init.defaultBranch=main "$@"
}

toy() { # toy <worktree> <statement>: give toy's function that first line
    printf 'pub fn answer() -> u32 {\n    %s\n    dep::one()\n}\n' "$2" >"$1/toy/src/lib.rs"
}

age() { # age <worktree>: make its files older than any build here
    find "$1" -name .git -prune -o -type f -exec touch -t 202001010000 {} +
}

# The dependency, outside every worktree, and the repository.
mkdir -p "$work/dep/src" "$work/main/toy/src"
printf '[package]\nname = "dep"\nversion = "0.1.0"\nedition = "2024"\npublish = false\n' >"$work/dep/Cargo.toml"
printf 'pub fn one() -> u32 {\n    1\n}\n' >"$work/dep/src/lib.rs"
cd "$work/main"
git_ init -q
cp "$toolchain" rust-toolchain.toml
printf '/target/\n' >.gitignore
printf '[workspace]\nmembers = ["toy"]\nresolver = "3"\n' >Cargo.toml
printf '[package]\nname = "toy"\nversion = "0.1.0"\nedition = "2024"\npublish = false\n\n[dependencies]\ndep = { path = "../../dep" }\n' >toy/Cargo.toml
toy . 'let _ = 0;'
cargo generate-lockfile -q
git_ add -A
git_ commit -q -m toy
for w in a b c; do
    git_ worktree add -q --detach "$work/$w"
done
toy "$work/a" 'let only_in_a = 2;'
toy "$work/c" 'let only_in_c = 3;'
age "$work/b"
age "$work/c"

check() { # check <worktree> <target dir>: clippy's output there; fails the test if clippy fails
    (cd "$1" && CARGO_TARGET_DIR="$2" cargo clippy --workspace --all-targets 2>&1) ||
        fail "clippy failed in $(basename "$1"): see the output above"
}

has() { printf '%s\n' "$1" | grep -q "$2"; }

# 1. The control: one directory for every worktree.
shared="$work/shared"
out=$(check "$work/a" "$shared")
has "$out" only_in_a || fail "a's own warning is missing from a's run in the shared directory: $out"
out=$(check "$work/b" "$shared")
has "$out" only_in_a ||
    fail "the control did not reproduce: in one shared directory, b's run no longer reports a's warning. Cargo may have stopped replaying another worktree's build; revisit scripts/check-target.sh and this test. Output: $out"
echo "check-target-test: control: in one shared directory, b's clippy reported a's warning"

# 2. The resolver: a directory per worktree.
dir_a=$(cd "$work/a" && sh "$resolve")
dir_b=$(cd "$work/b" && sh "$resolve")
[ "$dir_a" != "$dir_b" ] || fail "both worktrees resolve to $dir_a"
case "$dir_a" in */a/target/check) ;; *) fail "a resolves to $dir_a, not under its own root" ;; esac
case "$dir_b" in */b/target/check) ;; *) fail "b resolves to $dir_b, not under its own root" ;; esac
out=$(check "$work/a" "$dir_a")
has "$out" only_in_a || fail "a's own warning is missing from a's run in its own directory: $out"
out=$(check "$work/b" "$dir_b")
if has "$out" 'only_in_a\|^warning'; then
    fail "b's run in its own directory reported a warning that is not in b: $out"
fi
echo "check-target-test: each worktree has its own directory, and each got its own result"

# 3. Seeding from the shared directory, which holds a's build, newer than
#    b's and c's sources.
seeded_b="$work/seeded-b"
seeded_c="$work/seeded-c"
(cd "$work/b" && uv run --no-project python "$seed" "$seeded_b" "$shared") >/dev/null
(cd "$work/c" && uv run --no-project python "$seed" "$seeded_c" "$shared") >/dev/null
[ -d "$seeded_b" ] && [ -d "$seeded_c" ] || fail "check-seed.py made no directory"
out=$(check "$work/b" "$seeded_b")
if has "$out" 'only_in_a\|^warning'; then
    fail "b's run in a seeded directory reported a warning that is not in b: $out"
fi
if has "$out" 'Checking dep '; then
    fail "the seed did not keep the dependency fresh: $out"
fi
has "$out" 'Checking toy ' || fail "b's own crate was not checked in the seeded directory: $out"
if out=$(cd "$work/c" && CARGO_TARGET_DIR="$seeded_c" CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets 2>&1); then
    fail "c's clippy passed in a seeded directory with its own warning denied: $out"
fi
has "$out" only_in_c || fail "c's own warning is missing from its seeded run: $out"
if has "$out" only_in_a; then
    fail "c's seeded run reported a's warning: $out"
fi
echo "check-target-test: a seeded directory keeps the dependency fresh and checks each worktree's own crate"

# 4. The override.
dir=$(cd "$work/b" && KYUBI_CHECK_TARGET="$work/elsewhere" sh "$resolve")
[ "$dir" = "$work/elsewhere" ] || fail "KYUBI_CHECK_TARGET was set but $dir was named"
echo "check-target-test: KYUBI_CHECK_TARGET names the directory when set"
echo "check-target-test: passed"
