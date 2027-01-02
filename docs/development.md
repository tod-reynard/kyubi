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
| [docs/models/](models/post-quantum-sessions/README.md) | Formal models for tools other than Verus, each with a script that runs it (ProVerif is no installed tool; D1420) |
| [docs/design/](design/README.md) | Living visual specification edited in place (D98): brand marks (`brand/`), sketches of themes (`themes/`), token showcase (`index.html`), and interactive offline workspace mockups (`mockups/`) |
| [open-questions.md](open-questions.md) | Every open question, numbered `Q1`, `Q2`, ..., with who can answer it |
| [research/](research/) | The dated research records the design cites. They are frozen evidence and are not maintained |
| [TODO.md](../TODO.md) | Planned work, in den's TODO format |
| [milestones.md](milestones.md) | The order of the work: milestones M0 to M6, each with a `/goal`-ready exit condition |
| [.agents/agents/verus-specifier.md](../.agents/agents/verus-specifier.md) | The subagent that writes and reviews Verus specifications, frozen before proof work (Antigravity `pro`; synced to `.claude/agents/` on Opus 5.5 at `high`, and `.codex/agents/` at `high`) |
| [.agents/agents/verus-auditor.md](../.agents/agents/verus-auditor.md) | The subagent that audits a frozen spec against the design before its proof (Antigravity `pro` read-only; synced to `.claude/agents/` on Fable 5.2 at `high`, D89, and `.codex/agents/` at `high`) |
| [.agents/agents/verus-prover.md](../.agents/agents/verus-prover.md) | The subagent for Verus proof work against a frozen spec (Antigravity `pro`; synced to `.claude/agents/` on Opus 5.5 at `high`, and `.codex/agents/` at `high`) |
| [.agents/agents/shell-reviewer.md](../.agents/agents/shell-reviewer.md) | The subagent that reviews a change to unverified code touching networking, Tor, keys, account separation or what leaves the machine, once, before it lands (Antigravity `pro` read-only; synced to `.claude/agents/` on Opus 5.6 at `high`, D90, D195, and `.codex/agents/` at `high`) |
| [.agents/skills/](../.agents/skills/) | Canonical skills for agents working here; `.claude/skills/` is a byte-for-byte mirror |
| `Cargo.toml`, [crates/](../crates/) | The root workspace: every crate of the crate map except the two in `tor/`, and the vendored `ashpd`, `gpui_tokio`, `libsqlite3-sys`, `matrix-sdk-crypto`, `wiremock` and `zbus-secret-service-keyring-store` |
| `scripts/sync-agents.py` | Syncs `.claude/agents/` and `.codex/agents/` from `.agents/agents/` while preserving harness-specific settings (`just sync-agents`, `just agents-check`) |
| [tor/](../tor/) | The second workspace (D5): `kyubi-tor` and `kyubi-socks` |
| `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml`, `tor/clippy.toml`, `deny.toml`, `.cargo/config.toml` | The pinned toolchain (D1), formatter, lint, supply-chain and Cargo settings ([implementation/rust.md](implementation/rust.md)) |
| `lint-canary/` | A crate outside both workspaces that clippy must reject (Q54) |
| `fuzz/` | The fuzz targets, a third workspace on the nightly toolchain (`just fuzz`) |
| `scripts/cloud.sh` | Makes a Claude cloud machine ready to build kyubi, and puts the privacy guard there (D1147) |
| `scripts/sweep.py` | Deletes build output cargo no longer uses (`just sweep`) |
| `scripts/make-small-mark.py` | Draws the nine-stroke mark (D129): `docs/design/brand/kyubi-icon-mono.svg`, its bundled copy `crates/kyubi-ui/assets/icons/kamon.svg`, and the small application icon `kyubi-icon-small.svg`; run it with `python3` when its parameters change, then render `kyubi-icon-small.png` (1024 px) and make the `.ico` again |
| `scripts/build-network-tables.py` | Makes `crates/kyubi-matrix/assets/networks/`, the tables of countries and networks in which the privacy dashboard looks addresses up (D980): downloads the databases, checks them against their project's checksums, packs them and writes `sources.toml` with the day; run it with `uv run scripts/build-network-tables.py` before a release |
| `scripts/build-dictionaries.py` | Packs the spelling dictionaries that ship with Kyubi into `crates/kyubi-spelling/assets/` from one commit of LibreOffice's collection (D1383), with their checksums and licences; run it with `uv run scripts/build-dictionaries.py` after changing that commit |
| `scripts/make-icons.py` | Makes `crates/kyubi/resources/kyubi.ico`, the icon the `kyubi` binary's build script embeds, and the Linux menu's `packaging/linux/icons/`, from the small icon at 48 px and below and the detailed icon above (D129); run it with `uv run --no-project --with pillow python scripts/make-icons.py` when either changes |
| `scripts/check-target.sh`, `scripts/check-seed.py` | Name the worktree's own target directory for `just check`, and seed a new one from the main checkout's registry-crate units; `scripts/check-target-test.sh` tests both (`just check-target-test`) |
| `scripts/check-plan.py` | Chooses the cargo stages of `just check` and the files of `just lint`'s format check from the changes since the merge base with `origin/master` (D83); `scripts/check-plan-test.py` tests it (`just check-plan-test`) |
| `scripts/ctl-fetch.sh` | Installs CI's automation build of a pushed commit for a live session (`just ctl-fetch`; tested end to end with a launch on Windows, 2026-12-14) |
| `scripts/land.py`, `scripts/app-install.py` | Land a feature through CI and install the landed app (D93; `just land`, `just app-install`); `scripts/land-test.py` tests both (`just land-test`) |
| `scripts/release_build.py`, `scripts/build_paths.py` | The one way to make a release binary, and the check that it holds no path of the machine that built it (D801); `build_paths.py --self-test` tests the check |
| `scripts/windows_needs.py` | Refuses a Windows program that needs a DLL a clean Windows may lack: the debug builds every few hours (`ci-windows.yml`) and the release builds that are packed (D801) |
| `scripts/package.py`, `scripts/third_party.py`, `packaging/` | Make the Windows installer and the Linux AppImage from the built programs, with the licences of others, and try them on clean machines (D800; `packaging/windows/try.ps1`, `packaging/linux/try.py`) |
| `scripts/attention.py` | Lists what no landing waits for: failed runs on master with the landings since the last good one (D1177), schedules that are silent, issues workflows filed, security alerts (`just attention`) |
| `scripts/start_checks.py`, `.github/workflows/master-checks.yml` | Start the slow checks of master, one at a time, after landings and at night (D1179) |
| `docs/upstream.toml`, `scripts/upstream.py` | What kyubi waits for in other projects, and the check of it (D760; `just upstream`); `scripts/upstream-test.py` tests it (`just upstream-test`) |
| `scripts/github_setup.py`, `.github/repository.json` | The GitHub repository's settings, its Pages, environment and labels, and the security alerts that were dismissed, with why: compared, or set in a new repository (`just github-setup [--apply]`) |
| `scripts/privacy_guard.py` | Keeps what names a person or their computer out of commits and pushes: `just privacy`, git's hooks and `just land` ask it (D1142) |
| `scripts/origin_repo.py` | Names this clone's own repository to `gh`, in a fork too (`just gh`) |
| `REUSE.toml`, [LICENSES/](../LICENSES/) | REUSE licence metadata and texts |
| `.github/workflows/ci.yml` | The full CI for Windows and Linux (macOS nightly, in `ci-macos.yml`); its `gate` job decides whether a commit may reach `origin/master` (D93) |
| `.github/workflows/packages.yml` | Makes the installer and the AppImage from the programs `app.yml` built and tries them on new machines (D800) |
| `.github/workflows/check.yml`, `check-verus.yml` | Feedback on a push to a working branch; gates nothing |
| `.github/workflows/on-ci.yml` | Runs any command on a CI machine on request |
| `.github/workflows/app.yml` | Builds the app `just app-install` installs, after each landing |
| `.github/workflows/upstream.yml` | Checks each Monday what kyubi waits for in other projects, and keeps one issue on what has come |
| `.github/workflows/landing-lock.yml` | Deletes `ci/landing` and the requests `land/*` once their landing is over (D142, D220) |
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
  the skill and agent mirrors (`just sync-skills`, `just sync-agents`).
- `just md-check` runs `rumdl check .` and enforces the 22,000-byte cap
  on [AGENTS.md](../AGENTS.md).
- `just lint` (D83) runs what builds nothing: `md-check`,
  `skills-check`, `agents-check`, `reuse`, `setting-keys-check` (no
  former key of a setting is used, D1191; `just setting-keys` renames
  them), `upstream-lint`, `own-name-check` (`scripts/own-name-check.py`,
  D1230), `locks-check` (the `Cargo.lock` of each of the four
  workspaces, which asks the index and downloads no crate),
  `fmt-check-changed` (the format check narrowed to the Rust files
  changed since the merge base with `origin/master`: `cargo fmt --check`
  on each changed crate formatted as Rust, verusfmt on each changed file
  of `kyubi-core` and `kyubi-socks`; the whole `fmt-check` when a
  formatter setting, the toolchain, a workspace manifest or the justfile
  changed) and `api-check` (`scripts/verus-api-check.py`, D75). Use it
  while iterating.
- `just check` (D83; on CI since D93) runs `just lint`, then only the
  cargo stages that the branch's changes can affect, as
  `scripts/check-plan.py` chooses them against the merge base of `HEAD`
  with `origin/master` (committed, staged, unstaged and untracked files;
  it prints each stage with the reason it runs or is skipped): clippy on
  the root workspace if its crates or build configuration changed,
  clippy on `tor/` likewise, `just verus <crate>` (`cargo verus verify`
  with `--no-cheating`) for each crate of the justfile's `verified` list
  (`kyubi-core`, `kyubi-socks`, and the island crates `kyubi-settings`
  and `kyubi-media`) whose sources, or a path dependency's, changed, and
  `just erase <crate>` (the plain `cargo build`) for `kyubi-core` and
  `kyubi-socks` likewise. The justfile, the `check-*` scripts,
  `rust-toolchain.toml`, `.cargo/`, a path nobody classified, or no
  merge base runs every stage; documentation, CI, the other scripts and
  the test runner's `.config/nextest.toml` run none and no cargo.
  `just check all` runs every stage and the whole format check. Every
  stage builds in the worktree's own `target/check`
  (`scripts/check-target.sh`; `KYUBI_CHECK_TARGET` names another). A new
  worktree's first run that builds seeds it from the main checkout's
  units of the registry crates, never its units of kyubi's crates
  (`scripts/check-seed.py`, Q156), and sweeps it once a day.
  `KYUBI_CHECK_BASE` names another base ref than `origin/master`, to
  time or show one change on top of a commit of one's own. Leave it
  unset for the gate before a commit: with a later base, the branch's
  earlier commits count as unchanged and their stages are skipped.
  `just check-plan-test` checks the choice of stages and files, and
  `just check-target-test` proves in a throwaway repository that a
  shared directory leaks results across worktrees while per-worktree
  directories do not; CI's verify jobs run both.
- `just stage <name>` runs one of those stages, and
  `just check-stages <kinds>` names the ones the branch's changes can
  affect: what `check.yml` and `check-verus.yml` run.
- `just verify` runs `just verus` on every crate of `verified`, then
  `just api-check`; `just erasure` runs `just erase` on `kyubi-core` and
  `kyubi-socks`. CI and `just ci` run both whole.
- *Measured 2026-12-12* (D83 has the tables), on a Windows development
  machine shared with other builds, in a warm `target/check`: the old
  `just check`, every stage whatever changed, took 3 min 53 s with
  nothing changed, 4 min 28 s after a `kyubi-ui` file changed and 7 min
  51 s after a `kyubi-core` file did, two to three minutes of each in
  the format check over every file. The change-aware recipes took 15 to
  20 s for `just lint`, and for `just check` 15 s with nothing changed,
  47 s after a `kyubi-ui` change, 1 min 21 s after a `kyubi-socks`
  change and 6 min 19 s after a `kyubi-core` change, most of that Verus
  proving the core again. REUSE is most of what remains of `just lint`
  (9 to 37 s). A new worktree's first run that builds still seeds
  `target/check` (about 2 minutes) and builds kyubi's crates (about 11
  minutes for every stage).
- `just ci` runs, in order: `sweep` (deletes build output in `target/`,
  `tor/target/` and every worktree's `target/check/` unused for 72
  hours, under cargo's own lock), `md-check`, `skills-check`,
  `agents-check`, `reuse`, `locks-check`, `fmt-check`, `clippy` (the
  lint canary, then clippy and rustdoc on both workspaces with warnings
  denied), `deny` (cargo-deny on both), `test` (nextest, with insta
  snapshots checked through `cargo insta test`, and doctests, on both),
  `verify` and `erasure`. Each recipe also runs alone (`just clippy`,
  etc.). A cold run builds GPUI, matrix-sdk and arti, taking tens of
  minutes and about 10 GB of disk.
- `just e2e` runs the end-to-end tiers outside `just ci`: T0 (mock
  server), T1a (throwaway tuwunel on loopback), T1b (automation binaries
  built as `just automation-build` does, driving the real window
  minimized through `kyubi-ctl`), `a11y` (live OS accessibility tree via
  `kyubi-ctl a11y`), `leak` (T3), and `tor` (real `kyubi-tor` on a
  private chutney Tor network beside tuwunel). On Windows tuwunel, tor
  and chutney run in the WSL2 distribution `kyubi-harness`;
  `just e2e-setup` installs them there. Each tier prints `RAN`,
  `SKIPPED` or `FAILED`; `just e2e --tier mock` or `--tier real` runs
  one tier alone; `--tier gui-order` runs the kyubi-ctl gui test, then
  the key-pool gui test alone. `just e2e --tier tor-live` uses the
  public Tor network; it runs only when named and only with the user's
  go-ahead (D44). `just e2e-up` and `just e2e-down` start and stop a
  seeded server for `kyubi-ctl` sessions
  ([testing-and-automation.md](testing-and-automation.md#a-throwaway-local-homeserver)).
- `just land -F <message file>` checks HEAD on CI as one commit on the
  latest `origin/master`, in one run with the other features that wait,
  updates local `master` first, and then pushes local `master` to
  `origin/master`
  ([testing-and-automation.md](testing-and-automation.md#ci-as-the-gate),
  D103, D220). `just land --withdraw` takes the branch's landing back.
  `just land-test` tests it and the next two.
- `just merge-records` settles, in a merge that stopped, the conflicts
  of the records, a few lists and Rust code where both sides only added
  something (D221, D223, D224, D226).
- `just app-install` installs the app CI built from master for this
  user; `--wait` waits for the build, `--rollback` returns to the
  version before
  ([testing-and-automation.md](testing-and-automation.md#the-installed-app)).
- `just attention` lists what the scheduled and after-landing runs and
  GitHub's scanners have found on master
  ([testing-and-automation.md](testing-and-automation.md#what-the-runs-after-a-landing-find)).
- `just upstream` checks what kyubi waits for in other projects
  ([docs/upstream.toml](upstream.toml), D760) and says what has come and
  what to do then; `just upstream <name>` checks one entry.
  `just upstream-lint`, part of `just lint`, finds a wait that is not on
  the list
  ([testing-and-automation.md](testing-and-automation.md#what-kyubi-waits-for-in-other-projects)).
- `just privacy` looks for what names a person or a computer in every
  tracked and staged file, and has git's hooks refuse it from then on,
  in all worktrees of the clone (D1142). Put further words that nobody
  may read into `.git/privacy/words`, one a line. Where one file has to
  hold such a word all the same, `allow PATH: LINE` there lets that file
  hold that whole line, and no other. `just privacy-test` tries to get
  one past it. `just gh` asks it about what GitHub would publish
  (D1402). Commits have to be made in UTC, with `TZ=UTC`, unless
  `git config kyubi.anyTimeZone true` is set.
- `just github-setup` says where the GitHub repository's settings differ
  from `.github/repository.json`, and `--apply` sets them. Change a
  setting in the file, and then with this.
- `just gh <args>` is `gh` on this clone's `origin`. Use it for every
  `gh` call, so that a fork's clone uses the fork.
- `just ctl-fetch [<commit>]` downloads CI's automation build of a
  pushed commit (`HEAD` by default), for the system it runs on, into
  `target/kyubi-ctl/bin/dev/` with `kyubi-ctl` and the seeder beside it;
  `just e2e-up --fetched` starts the harness with that seeder, so a live
  session needs no local build
  ([implementation/kyubi-ctl.md](implementation/kyubi-ctl.md)). Status,
  2026-12-14: tested end to end. The download, the sidecar check,
  `just e2e-up --fetched` and a launch whose window rendered ran against
  CI run 49238794224, once [D86](architecture.md#decision-records) had
  the CI build embed gpui-pre-windows' compiled shaders (before it, the
  fetched app could not open its window on another machine;
  [TODO.md](../TODO.md), "`just ctl-fetch` end to end", under Done).
- `just leak-test` runs the network-leak harness in a child process
  under hostile proxy variables, watched by a fake SOCKS recorder and
  listeners that must see nothing; exits 0 only when clean runs pass and
  an injected direct request is caught
  ([testing-and-automation.md](testing-and-automation.md#11-the-network-leak-harness)).
  `just leak-test --os` adds the OS-level tier (a network namespace with
  tcpdump and strace on Linux, Filtering Platform auditing on Windows).
  It needs root or an elevated shell and changes system state while it
  runs, so it runs in CI (`leak-os-linux`, `leak-os-windows`), or
  locally only with the owner's go-ahead.
- `just test-ui` runs the tests of `kyubi-ui` and the feature crates
  (`#[gpui::test]` view tests); `SEED` and `ITERATIONS` pass through.
  `just test-ui 1/2` runs every second one and `2/2` the others.
- `just snapshots` lists pending insta snapshots. Read each diff and
  justify it in the commit before accepting with `cargo insta review`;
  never accept blindly.
- `just fuzz [<target>|all] [seconds]` runs the fuzz targets in `fuzz/`
  through cargo-fuzz on the nightly toolchain, 60 seconds each by
  default
  ([testing-and-automation.md](testing-and-automation.md#8-fuzzing)).
- `just kani [<crate>|all] [<harness>]` runs the Kani proof harnesses of
  the crates `scripts/kani.sh` lists, or one harness of one crate. Kani
  is installed on Linux CI only, so here it prints `SKIPPED`; run it
  with `kani.yml`'s `workflow_dispatch`
  ([testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani),
  D105).

## What still runs locally

Nothing that compiles, unless the user asks for it
([D93](architecture.md#decision-records)): `just fmt`, `just lint`, and
the scripts and their tests, which need no build. Two things need this
machine itself:

- a live `kyubi-ctl` session that someone watches, or that depends on
  this desktop, from a build CI made (`just ctl-fetch`). A scripted
  session runs on CI;
- the installed app (`just app-install`), which is the user's.

Everything else runs on CI
([CI while you work](testing-and-automation.md#ci-while-you-work),
[Anything else on CI](testing-and-automation.md#anything-else-on-ci)).
`--tier tor-live` uses the public Tor network, so it runs only with the
user's go-ahead, anywhere (D44).

## Skills and companions

`.agents/skills/` is canonical; `.claude/skills/` is a byte-for-byte
mirror refreshed by `just sync-skills` (and checked by
`just skills-check`). Similarly, `.agents/agents/` is canonical for
agent descriptions and prompt bodies; `.claude/agents/` (Claude Code)
and `.codex/agents/` (Codex) are synced by `just sync-agents` and
checked by `just agents-check` while keeping their harness-specific
settings (`model`, `effort`, `model_reasoning_effort`).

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
here (a second nightly) waits on the user's go-ahead. `kani-verifier` is
never installed here: it runs on Linux CI only (`kani.yml`, D105). A
dependency change is one commit: the manifest, the lockfile and its row
in [dependencies.md](dependencies.md). `[patch.crates-io]` entries and
git dependencies need a D-record. A version bump goes through
`dependencies.md` and D1 like any other dependency change.
