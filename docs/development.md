# Development guide

Operational reference moved out of [AGENTS.md](../AGENTS.md) so the root
rule file stays under its 22,000-byte cap (Antigravity truncates rule
files at 24,000 bytes on line boundaries). The binding rules live in
[AGENTS.md](../AGENTS.md); this document holds the repository map, the
`just` recipe catalogue, local-only test tiers, the skill-companion
table and the installed toolchain inventory.

## Contents

- [Repository map](#repository-map)
- [Just recipes](#just-recipes)
- [What still runs locally](#what-still-runs-locally)
- [Skills and companions](#skills-and-companions)
- [The toolchain](#the-toolchain)

## Repository map

Milestones M0–M5 are implemented and M6 is in progress (see
[milestones.md](milestones.md) and [TODO.md](../TODO.md)).

| Path | What it is |
|---|---|
| [docs/](README.md) | The design record. Start with [architecture.md](architecture.md): requirements, crate map, glossary, decision records |
| [open-questions.md](open-questions.md) | Every open question, numbered `Q1`, `Q2`, ..., with who can answer it |
| [research/](research/) | The dated research records the design cites. They are frozen evidence and are not maintained |
| [TODO.md](../TODO.md) | Planned work, in den's TODO format |
| [milestones.md](milestones.md) | The order of the work: milestones M0 to M6, each with a `/goal`-ready exit condition |
| [.claude/agents/verus-specifier.md](../.claude/agents/verus-specifier.md) | The subagent that writes and reviews Verus specifications, frozen before proof work (Fable 5.2 at `xhigh`) |
| [.claude/agents/verus-prover.md](../.claude/agents/verus-prover.md) | The subagent for Verus proof work against a frozen spec (Opus 5.5 at `xhigh`) |
| [.agents/skills/](../.agents/skills/) | Canonical skills for agents working here; `.claude/skills/` is a byte-for-byte mirror |
| `Cargo.toml`, [crates/](../crates/) | The root workspace: every crate of the crate map except the two in `tor/`, and the vendored `gpui_tokio` |
| [tor/](../tor/) | The second workspace (D5): `kyubi-tor` and `kyubi-socks` |
| `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `tor/clippy.toml`, `deny.toml`, `.cargo/config.toml` | The pinned toolchain (D1), formatter, lint, supply-chain and Cargo settings ([implementation/rust.md](implementation/rust.md)) |
| `lint-canary/` | A crate outside both workspaces that clippy must reject (Q54) |
| `fuzz/` | The fuzz targets, a third workspace on the nightly toolchain (`just fuzz`) |
| `scripts/sweep.py` | Deletes build output cargo no longer uses (`just sweep`) |
| `scripts/quick-target.sh`, `scripts/quick-seed.py` | Name the worktree's own target directory for `just quick`, and seed a new one from the main checkout's registry-crate units; `scripts/quick-target-test.sh` tests both (`just quick-target-test`) |
| `scripts/ctl-fetch.sh` | Installs CI's Windows automation build of a pushed commit for a live session (`just ctl-fetch`; its download untested as of 2026-12-06) |
| `REUSE.toml`, [LICENSES/](../LICENSES/) | REUSE licence metadata and texts |
| `.github/workflows/ci.yml` | CI for Windows and Linux (macOS nightly, in `ci-macos.yml`), run by GitHub Actions on every push to `master` and to a `ci/*` branch; its `gate` job decides whether a commit may reach `origin/master` (D76) |
| `justfile` | The build, check and harness recipes below |
| [LICENSE](../LICENSE) | GPL-3.0; kyubi is GPL-3.0-or-later (D21) |
| `.rumdl.toml` | Markdown formatting and lint settings |

## Just recipes

Do not document a recipe here before it runs. Extra checks for network,
parser, UI, verification and logging changes, and live `kyubi-ctl`
checks (D25), are in
[testing-and-automation.md, What an agent runs before committing](testing-and-automation.md#what-an-agent-runs-before-committing).

- `just fmt` formats Rust in both workspaces (`verusfmt` inside
  `verus!`, `rustfmt` elsewhere) and every Markdown file, and refreshes
  the skill mirror.
- `just md-check` runs `rumdl check .` and enforces the 22,000-byte cap
  on [AGENTS.md](../AGENTS.md).
- `just quick` runs `md-check`, `skills-check`, `reuse`, `fmt-check`,
  then clippy on both workspaces with warnings denied, `verify`
  (`cargo verus verify` with `--no-cheating` on `kyubi-core`,
  `kyubi-socks`, and the island crates `kyubi-settings` and
  `kyubi-media`, then `scripts/verus-api-check.py`, D75) and `erasure`
  (plain `cargo build` of both verified crates), all in the worktree's
  own `target/quick` (`scripts/quick-target.sh`; `KYUBI_QUICK_TARGET`
  names another). A new worktree's first run seeds it from the main
  checkout's units of the registry crates, never its units of kyubi's
  crates (`scripts/quick-seed.py`, Q156), and sweeps it once a day.
  `just quick-target-test` proves in a throwaway repository that a
  shared directory leaks results across worktrees while per-worktree
  directories do not; CI's verify jobs run it.
- `just check` runs, in order: `sweep` (deletes build output in
  `target/`, `tor/target/` and every worktree's `target/quick/` unused
  for 72 hours, under cargo's own lock), `md-check`, `skills-check`,
  `reuse`, `fmt-check`, `lint` (the lint canary, then clippy and rustdoc
  on both workspaces with warnings denied), `deny` (cargo-deny on both),
  `test` (nextest, with insta snapshots checked through
  `cargo insta test`, and doctests, on both), `verify` and `erasure`.
  Each recipe also runs alone (`just lint`, etc.). A cold run builds
  GPUI, matrix-sdk and arti, taking tens of minutes and about 10 GB of
  disk.
- `just e2e` runs the end-to-end tiers outside `just check`: T0 (mock
  server), T1a (throwaway tuwunel on loopback), T1b (automation binaries
  built as `just automation-build` does, driving the real window
  minimized through `kyubi-ctl`), `a11y` (live OS accessibility tree via
  `kyubi-ctl a11y`), `leak` (T3), and `tor` (real `kyubi-tor` on a
  private chutney Tor network beside tuwunel). On Windows tuwunel, tor
  and chutney run in the WSL2 distribution `kyubi-harness`;
  `just e2e-setup` installs them there. Each tier prints `RAN`,
  `SKIPPED` or `FAILED`; `just e2e --tier mock` or `--tier real` runs
  one tier alone. `just e2e --tier tor-live` uses the public Tor
  network; it runs only when named and only with the user's go-ahead
  (D44). `just e2e-up` and `just e2e-down` start and stop a seeded
  server for `kyubi-ctl` sessions
  ([testing-and-automation.md](testing-and-automation.md#a-throwaway-local-homeserver)).
- `just ctl-fetch [<commit>]` downloads CI's Windows automation build of
  a pushed commit (`HEAD` by default) into `target/kyubi-ctl/bin/dev/`
  with `kyubi-ctl.exe` and the seeder beside it; `just e2e-up --fetched`
  starts the harness with that seeder, so a live session needs no local
  build ([implementation/kyubi-ctl.md](implementation/kyubi-ctl.md)).
  Status, 2026-12-06: installing from a local directory
  (`scripts/ctl-fetch.sh --from <dir>`) was tested end to end; the
  download has not run yet.
- `just leak-test` runs the network-leak harness in a child process
  under hostile proxy variables, watched by a fake SOCKS recorder and
  listeners that must see nothing; exits 0 only when clean runs pass and
  an injected direct request is caught
  ([testing-and-automation.md](testing-and-automation.md#11-the-network-leak-harness)).
- `just test-ui` runs the tests of `kyubi-ui` and the feature crates
  (`#[gpui::test]` view tests); `SEED` and `ITERATIONS` pass through.
- `just snapshots` lists pending insta snapshots. Read each diff and
  justify it in the commit before accepting with `cargo insta review`;
  never accept blindly.
- `just fuzz [<target>|all] [seconds]` runs the fuzz targets in `fuzz/`
  through cargo-fuzz on the nightly toolchain, 60 seconds each by
  default
  ([testing-and-automation.md](testing-and-automation.md#8-fuzzing)).

## What still runs locally

CI runs lint, test, verify, mock, real, leak and `gui-linux` (Xvfb) on
every push to `master` or `ci/*` (`gui-windows` runs as a non-gating
trial); an agent pushes to `ci/*` when it wants a full run and before a
feature lands on `origin/master` (D76). Run these locally when relevant:

- `just check` only to reproduce a CI failure whose log does not explain
  it.
- `just e2e` and its tiers when working on the harness itself or on what
  CI does not run: `--tier tor` (CI skips `tor`, as of 2026-12-06),
  `--tier a11y` over UIA on Windows, the OS-level leak tier, and
  `--tier tor-live` (only with the user's go-ahead, D44).
- A live `kyubi-ctl` session for a change visible in the UI, from the
  binaries CI built for a pushed `ci/<task>` commit.
- `just leak-test` after a change to `kyubi-net`, `kyubi-matrix`'s
  client construction or anything that opens a connection, and
  `just fuzz <target> 60` for a parser change where the machine allows.

## Skills and companions

`.agents/skills/` is canonical; `.claude/skills/` is a byte-for-byte
mirror refreshed by `just sync-skills` (and checked by
`just skills-check`).

Skills are project-neutral and shared across repositories. Kyubi's
conventions, pins, crate placement, setting keys and gotchas live in its
companion documents under [implementation/](implementation/). Whenever
you load a skill, read its companion too. On a kyubi matter the
companion and the design records win over the skill; on library
behaviour, the pinned source wins. Kyubi facts go in the companion,
never back into a skill.

| Skill | Companion | Use it when |
|---|---|---|
| `rust` | [rust.md](implementation/rust.md) | Writing, reviewing or configuring any Rust in kyubi: house style, formatter, lints, idioms, libraries, errors, async, tests, dependencies, security, logging, Windows |
| `verus` | [verus.md](implementation/verus.md) | Writing or changing specs, proofs or exec code in a verified crate (`kyubi-core`, `kyubi-socks`) or verified islands, or debugging verification failures |
| `gpui` | [gpui.md](implementation/gpui.md) | Writing or changing GPUI views, actions, key bindings, focus, lists, text input, themes, accessibility or UI tests in `kyubi-ui` and feature-module views |
| `app-automation` | [kyubi-ctl.md](implementation/kyubi-ctl.md) | Running, checking or debugging a change in the live app with `kyubi-ctl`: launching on the harness, snapshots, actions, waiting for idle, peers, screenshots, replay |
| `matrix-sdk` | [matrix-sdk.md](implementation/matrix-sdk.md) | Driving `matrix_sdk::Client`: sync, timelines, threads, spaces, encryption, key sharing, custom events and MSCs, Matrix transport and Tor |

Once code exists and disagrees with a companion or a skill, the code and
design documents are the evidence; fix whichever is wrong in the same
commit. A skill updated from outside kyubi is checked against its
companion in the same commit: a changed default in a skill does not
change kyubi until the companion says so. A version bump re-reads every
API the skill and its companion name at the new version and updates both
in the same commit.

## The toolchain

The workspace pins Rust **1.100.0** in `rust-toolchain.toml`, matching
the pinned Verus release ([D1](architecture.md#decision-records)). Rust
1.90 cannot build matrix-sdk 0.20. Installed on the development machine
([Q3](open-questions.md#for-the-user), 2026-11-29):

- Rust 1.100.0 through rustup, with rustfmt and clippy;
- Verus release `0.2026.11.22.1ce6a59` and its Z3 on `PATH`;
- `cargo-deny`, `cargo-nextest`, `cargo-vet` and `verusfmt` at the
  versions in [dependencies.md](dependencies.md), installed as prebuilt
  binaries with `cargo-binstall`;
- Visual Studio 2022 Build Tools with the C++ workload;
- NASM 3.02 through Scoop, for `aws-lc-sys`
  ([Q29](open-questions.md#for-the-user), 2026-11-29);
- `cargo-insta` 1.49.0 and `cargo-fuzz` 0.13.2 through `cargo-binstall`,
  and a Rust nightly toolchain through rustup for `cargo-fuzz` alone
  (2026-12-06, versions in [dependencies.md](dependencies.md)). Only
  `cargo +nightly fuzz` uses nightly.

Do not install other versions over them. Installing anything not listed
here (`kani-verifier`, a second nightly) waits on the user's go-ahead. A
dependency change is one commit: the manifest, the lockfile and its row
in [dependencies.md](dependencies.md). `[patch.crates-io]` entries and
git dependencies need a D-record. A version bump goes through
`dependencies.md` and D1 like any other dependency change.
