# Kyubi. Recipes for both Cargo workspaces (the root and tor/, D5), the lint
# canary, REUSE and the Markdown. Work compiles on CI (D93): `just fmt` and
# `just lint` before a commit, check.yml on a push, `just land` to check and
# land a feature, `just app-install` to install what landed (AGENTS.md,
# Committing). The recipes that compile are what CI runs, and work here too
# for whoever prefers local builds. Recipes run under sh; on Windows that is
# Git for Windows' sh, where rustc still finds MSVC's link.exe itself.
#
# The checks, from least to most (D95): `lint` builds nothing, `check` adds
# clippy and Verus on what changed, `ci` runs the gate's clippy, test and verify
# jobs in full. A `[doc]` line is what `just --list` shows; the comment above
# it is for whoever reads or edits the recipe.

# rumdl, the Markdown formatter and linter, pinned and run through uvx.
# Its settings are in .rumdl.toml.
rumdl := "uvx rumdl@0.3.8"

# reuse, the REUSE compliance checker. charset-normalizer is the encoding
# detector it needs on Windows, where libmagic is absent.
reuse := "uvx --from reuse[charset-normalizer]==6.3.0 reuse"

# What Python compiles holds the paths of the machine it ran on.
export PYTHONDONTWRITEBYTECODE := "1"

# Every warning fails the gate, without -D warnings busting the build cache.
export CARGO_BUILD_WARNINGS := "deny"

# The crates `just verify` runs Verus on, in this order: both verified crates,
# then the island crates whose graphs are cheap to check here, kyubi-settings
# and kyubi-media (docs/verification.md, Verified islands; `verify-heavy` has
# the other two). `just check` passes the list to scripts/check-plan.py.
verified := "kyubi-core kyubi-socks kyubi-settings kyubi-media"

# The crates `just erasure` builds with plain cargo, ghost code erased (Q13).
erased := "kyubi-core kyubi-socks"

# List the recipes.
[doc("List the recipes")]
default:
    @just --list

# The files of the verified islands (docs/verification.md, Verified islands).
# Their crates are formatted as ordinary Rust (`fmt-as-rust` in their
# manifests), and rustfmt does not look inside verus!{}, so verusfmt formats
# that part of these files. A new island adds its file here.
islands := ""

# Format Rust (verusfmt inside verus!, rustfmt elsewhere) and Markdown, then
# refresh the skill and agent mirrors.
[doc("Format the Rust and Markdown, and refresh the skill and agent mirrors")]
fmt:
    cargo verus fmt --all -- --edition 2024
    cargo verus fmt --all --manifest-path tor/Cargo.toml -- --edition 2024
    cargo fmt --manifest-path lint-canary/Cargo.toml
    cargo fmt --manifest-path fuzz/Cargo.toml
    [ -z "{{ islands }}" ] || verusfmt --verus-only --edition 2024 {{ islands }}
    {{ rumdl }} fmt .
    just sync-skills
    just sync-agents

# Each step prints what it runs. The sweep comes first, so a check never builds
# on top of copies nobody has used for days. CI is the gate (AGENTS.md,
# Committing); this runs CI's clippy, test and verify jobs here, to reproduce a
# CI failure locally.
[doc("Run CI's clippy, test and verify jobs here, to reproduce a failure (slow)")]
ci: sweep md-check skills-check agents-check reuse setting-keys-check upstream-lint own-name-check locks-check fmt-check clippy deny test verify erasure

# The checks that build nothing, for while you iterate (D83): Markdown, the
# skill and agent mirrors, REUSE, former setting keys, the list of what waits on other projects, the lock file
# of each workspace, the Rust format check of what changed
# (`fmt-check-changed`) and the scan of what shells can reach in verified code.
# `just check` runs them first; `just lint all` checks the format of every
# file.
[doc("Check formatting, Markdown, licences and the Verus API; builds nothing")]
lint scope="changed": privacy md-check skills-check agents-check reuse setting-keys-check upstream-lint own-name-check locks-check (fmt-check-changed scope) api-check

# `just lint`, then the cargo stages the branch's changes can affect, and only
# those (every stage with the scope `all`): clippy on the root workspace and
# on tor/ with warnings denied, `just verus` on each crate of `verified`
# and `just erase` on each of `erased`. scripts/check-plan.py compares the
# worktree, staged, unstaged and untracked files included, with its merge base
# with origin/master, and prints which stages run and why; without a merge
# base every stage runs, as under `just check all`. Documentation alone runs no
# cargo. The stages build into a check-only target directory of this
# worktree's own, <worktree>/target/check (KYUBI_CHECK_TARGET names another;
# scripts/check-target.sh). A new one is seeded with the main checkout's units
# of the registry crates (scripts/check-seed.py); it is swept first once a
# day. Nothing links GPUI or matrix-sdk and no test runs: CI does that. Agents
# leave it to check.yml, which runs its stages on CI (D93).
[doc("`just lint`, then clippy and Verus on what changed (`all`: on everything)")]
check scope="changed": (lint scope)
    #!/usr/bin/env sh
    set -eu
    case "{{ scope }}" in
        changed) all= ;;
        all) all=--all ;;
        *) echo "check: the scope is changed or all, not {{ scope }}" >&2; exit 2 ;;
    esac
    stages=$(uv run --no-project python scripts/check-plan.py $all --verified "{{ verified }}" --erased "{{ erased }}")
    if [ -z "$stages" ]; then
        echo "check: no cargo stage to run"
        exit 0
    fi
    dir=$(sh scripts/check-target.sh)
    # A new worktree's directory starts with the main checkout's units of
    # the registry crates, never its units of kyubi's own crates.
    if [ -z "${KYUBI_CHECK_TARGET:-}" ] && [ ! -e "$dir" ]; then
        common=$(git rev-parse --path-format=absolute --git-common-dir)
        uv run --no-project python scripts/check-seed.py "$dir" "$(dirname "$common")/target/check"
        # The copies keep their old times; the seed counts as today's sweep.
        if [ -d "$dir" ]; then touch "$dir/.swept"; fi
    fi
    # The sweep walks every file of the directory, so it runs once a day.
    if [ -z "$(find "$dir/.swept" -mmin -1440 2>/dev/null)" ]; then
        uv run --no-project python scripts/sweep.py --hours 72 "$dir"
        mkdir -p "$dir" && touch "$dir/.swept"
    fi
    export CARGO_TARGET_DIR="$dir"
    echo "check: the cargo stages in $dir"
    for stage in $stages; do just stage "$stage"; done

# One cargo stage of `just check`, as scripts/check-plan.py names it:
# clippy-root, clippy-tor, verus:<crate> or erasure:<crate>. check.yml runs
# the stages one by one on CI (D93).
[doc("Run one stage of `just check`, such as clippy-root or verus:kyubi-core")]
stage name:
    #!/usr/bin/env sh
    set -eu
    stage="{{ name }}"
    case "$stage" in
        clippy-root) (set -x; cargo clippy --workspace --all-targets --all-features --locked) ;;
        clippy-tor) (set -x; cargo clippy --workspace --all-targets --all-features --locked --manifest-path tor/Cargo.toml) ;;
        verus:*) just verus "${stage#verus:}" ;;
        erasure:*) just erase "${stage#erasure:}" ;;
        *) echo "check: unknown stage $stage" >&2; exit 1 ;;
    esac

# The stages of `just check` the branch's changes can affect, of the kinds
# named (clippy, verus, erasure), on one line: what each job of check.yml
# runs. The plan and its reasons go to stderr.
[doc("Print the stages of `just check` the changes need, of the kinds named")]
check-stages +kinds:
    #!/usr/bin/env sh
    set -eu
    stages=$(uv run --no-project python scripts/check-plan.py --verified "{{ verified }}" --erased "{{ erased }}")
    out=
    for stage in $stages; do
        for kind in {{ kinds }}; do
            case "$stage" in "$kind"[-:]*) out="$out $stage" ;; esac
        done
    done
    echo "${out# }"

# Test that `just check` chooses the stages a change can affect, and counts
# committed, staged, unstaged and untracked changes (scripts/check-plan-test.py,
# D83). CI's verify jobs run it.
[doc("Test which stages `just check` chooses for a change")]
check-plan-test:
    uv run --no-project python scripts/check-plan-test.py

# Test `just land` and `just app-install` in throwaway repositories and
# directories, with GitHub's answers made up (scripts/land-test.py, D93). CI's
# verify jobs run it.
[doc("Test `just land`, `just app-install` and `just attention` without GitHub")]
land-test:
    uv run --no-project python scripts/land-test.py

# Test that `just check` gives each git worktree its own target directory and
# result, in a throwaway repository with two worktrees
# (scripts/check-target-test.sh). CI's verify jobs run it.
[doc("Test that each worktree checks in a target directory of its own")]
check-target-test:
    sh scripts/check-target-test.sh

# Delete build output unused for `hours` hours (default 72) from target/,
# tor/target/ and the target/check of every worktree of this checkout: older
# copies of a unit built with other features or dependencies, stale
# incremental caches, and a profile nothing built within the window. It takes
# cargo's lock on each profile and skips one a build holds (scripts/sweep.py;
# Python 3.10 or later through uv, standard library only).
# `just sweep 72 --dry-run` says what it would free.
[doc("Delete build output unused for some hours (`--dry-run` only lists it)")]
sweep hours="72" *args:
    uv run --no-project python scripts/sweep.py --hours {{ hours }} {{ args }}

# Looks for what names a person or their computer in every tracked and staged
# file, and has git ask the same before each commit and push, in all worktrees
# of the clone (scripts/privacy_guard.py, D1142).
[doc("Find what names a person or a computer, and have git's hooks refuse it")]
privacy:
    @uv run --no-project --quiet python scripts/privacy_guard.py

[doc("Try to get a private word past the guard")]
privacy-test:
    uv run --no-project python scripts/privacy-guard-test.py

# Fail on Markdown that is unformatted or breaks a lint rule, or on AGENTS.md
# exceeding 22,000 bytes (Antigravity truncates rule files at 24,000 bytes).
[doc("Check the Markdown, and the size of AGENTS.md")]
md-check:
    {{ rumdl }} check .
    @bytes=$(wc -c < AGENTS.md | tr -d '[:space:]'); [ "$bytes" -le 22000 ] || { echo "AGENTS.md is $bytes bytes; cap is 22000 bytes (move reference detail to docs/development.md)" >&2; exit 1; }

# D1230: an account of the user is named as anybody else is, never "You". It
# reads the code's texts and the mockups in about a second.
[doc("Fail if a text calls the user's own account \"You\"")]
own-name-check:
    uv run --no-project python scripts/own-name-check.py

# Each workspace has a lock file of its own, and a new dependency of a crate
# that several of them use belongs in each. Resolving asks the index alone: it
# downloads and builds no crate.
[doc("Fail if a workspace's Cargo.lock is out of date")]
locks-check:
    cargo update --quiet --workspace --locked
    cargo update --quiet --workspace --locked --manifest-path tor/Cargo.toml
    cargo update --quiet --workspace --locked --manifest-path fuzz/Cargo.toml
    cargo update --quiet --workspace --locked --manifest-path lint-canary/Cargo.toml

# Regenerate .claude/skills from the canonical copy in .agents/skills.
[doc("Copy .agents/skills to its mirror, .claude/skills")]
sync-skills:
    rm -rf .claude/skills
    mkdir -p .claude/skills
    cp -r .agents/skills/. .claude/skills/

# Fail if the .claude/skills copy has drifted from .agents/skills.
[doc("Check that .claude/skills matches .agents/skills")]
skills-check:
    diff -r .agents/skills .claude/skills

# Sync .claude/agents and .codex/agents from .agents/agents, preserving
# harness-specific settings (scripts/sync-agents.py).
[doc("Sync .claude/agents and .codex/agents from .agents/agents")]
sync-agents:
    uv run --no-project python scripts/sync-agents.py

# Fail if .claude/agents or .codex/agents has drifted from .agents/agents
# or breaks a harness's schema (scripts/sync-agents.py --check).
[doc("Check that .claude/agents and .codex/agents match .agents/agents")]
agents-check:
    uv run --no-project python scripts/sync-agents.py --check

# Fail on a file without copyright and licence information.
[doc("Check that every file states its copyright and licence")]
reuse:
    {{ reuse }} lint

# Write the new key wherever code, tests and documents call a setting by a
# former one (D1191). Run it after renaming a setting, and after merging a
# master that did.
[doc("Rename the former keys of settings in code, tests and documents")]
setting-keys:
    uv run --no-project python scripts/setting_keys.py --fix

# Fail while a former key of a setting is left (D1191).
[doc("Check that nothing calls a setting by a former key")]
setting-keys-check:
    uv run --no-project python scripts/setting_keys.py

# Fail on unformatted Rust in either workspace, the canary or the fuzz targets.
[doc("Check the format of every Rust file")]
fmt-check:
    verusfmt --version | grep -q ' 0.7.4' || (echo 'verusfmt 0.7.4 required' >&2; exit 1)
    cargo verus fmt --check --all -- --edition 2024
    cargo verus fmt --check --all --manifest-path tor/Cargo.toml -- --edition 2024
    cargo fmt --check --manifest-path lint-canary/Cargo.toml
    cargo fmt --check --manifest-path fuzz/Cargo.toml
    [ -z "{{ islands }}" ] || verusfmt --check --verus-only --edition 2024 {{ islands }}

# The format check of `just lint` (D83): `fmt-check` narrowed to what changed
# since the merge base with origin/master, as scripts/check-plan.py chooses:
# cargo fmt on each changed crate formatted as Rust, verusfmt on each changed
# .rs file of a crate verusfmt formats (kyubi-core, kyubi-socks), and the
# canary's and the fuzz targets' check when they changed. verusfmt over every
# file of kyubi-core takes two to three minutes. The whole `fmt-check` runs
# when a formatter setting, the toolchain, a workspace manifest or the
# justfile changed, without a merge base, and for scope `all`.
[doc("Check the format of the Rust files that changed")]
fmt-check-changed scope="changed":
    #!/usr/bin/env sh
    set -u
    verusfmt --version | grep -q ' 0.7.4' || { echo 'verusfmt 0.7.4 required' >&2; exit 1; }
    case "{{ scope }}" in
        changed) all= ;;
        all) all=--all ;;
        *) echo "fmt: the scope is changed or all, not {{ scope }}" >&2; exit 2 ;;
    esac
    status=0
    uv run --no-project python scripts/check-plan.py --fmt-check $all --islands "{{ islands }}" || status=$?
    if [ "$status" -eq 3 ]; then exec just fmt-check; fi
    exit "$status"

# Clippy and rustdoc on both workspaces with warnings denied, then the canary.
[doc("Run clippy and rustdoc on both workspaces, and the lint canary")]
clippy: lint-canary
    cargo clippy --workspace --all-targets --all-features --locked
    cargo clippy --workspace --all-targets --all-features --locked --manifest-path tor/Cargo.toml
    cargo doc --workspace --no-deps --locked
    cargo doc --workspace --no-deps --locked --manifest-path tor/Cargo.toml

# Fail unless clippy rejects every disallowed path the canary calls (Q54).
[doc("Check that clippy rejects every disallowed path")]
lint-canary:
    #!/usr/bin/env sh
    set -u
    out=$(cargo clippy --locked --manifest-path lint-canary/Cargo.toml 2>&1)
    status=$?
    if [ "$status" -eq 0 ]; then
        echo "lint canary: clippy passed, so the disallowed-path lints are not firing" >&2
        exit 1
    fi
    missing=0
    for path in reqwest::Client::new reqwest::Client::builder reqwest::Client reqwest::Proxy::custom reqwest::Proxy std::net::TcpStream::connect std::net::UdpSocket std::thread::sleep; do
        if ! printf '%s\n' "$out" | grep -q "use of a disallowed .*\`$path\`"; then
            echo "lint canary: no diagnostic for $path" >&2
            missing=1
        fi
    done
    if printf '%s\n' "$out" | grep -q "does not refer to"; then
        echo "lint canary: clippy.toml names a path that does not resolve" >&2
        missing=1
    fi
    [ "$missing" -eq 0 ] || { printf '%s\n' "$out" >&2; exit 1; }
    echo "lint canary: clippy rejected all 8 disallowed paths, as it must"

# cargo-deny on both workspaces: advisories, bans, licences, sources. Errors
# only: the duplicate-version warnings are reviewed with `just deny-dups`. Then
# the vendored copies, whose advisories cargo-deny does not see.
[doc("Check dependencies for advisories, bans, licences and sources")]
deny:
    cargo deny --log-level error check
    cargo deny --log-level error --manifest-path tor/Cargo.toml check
    uv run --no-project python scripts/patched-advisories.py

# List the duplicate crate versions cargo-deny warns about, in both workspaces.
[doc("List the crates present in more than one version")]
deny-dups:
    cargo deny check bans 2>&1 | grep 'duplicate entries' || true
    cargo deny --manifest-path tor/Cargo.toml check bans 2>&1 | grep 'duplicate entries' || true

# Tests on both workspaces: nextest, then the doctests. The root workspace runs
# through `cargo insta test`, so its insta snapshots must match and an
# unreferenced snapshot file fails (docs/testing-and-automation.md, 6). Without
# cargo-insta it runs nextest with INSTA_UPDATE=no, which still fails on a
# changed snapshot, and reports the unreferenced-file check as skipped.
[doc("Run every unit, integration and doc test of both workspaces")]
test:
    #!/usr/bin/env sh
    set -eu
    if cargo insta --version >/dev/null 2>&1; then
        # cargo insta takes no --locked, so the lockfile is checked first.
        cargo metadata --locked --format-version 1 >/dev/null
        cargo insta test --workspace --test-runner nextest --check --unreferenced=reject --disable-nextest-doctest
    else
        INSTA_UPDATE=no cargo nextest run --workspace --locked --no-tests=pass
        echo 'SKIPPED tier=insta-unreferenced reason=cargo-insta is not installed'
    fi
    cargo nextest run --workspace --locked --no-tests=pass --manifest-path tor/Cargo.toml
    # An explicit --doc runs the examples of a library with `doctest = false`
    # too; upstream's in crates/wiremock need crates we don't have (D337).
    cargo test --doc --workspace --exclude wiremock --locked
    cargo test --doc --workspace --locked --manifest-path tor/Cargo.toml

# Unit, integration and doc tests of both workspaces EXCEPT the GPUI view
# crates (`kyubi-ui` and `kyubi-feature-*`), which `just test-ui` runs in
# parallel shards in CI so neither duplicates the other's build or tests.
[doc("Run non-UI unit, integration and doc tests of both workspaces")]
test-non-ui:
    INSTA_UPDATE=no cargo nextest run --workspace --locked --no-tests=pass -E 'not (package(kyubi-ui) | package(/^kyubi-feature-/))'
    cargo nextest run --workspace --locked --no-tests=pass --manifest-path tor/Cargo.toml
    cargo test --doc --workspace --exclude wiremock --locked
    cargo test --doc --workspace --locked --manifest-path tor/Cargo.toml

# The GPUI view tests alone: the tests of kyubi-ui and the feature crates,
# where every #[gpui::test] lives. SEED and ITERATIONS pass through to GPUI's
# test dispatcher (docs/testing-and-automation.md, 4). `just test-ui 1/2` runs
# every second test, and `2/2` the others (D227).
[doc("Run the GPUI view tests alone, or one part of them (1/2)")]
test-ui part="1/1":
    INSTA_UPDATE=no cargo nextest run --workspace --locked --partition slice:{{ part }} -E 'package(kyubi-ui) | package(/^kyubi-feature-/)'

# List the insta snapshots a test run left pending, for review with
# `cargo insta review`. Never accept one without reading its diff and saying
# why in the commit (docs/testing-and-automation.md, 6).
[doc("List the insta snapshots waiting for review")]
snapshots:
    cargo insta pending-snapshots --workspace

# Run the fuzz targets in fuzz/ for `seconds` each (default 60): every target,
# or the one named. cargo-fuzz on the nightly toolchain; on Windows with the
# MSVC AddressSanitizer runtime (scripts/fuzz.sh). Not part of `ci`.
[doc("Fuzz one target, or all, for some seconds each")]
fuzz target="all" seconds="60":
    sh scripts/fuzz.sh {{ target }} {{ seconds }}

# Run Kani's proof harnesses: every crate that holds them, or the one named,
# and in it one harness by its full path (scripts/kani.sh). Linux only;
# kani.yml runs it nightly and on demand (D105). Prints SKIPPED where Kani is
# not installed. Not part of `ci`.
[doc("Model-check the Kani harnesses of one crate, or all, or one harness")]
kani crate="all" harness="":
    sh scripts/kani.sh {{ quote(crate) }} {{ quote(harness) }}

# Verus on every crate of `verified` (`just verus`), then the API scan.
[doc("Run Verus on the verified crates and the light islands, then the API scan")]
verify:
    #!/usr/bin/env sh
    set -eu
    for crate in {{ verified }}; do just verus "$crate"; done
    just api-check

# `cargo verus verify` with --no-cheating on one crate of either workspace
# (tor/'s when tor/ holds a directory of its name). --fwd-verus-args-to roots
# keeps --no-cheating away from vstd (Q51). Warnings stay warnings here: under
# Verus the verus! macro adds undocumented pub methods (is_X, get_X_0) to every
# pub enum, so missing_docs fires on code nobody wrote (Q56). Clippy, rustdoc
# and the erasure build still deny warnings on the source.
[doc("Run Verus on one crate")]
verus crate:
    #!/usr/bin/env sh
    set -eux
    export CARGO_BUILD_WARNINGS=warn
    if [ -d "tor/{{ crate }}" ]; then set -- --manifest-path tor/Cargo.toml; else set --; fi
    cargo verus verify "$@" -p "{{ crate }}" --fwd-verus-args-to roots --check-toolchain -- --no-cheating

# The scan of what shells can reach in verified code
# (scripts/verus-api-check.py): no public exec fn with a `requires`, no
# `impl Trait` return, no public trait in verus!. It replaced
# `-V check-api-safety` (D75), an experimental flag that also refused
# `vec[i]`, `?`, `unwrap` and `for` everywhere in the crate. It reads source
# only, so `just lint` runs it.
[doc("Scan what unverified code can reach in the verified core")]
api-check:
    uv run --no-project python scripts/verus-api-check.py

# The same gate on the island crates whose graphs hold matrix-sdk and arti,
# kyubi-matrix and kyubi-tor. CI's verify job runs it; `just check` and
# `just ci` do not, since checking those graphs under the Verus driver is
# what D72 keeps off this machine. On Windows, cargo 1.100's build-dir layout
# makes kyubi-matrix's rustc command line longer than Windows allows, and the
# Verus driver misreads the argument file cargo then passes
# (docs/implementation/verus.md, "The rustc argument file on Windows"). There
# the recipe sets cargo's private, temporary opt-out of that layout, which
# holds for cargo 1.100, and builds into target directories of its own so
# the two layouts never share one. It first passed on Windows in CI run
# 49147685512 (2026-12-13).
[doc("Run Verus on kyubi-matrix and kyubi-tor")]
verify-heavy:
    #!/usr/bin/env sh
    set -eu
    if [ "{{ os() }}" = windows ]; then
        export __CARGO_TEMPORARY_BUILD_DIR_NEW_LAYOUT_OPT_OUT=1
        CARGO_TARGET_DIR=target/verify-heavy just verus kyubi-matrix
        CARGO_TARGET_DIR=tor/target/verify-heavy just verus kyubi-tor
    else
        just verus kyubi-matrix
        just verus kyubi-tor
    fi

# Plain cargo builds of every crate of `erased`, ghost code erased (Q13).
[doc("Build the verified crates with plain cargo, their proofs erased")]
erasure:
    #!/usr/bin/env sh
    set -eu
    for crate in {{ erased }}; do just erase "$crate"; done

# The plain cargo build of one crate of either workspace, as `just verus`
# finds it.
[doc("Build one verified crate with plain cargo, its proofs erased")]
erase crate:
    #!/usr/bin/env sh
    set -eux
    if [ -d "tor/{{ crate }}" ]; then set -- --manifest-path tor/Cargo.toml; else set --; fi
    cargo build "$@" -p "{{ crate }}" --locked

# Install the pinned tuwunel, tor and chutney for the end-to-end harness: into
# the dedicated WSL2 distribution `kyubi-harness` on Windows (Q81), natively on
# Linux. `--no-tor` installs tuwunel alone.
[doc("Install the homeserver and Tor the end-to-end tests use")]
e2e-setup *args:
    sh e2e/harness/e2e.sh setup {{ args }}

# The end-to-end tiers (docs/testing-and-automation.md, Tiers). With no
# --tier it runs mock (T0), real (T1a), gui (T1b, which builds the
# automation binaries and opens a minimized window), leak (T3) and tor (the
# real Tor helper on a private chutney network); `--tier tor-live` (the
# public Tor network) and `--tier gui-order` (two gui tests in the other
# order) run only when named. Each tier prints RAN, SKIPPED or
# FAILED, and target/e2e/summary.json records the same.
[doc("Run the end-to-end tests (`--tier` names one tier)")]
e2e *args:
    sh e2e/harness/e2e.sh run {{ args }}

# Start this worktree's live homeserver on its fixed loopback port, seeded,
# with the fixture at target/e2e/fixture.json; for kyubi-ctl sessions.
# `--fetched` seeds with the seeder `just ctl-fetch` installed and builds
# nothing.
[doc("Start a seeded homeserver for kyubi-ctl sessions")]
e2e-up *args:
    sh e2e/harness/e2e.sh up {{ args }}

# Stop the live homeserver and remove its fixture file (`--fetched` as for
# e2e-up).
[doc("Stop that homeserver")]
e2e-down *args:
    sh e2e/harness/e2e.sh down {{ args }}

# Build the automation binary (`kyubi --features automation` under the dev
# profile, or automation-opt) and `kyubi-ctl`, which `kyubi-ctl launch` starts
# from the copy in <target>/kyubi-ctl/bin/<profile>/ (D25).
[doc("Build the app that kyubi-ctl drives, and kyubi-ctl")]
automation-build profile="dev":
    sh e2e/harness/automation-build.sh {{ profile }}

# Check HEAD on CI as one squashed commit on the latest origin/master, in one
# run with the other features that wait to land, update local master first, and
# then push master to origin once everything passed (D93, D103, D220;
# scripts/land.py). It refuses if local master is dirty or has unpushed commits
# (when landing from another branch), and takes the length of a CI run or two,
# so run it in the background. `-F <file>` is the commit message;
# `--first <rev> <file>` lands a frozen spec as a commit of its own;
# `--withdraw` takes back the landing of this branch.
[doc("Have CI check this branch as one commit, update local master, then push it")]
[positional-arguments]
[script("uv", "run", "--no-project", "python")]
land *args:
    import subprocess, sys
    sys.exit(subprocess.run([sys.executable, "scripts/land.py", *sys.argv[1:]]).returncode)

# In a merge that stopped, settle the conflicts of TODO.md and the ledgers where
# both sides only added something, and stage them (D221, D223, D224; scripts/merge_records.py).
# It names what is left, and exits 1 if anything is. Then run `just fmt`.
[doc("Settle a merge's conflicts in the records that both sides only added to")]
merge-records:
    uv run --no-project python scripts/merge_records.py

# List what GitHub has found wrong with master that no landing waits for:
# failed nightly and after-landing runs, the issues workflows filed, and open
# security alerts (D93; scripts/attention.py). `just land` ends with it.
[doc("List failed nightly runs, workflow issues and security alerts on master")]
attention:
    uv run --no-project python scripts/attention.py

# Say where the settings of origin's GitHub repository differ from
# .github/repository.json, and set them with `--apply`: for a new repository,
# once it exists and again once CodeQL has run (scripts/github_setup.py).
[doc("Compare the GitHub repository's settings with the file, or set them")]
github-setup *args:
    uv run --no-project python scripts/github_setup.py {{ args }}

# What kyubi waits for in other projects, from docs/upstream.toml: what has
# come, and what to do then (scripts/upstream.py, D760). upstream.yml runs it
# each week. It only reads. With names, those entries alone.
[doc("Check what kyubi waits for in other projects")]
upstream *names:
    uv run --no-project python scripts/upstream.py {{ names }}

# Offline: the form of the list, that each entry is named where the work waits,
# and that whatever says it waits on another project names an entry.
[doc("Check the list of what kyubi waits for in other projects")]
upstream-lint:
    uv run --no-project python scripts/upstream.py --lint

# scripts/upstream.py with the answers of the sites made up. CI's fmt job runs it.
[doc("Test the check of what kyubi waits for in other projects")]
upstream-test:
    uv run --no-project python scripts/upstream-test.py

# gh on this clone's own repository, origin's. In a fork's clone plain `gh`
# may read and start the runs of the repository it was forked from. Python runs
# this recipe, `land` and `app-install` rather than sh, since the sh of Git for
# Windows would rewrite arguments such as `{owner}` and C:\path.
[doc("Run gh on this clone's own repository")]
[positional-arguments]
[script("uv", "run", "--no-project", "python")]
gh *args:
    import subprocess, sys
    sys.exit(subprocess.run([sys.executable, "scripts/origin_repo.py", "gh", *sys.argv[1:]]).returncode)

# Install the app CI built from master as a normal app for this user, on
# Windows or Linux, with a menu entry (D93; scripts/app-install.py). `--wait`
# waits for the build of origin/master, `--rollback` returns to the version before.
[doc("Install the app CI built from master (`--wait`, `--rollback`)")]
[positional-arguments]
[script("uv", "run", "--no-project", "python")]
app-install *args:
    import subprocess, sys
    sys.exit(subprocess.run([sys.executable, "scripts/app-install.py", *sys.argv[1:]]).returncode)

# Install CI's automation build of a pushed commit (HEAD by default) for this
# machine's system in target/kyubi-ctl/bin/dev/, where `kyubi-ctl launch`
# takes it, with kyubi-ctl and the seeder beside it, so a live session needs
# no local build (scripts/ctl-fetch.sh). on-ci.yml makes the build on request,
# and ci.yml makes the Windows one. Needs `gh`, logged in.
[doc("Download CI's automation build of a commit, for a live session")]
ctl-fetch commit="HEAD":
    sh scripts/ctl-fetch.sh {{ commit }}

# Run the built kyubi-ctl with the arguments given, unchanged: a convenience
# for people. It builds nothing; agents and the other recipes run
# target/debug/kyubi-ctl directly (docs/implementation/kyubi-ctl.md). Without
# a local build it runs the one `just ctl-fetch` installed.
[doc("Run the built kyubi-ctl")]
[positional-arguments]
ctl *args:
    #!/usr/bin/env sh
    exe=target/debug/kyubi-ctl
    [ -f "$exe.exe" ] && exe=$exe.exe
    [ -f "$exe" ] || exe=target/kyubi-ctl/bin/dev/kyubi-ctl
    [ -f "$exe.exe" ] && exe=$exe.exe
    if [ ! -f "$exe" ]; then
        echo '{"error":{"kind":"NotAutomationBuild","message":"no kyubi-ctl; run `just automation-build` or `just ctl-fetch`"}}'
        exit 3
    fi
    MSYS2_ARG_CONV_EXCL='*' exec "$exe" "$@"

# A live session in one command: build the automation binaries, start the
# harness seeded with `scenario` unless its fixture file is already there,
# launch the instance `dev` on it and log every kyubi fixture user in.
# Prints launch's JSON. `just e2e-down` stops the harness.
[doc("Build the app, start a homeserver and log the fixture accounts in")]
dev-run scenario="default":
    #!/usr/bin/env sh
    set -eu
    just automation-build
    exe=target/debug/kyubi-ctl
    [ -f "$exe.exe" ] && exe=$exe.exe
    if [ "{{ scenario }}" = empty ]; then
        "$exe" --fixture empty --instance dev launch
        exit 0
    fi
    # `fixture load` fails while no fixture file names the scenario.
    if ! "$exe" fixture load {{ scenario }} >/dev/null; then
        just e2e-up --scenario {{ scenario }}
    fi
    launched=$("$exe" --fixture {{ scenario }} --instance dev launch)
    for role in $("$exe" fixture load {{ scenario }} | grep -o 'user:kyubi-[a-z0-9-]*' | sort -u); do
        "$exe" --fixture {{ scenario }} --instance dev fixture login "${role#user:}" --timeout 90s >/dev/null
    done
    printf '%s\n' "$launched"

# Prove that a release build lacks the automation endpoint: builds
# `cargo build --release -p kyubi`, then checks its dependency graph and its
# binary, with an automation build as the positive control
# (scripts/release-check.py). `--no-build` checks target/release as it is.
[doc("Prove that a release build has no automation endpoint")]
release-check *args:
    uv run --no-project python scripts/release-check.py {{ args }}

# The network-leak harness (docs/testing-and-automation.md, 11): every clean
# run must pass and a run with an injected direct request must be caught; it
# prints each run's verdict, then RAN or FAILED. --os adds the OS-level tier,
# which needs administrator or root rights and is reported SKIPPED without
# them.
[doc("Check that no connection leaves outside an account's route")]
leak-test *args:
    sh e2e/harness/leak.sh {{ args }}
