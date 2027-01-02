# Testing and automation

Kyubi's code will be written by AI coding agents. This document designs
how its correctness is checked without a person at the keyboard: which
tests and analyses guard the unverified shell, how a whole Matrix
conversation is staged on a throwaway homeserver, how the network-leak
guarantees are proved by measurement, and how an agent drives the
running application the way browser tools let an agent drive a web page,
without screenshot-and-click computer use.

Status: **built in part**, checked 2026-12-18. The end-to-end harness,
`kyubi-ctl`, the leak harness, the test layers' recipes, CI and
`just land` exist ([milestones.md](milestones.md) gives when, with
evidence); [Planned just recipes](#planned-just-recipes) says which
recipes exist and since when, and what is left is in
[TODO.md](../TODO.md). Each design element is marked **decided** (backed
by a decision record in
[architecture.md](architecture.md#decision-records)), **proposed** (the
recommendation, open to revision before code depends on it) or **open**
(a question with a Q-number in [open-questions.md](open-questions.md)).
The questions this document raises are numbered in open-questions.md and
listed under [Open items](#open-items). An element that depends on one
is marked "proposed, pending" with its Q-number. "Tested" never means
"verified": verified means proved by Verus
([glossary](architecture.md#glossary)). The Verus side, what is proved
and how proofs are kept healthy, is in
[verification.md](verification.md) and is not repeated here.

Under [D18](architecture.md#decision-records) verification reaches as
far as Verus can express: the pure core first, then verified islands
inside shell crates, with shells written sans-IO so that a core function
or an island can take over the logic between two awaits
([verification.md](verification.md#reach-of-verification-d18)). This
document covers what is left: code under the exception classes EX-1 to
EX-5 ([verification.md](verification.md#exception-classes)), islands
whose attempt did not verify, the async control flow around step
functions, and the checks that the shell carries out what the core
decided. What was verified, and what an attempt left unverified, is read
from the entries in [verification-ledger.md](verification-ledger.md),
never inferred from a passing test.

Versions and API facts come from the research records of 2026-11-28
([gpui internals](research/testing-gpui-internals.md),
[in-app automation](research/testing-in-app-automation.md),
[accessibility automation](research/testing-a11y-automation.md),
[Matrix end-to-end](research/testing-matrix-e2e.md),
[Rust tooling](research/rust-tooling-testing.md)). Versions added here
were checked against the crates.io API
(`https://crates.io/api/v1/crates/<name>`) on 2026-11-28. Facts dated
2026-11-29 come from a review pass that read the crate sources (gpui-pre
0.3.14, gpui-base 0.11.0, matrix-sdk 0.20.0, tokio 1.54.1, interprocess
2.4.10, tracing 0.1.44) and the Rust reference. Claims that rest on
inference or a search snippet say so.

## Contents

- [Principles](#principles)
- [Assurance layers for the shell](#assurance-layers-for-the-shell)
  - [1. Types that make bugs uncompilable](#1-types-that-make-bugs-uncompilable)
  - [2. Lints](#2-lints)
  - [3. Unit and integration tests](#3-unit-and-integration-tests)
  - [4. GPUI view tests](#4-gpui-view-tests)
  - [5. Property and model-based tests](#5-property-and-model-based-tests)
  - [6. Snapshot tests](#6-snapshot-tests)
  - [7. Log event names](#7-log-event-names)
  - [8. Fuzzing](#8-fuzzing)
  - [9. Bounded model checking with Kani](#9-bounded-model-checking-with-kani)
  - [10. Fault injection](#10-fault-injection)
  - [11. The network-leak harness](#11-the-network-leak-harness)
  - [12. What kyubi presents on the wire](#12-what-kyubi-presents-on-the-wire)
  - [Step functions and the async shell](#step-functions-and-the-async-shell)
- [End-to-end Matrix tests](#end-to-end-matrix-tests)
  - [Tiers](#tiers)
  - [Harness homeservers and the `https` rule](#harness-homeservers-and-the-https-rule)
  - [Mock homeserver through kyubi's own constructor](#mock-homeserver-through-kyubis-own-constructor)
  - [A throwaway local homeserver](#a-throwaway-local-homeserver)
  - [Scripted peers](#scripted-peers)
  - [E2EE scenarios](#e2ee-scenarios)
  - [An agent as another Matrix user](#an-agent-as-another-matrix-user)
- [Live automation of the running app](#live-automation-of-the-running-app)
  - [Why actions are the automation surface](#why-actions-are-the-automation-surface)
  - [Shape](#shape)
  - [Gating: dev builds only](#gating-dev-builds-only)
  - [Transport, discovery and the token](#transport-discovery-and-the-token)
  - [Subcommands](#subcommands)
  - [The semantic snapshot](#the-semantic-snapshot)
  - [Waiting for idle](#waiting-for-idle)
  - [Screenshots per OS](#screenshots-per-os)
  - [Test-account control](#test-account-control)
  - [Redaction and the D16 review](#redaction-and-the-d16-review)
  - [The agent loop](#the-agent-loop)
  - [The OS accessibility channel](#the-os-accessibility-channel)
  - [What kyubi's UI must do for automation](#what-kyubis-ui-must-do-for-automation)
- [Commands, CI and the pre-commit gate](#commands-ci-and-the-pre-commit-gate)
  - [Planned just recipes](#planned-just-recipes)
  - [CI matrix](#ci-matrix)
  - [CI while you work](#ci-while-you-work)
  - [Cloud threads](#cloud-threads)
  - [Anything else on CI](#anything-else-on-ci)
  - [CI as the gate](#ci-as-the-gate)
  - [CI-built binaries for live sessions](#ci-built-binaries-for-live-sessions)
  - [The installed app](#the-installed-app)
  - [The packages](#the-packages)
  - [The player's FFmpeg](#the-players-ffmpeg)
  - [What an agent runs before committing](#what-an-agent-runs-before-committing)
  - [One target directory per worktree](#one-target-directory-per-worktree)
- [Open items](#open-items)
- [Decision records](#decision-records)

## Principles

**Proposed.** Five rules shape every section below.

1. **Decisions are proved, not tested.** Under
   [D15](architecture.md#decision-records), code that decides lives in
   `kyubi-core` and is verified. The shell is tested for one thing above
   all: that it carries out exactly what the core decided. If a shell
   test is the only check on a decision, the decision is in the wrong
   crate. A test never stands in for a verification attempt either: a
   kernel that [D18](architecture.md#decision-records) names as a
   verified-island candidate is attempted in Verus first, and the tests
   here cover what its ledger entry records as left unverified.
2. **One command per layer, and a skip is never a pass.** Every layer
   runs from one `just` recipe. A layer that cannot run on the current
   machine (no homeserver runtime, no admin rights, no nightly) prints
   `SKIPPED` with the reason and records it in a machine-readable
   summary, so an agent cannot read a skip as success.
3. **Deterministic by construction.** Seeds are printed on failure and
   accepted as input. Clocks are injected. Retries are off: a flaky test
   is a bug.
4. **Synthetic data only.** No test, fixture, snapshot or automation
   session touches a real account, a real homeserver or real keys.
   Fixture names are generated, never drawn from real accounts
   ([D7](architecture.md#decision-records), and the identifier rule in
   [AGENTS.md](../AGENTS.md#rules-that-bind-from-the-first-line-of-code)).
5. **What an agent can drive, it can check.** Every behaviour reachable
   by a person is reachable by a named action, and every state a person
   can see is readable as structured data. Screenshots are for visual
   review, never the only evidence.

## Assurance layers for the shell

The layers run from cheapest to most expensive. Each one says what it
catches, which crates use it, and the one command that runs it. Every
command below exists on 2026-12-18; `just kani` was added that day
(D105).

| # | Layer | Catches | Crates | Command |
|---|---|---|---|---|
| 1 | Types | Wrong account, skipped permission check, mixed-up IDs, ignored results | all shell crates | `just ci` (it compiles) |
| 2 | Lints | Forbidden constructors and calls, panics on input, unsafe | all | `just clippy` |
| 3 | Unit and integration tests | Logic and glue bugs | all | `just test` |
| 4 | GPUI view tests | Keystroke, focus and view wiring | `kyubi-ui`, `kyubi-feature-*` | `just test-ui` |
| 5 | Property and model-based tests | Edge cases; shell glue diverging from the core | `kyubi-ui`, `kyubi-settings`, `kyubi-matrix`, `kyubi-net`, `kyubi-tor` | `just test` |
| 6 | Snapshot tests | Unreviewed changes to large outputs | `kyubi-settings`, `kyubi-ui` | `just test` |
| 7 | Log event names | A renamed, removed or composed log event; a field that changed name or type; a value in the `kyubi logs` outline | every crate that logs, and `kyubi` | `just test` |
| 8 | Fuzzing | Panics and hangs on untrusted bytes | `fuzz/` workspace | `just fuzz <target>` |
| 9 | Kani (Linux CI, nightly) | Panics and overflow on every input up to a bound | `kyubi-media`, `kyubi-net`, `kyubi-settings`: shell parsers and conversions left unverified | `just kani` |
| 10 | Fault injection | Wrong behaviour when the helper dies or the server fails | `kyubi-net`, `kyubi-matrix`, `kyubi` | `just test`, `just e2e` |
| 11 | Network-leak harness | Any connection or DNS lookup outside the SOCKS path; a proxy taken from the environment | `kyubi-net`, `kyubi` | `just leak-test` |
| 12 | Wire identity (D23) | A User-Agent, header, ClientHello or login body that differs from matrix-sdk's own defaults; a device name, OAuth field or identifier that names kyubi | `kyubi-net`, `kyubi-matrix`, `kyubi-e2e` | `just test`, `just e2e` |

[Step functions and the async shell](#step-functions-and-the-async-shell)
says which of these layers carry D18's sans-IO split.

### 1. Types that make bugs uncompilable

The principle is **decided**: D15 requires that an authorization be a
capability token the shell cannot forge, and boundary 3 in
[architecture.md](architecture.md#shape-of-the-system) allows only
`kyubi-net` to build an HTTP client. The named types below are
**proposed**: the token pattern is proposed in verification.md, and the
client newtype is a proposed detail in privacy-and-security.md.

The cheapest test is a program that cannot be written. Kyubi uses types
for each of these:

- **Capability tokens from the core.** `KeyPoolPermit`, `SendPermit`,
  `ReceiptPermit`, `EgressPermit` and `Authorized` are values only
  `kyubi-core` constructs: private fields, no public constructor, no
  `Clone`, taken by value by the effect function
  ([verification.md](verification.md#how-the-shell-uses-the-core),
  [D15](architecture.md#decision-records)). The shell cannot send a
  receipt without first asking the core, and `kyubi-net` cannot open a
  route without an `EgressPermit`.
- **The client newtype.** `kyubi_matrix::account::build_client` takes
  the HTTP client only as a newtype that `kyubi-net` alone constructs
  ([privacy-and-security.md](privacy-and-security.md#the-one-http-client-constructor)).
- **Newtypes for identifiers.** `AcctId`, `PanelId`, `NodeId`, an
  interned room-list entry key and automation aliases are distinct
  types, so an account ID cannot be passed where a panel ID is expected,
  and a Matrix room ID cannot become an element ID by accident.
- **Typestate where order matters.** An account moves through its
  lifecycle states
  ([accounts-and-crypto.md](accounts-and-crypto.md#states)). Operations
  valid only in one state take that state's type, so "send before login"
  does not compile.
- **`#[must_use]`** on permits, on functions returning `Result` or a
  decision, and on guards. The workspace lints `let_underscore_must_use`
  and `unused_result_ok` stop a silent discard
  ([lints](implementation/rust.md#lints)).
- **Hand-written `Debug`** on types that hold tokens or identifiers, so
  a derive cannot print them into a log (rust skill).

**How it is checked.** Compiling is the check. Each capability token
also gets a `compile_fail` doctest in the crate that consumes it,
showing that a struct literal or a clone is rejected. A `compile_fail`
doctest passes on any compile error, so each one is a single line of
misuse with a comment naming the error it expects. Doctests run under
`cargo test --doc`, because nextest does not run them
([research](research/rust-tooling-testing.md#2-testing)).

### 2. Lints

**Proposed** details of a decided rule (boundary 3 in
[architecture.md](architecture.md#shape-of-the-system)). The lint set
itself is in
[implementation/rust.md, Lints](implementation/rust.md#lints), which
takes the rust skill's block and records kyubi's values and sanctioned
sites; this section lists what it catches for testing purposes.

- **Clippy** with the default groups, `pedantic`, and cherry-picked
  restriction lints (`unwrap_used`, `panic`, `string_slice`,
  `print_stdout`, `exit`, `map_err_ignore`, `cfg_not_test` and others),
  never the whole restriction group. Input-parsing crates (`kyubi-net`,
  `kyubi-matrix`, `kyubi-settings`) add `expect_used` and
  `indexing_slicing` at their roots, because a panic there is a remote
  crash.
- **`disallowed-methods`, `disallowed-types` and `disallowed-macros`**
  in one root `clippy.toml` and one in `tor/`: every `reqwest::Client`
  constructor outside `kyubi-net`, `matrix_sdk::Client::builder` outside
  `build_client`, raw sockets and local name resolution, GPUI's
  HTTP-client setters, `gpui::text!`
  ([privacy-and-security.md](privacy-and-security.md#the-one-http-client-constructor),
  [ui-and-keyboard.md](ui-and-keyboard.md#accessibility)).
- **Unsafe.** `unsafe_code = "deny"` workspace-wide, raised to
  `#![forbid(unsafe_code)]` at the root of every crate that has no
  planned FFI. `inventory::submit!` passes `forbid`
  ([Q53](open-questions.md#settled-by-a-test-or-prototype), tested on
  Windows 2026-11-29), so registering crates carry it too.
- **Warnings fail the gate** through `CARGO_BUILD_WARNINGS=deny`, never
  `RUSTFLAGS=-Dwarnings`
  ([research](research/rust-tooling-testing.md#1-cargo-and-toolchain-changes-the-skill-must-teach-20252026)).
- **Lint canary.** A lint that silently stops firing is worse than none.
  `lint-canary/`, its own workspace outside both kyubi workspaces and
  not in the crate map, calls the disallowed paths it can load once
  each; `just lint-canary` (part of `just clippy`) fails if clippy
  *passes* or misses one. It settled
  [Q54](open-questions.md#settled-by-a-test-or-prototype) on 2026-11-29:
  an entry for a crate the linted crate does not load is silent.
- **Dependency checks.** `cargo deny check` in each workspace (licences,
  advisories, sources, the HTTP-client ban list, and reqwest's
  `system-proxy` feature, which [D20](architecture.md#decision-records)
  bans in `deny.toml`) and `cargo tree -i` audits for HTTP clients
  ([dependencies.md](dependencies.md#cargo-deny)). Feature unification
  does not enable `system-proxy` through another crate (the audits of
  [Q52](open-questions.md#settled-by-a-test-or-prototype), 2026-11-29).

**Command:** `just clippy` runs clippy on both workspaces with
`--all-targets --locked`, the canaries, and `cargo deny check`.

### 3. Unit and integration tests

**Proposed.**

- **Runner.** cargo-nextest 0.9.152 (2026-11-13).
  [dependencies.md](dependencies.md#development-tools) calls it a
  convenience: `cargo test` stays sufficient and nothing depends on
  nextest's behaviour. nextest does not run doctests, so `just test`
  runs `cargo test --doc` as a second step
  ([research](research/rust-tooling-testing.md#2-testing)).
  Configuration lives in `.config/nextest.toml` with `retries = 0` and a
  limit per test: reported as slow after each minute and killed after
  twenty, so a test that hangs names itself and ends its job (added
  2026-12-12, after a CI test job ran 1 hour 40 minutes and its log was
  lost to the cancellation). In the end-to-end tiers other than `tor` it
  is killed after eight (2026-12-22, after a test that hung kept a
  landing's failure back by a quarter of an hour). Since 2026-12-13 (M6
  12C) the `e2e` profile, which inherits the rest from `default`, writes
  a JUnit report for the end-to-end tiers
  ([One command](#a-throwaway-local-homeserver)); the `ci` profile that
  would write one for `just test` is not built.
- **Layout.** Unit tests in `#[cfg(test)] mod tests` at the bottom of
  the file; integration tests in one binary per crate
  (`tests/it/main.rs` with submodules), because each file in `tests/`
  links a separate executable, which is slow on MSVC and costs disk.
  *Built, 2026-12-02:* every crate with integration tests sets
  `autotests = false` and declares the one `[[test]]`, named `it`. Files
  that predate the rule stay where they are, directly under `tests/`,
  and `tests/it/main.rs` includes each as a module with
  `#[path = "../<file>.rs"]`, so their golden files and the paths
  documents cite do not move. A file's tests are selected by module:
  `cargo nextest run --workspace -E 'package(kyubi-e2e) & test(/^leak::/)'`.
  On 2026-12-02 this took the root workspace from 46 test binaries to 24
  and `tor/` from 4 to 3, with the same 179 and 20 tests.
- **Packages by filter, not by `-p`.** Cargo resolves features over the
  packages a command selects, so `-p kyubi-e2e` builds its own copy of
  every dependency whose features differ from the `--workspace` build
  `just test` makes. The e2e and leak scripts therefore run nextest with
  `--workspace` and a `package(...)` filter, and their plain builds (the
  seed binary, the automation build, `kyubi-ctl`) use
  `cargo build --workspace --bin <name>`. Measured on 2026-12-02 from
  cargo's own unit lists: the `-p` forms added 190 to 211 units each
  beyond the workspace test build, and the change took the units these
  commands use from 1,423 (10.0 GB) to 981, 4.7 GB fewer. A test build
  and a plain build still differ by about 47 units, because `cargo test`
  enables the dev-dependencies' features. Release builds stay `-p kyubi`
  ([Gating](#gating-dev-builds-only)), which is the point of their own
  feature set.
- **Shared helpers** behind a `testing` feature
  (`#[cfg(any(test, feature = "testing"))] pub mod test_utils;`),
  matrix-sdk's own pattern, or a `publish = false` dev-only crate. The
  `testing` feature never appears in a `[dependencies]` table that
  ships.
- **Fakes over mocks.** A boundary goes behind a trait kyubi owns and
  gets a hand-written fake: `AccountHandle` for the UI, a fake clock, a
  fake keyring store, a fake Tor supervisor. mockall 0.15.0 (2026-06-28,
  per the [research record](research/rust-tooling-testing.md#2-testing);
  a candidate only in
  [dependencies.md](dependencies.md#errors-tests-and-fuzzing)) would be
  added only where call expectations are themselves the assertion.
- **Async.** Account actors are tested under `#[tokio::test]`. D11's
  random start delays use tokio's paused clock (`start_paused = true`,
  `test-util` feature) only in tests that do no network I/O. tokio's
  `time::pause` documentation (tokio 1.54.1, `src/time/clock.rs`) says
  that when the runtime has no work to do, the paused clock is
  auto-advanced to the next pending timer. A runtime waiting on a real
  socket has no work to do, so matrix-sdk and reqwest timeouts could
  fire at once against wiremock. Tests against `MatrixMockServer` run on
  real time, and the delay schedule itself is tested through the
  injected clock. How the synchronous step functions between awaits are
  tested apart from the async code around them is in
  [Step functions and the async shell](#step-functions-and-the-async-shell).

Each crate tests its own glue. `kyubi-matrix` tests actors against
`MatrixMockServer`
([below](#mock-homeserver-through-kyubis-own-constructor));
`kyubi-settings` tests the format adapters against fixture files;
`kyubi-net` tests the client recipe per network policy; `kyubi-tor`
tests the bridge with recorded handshakes.

**Command:** `just test` (both workspaces, then doctests).

### 4. GPUI view tests

**Proposed**, extending [ui-and-keyboard.md](ui-and-keyboard.md#testing)
and the gpui skill's
[testing reference](../.agents/skills/gpui/references/testing.md).

**What they use.** All of these exist in `gpui-pre` 0.3.14 with its
`test-support` feature, and the test-infrastructure files are
byte-identical to Zed main at ec7624f1
([research](research/testing-gpui-internals.md#scope-and-evidence)):

- `#[gpui::test]` with `seed`, `seeds(..)`, `iterations`, `retries` and
  `on_failure`; the `SEED` and `ITERATIONS` environment variables
  override them, so one printed seed reproduces a failure. `retries`
  stays unused. `#[gpui::property_test]` wraps proptest and seeds it
  from `SEED`.
- `TestAppContext` and `VisualTestContext`: `add_window_view`,
  `simulate_keystrokes("ctrl-w v ctrl-w l")`, `simulate_input`,
  `dispatch_action`, `run_until_parked`, mouse simulation,
  `debug_bounds(selector)`, and the executor's `advance_clock` for the 1
  s multi-stroke timeout.
- **The accessibility tree.** Since gpui 0.3.0 the test window
  implements `a11y_init`, so `simulate_accessibility_activation` makes
  GPUI build the tree a screen reader is given, and
  `Window::debug_a11y_tree_json` dumps it. gpui-base's `test_support`
  and gpui-kit's query helpers, proposed here before, are not needed
  ([Q75](open-questions.md#settled-by-a-test-or-prototype)).
- **The `AccountHandle` fake.** Views talk to accounts only through
  `AccountHandle`
  ([architecture.md](architecture.md#runtimes-and-threads)).
  `FakeAccount` pushes scripted `VectorDiff<TimelineRow>` batches and
  status values and records every command the view sends.

**How a test drives and asserts.** A test drives the window only through
`dispatch_action` and `simulate_keystrokes`, which keeps the
keyboard-only contract honest. It asserts on kyubi's own state: the
core's regions, trees and links, the focused `PanelId`, the commands
`FakeAccount` recorded, the [semantic snapshot](#the-semantic-snapshot),
and role and label facts from the query helpers. It asserts on pixels
never.

**What does not work in tests** (all from source reading, 2026-11-28):

| Limitation | Consequence | Workaround |
|---|---|---|
| The AccessKit tree is never built in `TestAppContext`: `TestWindow` does not implement `a11y_init`, so `Window::debug_a11y_tree_json()` returns `None` | No AccessKit assertions in view tests | Role and label assertions through gpui-base `test_support`; AccessKit checks in the [OS accessibility channel](#the-os-accessibility-channel) |
| Work spawned on tokio is invisible to `run_until_parked`; awaiting it panics unless `allow_parking()` is called | A view test cannot use a real `matrix_sdk::Client` | `FakeAccount`; actors are tested separately under `#[tokio::test]`. A view test that needs `allow_parking()` is reaching past `AccountHandle` |
| `TestWindow::simulate_appearance_change` is `pub` (`platform/test/window.rs`), but `TestWindow` is re-exported only `pub(crate)` (`platform/test.rs`), so code outside gpui cannot reach it | The OS-appearance callback cannot be driven | The core decides the mode; the test calls the workspace's `on_os_appearance` directly; the one line of glue is [Q58](open-questions.md#settled-by-a-test-or-prototype) |
| `NoopTextSystem` by default | No real text shaping, so text metrics are not the platform's | `build_with_text_system(..)` with the platform text system where a test needs real metrics |
| No headless renderer on Windows (`current_headless_renderer()` is `Ok(None)`) | No pixel tests on Windows | Pixel baselines, if any, run on Linux with the wgpu headless renderer and Mesa |
| `dispatch_keystroke` simulates IME | Real CJK composition is not exercised | Manual check per OS ([Q98](open-questions.md#settled-by-a-test-or-prototype)) |

**Tests every view gets** (proposed):

- **Action registry drift.** One test iterates `all_action_names()` and
  asserts that every kyubi action has documentation
  (`action_documentation`), builds with `build_action(name, None)` or
  has a JSON Schema (`action_schema_by_name`), and is reachable from a
  binding or the palette. This is the test that keeps the
  [automation surface](#why-actions-are-the-automation-surface)
  complete.
- **Accessibility contract.** Render each view and assert that every
  element gpui-base's `snapshots(window)` reports with a role has a
  label and an element path unique in the frame. Two limits of gpui-base
  0.11.0 shape this test (checked in `src/test_support.rs`, 2026-11-29).
  First, `ElementSnapshot` keeps role, path, states, value, bounds,
  label, description and placeholder, but no `accessibility_id`, so the
  `accessibility_id` scheme in
  [What kyubi's UI must do](#what-kyubis-ui-must-do-for-automation) is
  asserted only out of process, unless an `accessibility_id` field is
  added upstream. Second, `snapshots` lists only elements that opted in
  with `.test_support()`, so an element that lacks the call is invisible
  to the test. kyubi-ui's element helpers for role-bearing elements
  therefore always call `.test_support()`, and the out-of-process smoke
  test catches what escapes them.
- **Golden semantic snapshot** of each view in a fixed state, through
  insta ([Snapshot tests](#6-snapshot-tests)).
- **Random interleavings.** Wiring tests that involve async drains run
  with `iterations = 50` in CI.

**Command:** `just test-ui` (`kyubi-ui` and the feature crates;
`ITERATIONS` and `SEED` pass through).

*Built, 2026-12-06:* `#[gpui::test]` view tests are in `kyubi-ui`
(`features/tests.rs`, `workspace/view_tests.rs`,
`workspace/notifier.rs`) and in the feature crates (pins, polls,
reporting, spaces, threads). They run in `just test` like every other
test, and `just test-ui` runs the tests of those crates alone, with a
nextest filter on the package so the build stays the workspace's.

*Built, 2026-12-13 (M6 task 7C):* the registry-drift test, `kyubi-ui`'s
`workspace/drift_tests.rs`. It checks every action in the registry of
`kyubi-ui`'s test binary outside the namespaces GPUI, gpui-base and
gpui-component register, and outside the actions `kyubi-ui`'s own tests
declare. Each must have documentation, build without arguments or have a
JSON Schema, and be bound in either preset's default keymap or have a
row in the palette's table. `workspace/palette_tests.rs` holds the
palette's side (D165): it runs every entry offered from each of ten
places (no account, a selected message, the composer, the members, the
navigator, the account manager, the settings, the log, a split window, a
dock) and fails on one that changes nothing in the snapshot, asks
nothing of an account and says nothing. The actions reached neither way
are named in the test with the reason and, where `kyubi-ui`'s test
binary holds them, the actions the keyboard reaches the same effect
through, which it checks are reached in each preset. Four name none
(2026-12-13, M6 tasks 8A and 11B): the selects of the space browser and
of the thread panel and list, whose relative moves are the spaces and
threads modules' actions, which the test binary does not link, so their
reasons name them instead. `event::SelectRow` names the event panel's
`event::SelectNextRow` and `SelectPrevRow`. The exceptions are the
absolute selects, which are what selecting through the accessibility
tree does, the divider's resize, and three with an open
[TODO.md](../TODO.md) item (login and recovery, which wait for masked
fields, and `workspace::ResizeDock`, whose `space d` keys are unbound).
The feature-module crates are not linked into `kyubi-ui`'s tests, so
their actions are not checked there. CI's `test` job, on Linux and
Windows, runs `just test-ui` a second time with `ITERATIONS=50`, so
every `#[gpui::test]` of `kyubi-ui` and the feature crates, the async
wiring tests among them, runs under 50 seeds of the test dispatcher
(locally, 2026-12-13: `kyubi-ui`'s 190 tests in 113 s, against 18 s at
one). Since 2026-12-22 the dev profile optimizes GPUI and its component
crates, which halves the time these tests take
([D222](architecture.md#decision-records)). A test that walks through
all there is of something, such as every setting or every palette entry,
takes longer with each one added, and 50 of its passes reach nextest's
limit of 20 minutes. If no order of tasks changes what it sees, it is a
plain `#[test]` over `TestAppContext::single()`, which runs once.

**The accessibility contract** (built 2026-12-22, answering
[Q75](open-questions.md#settled-by-a-test-or-prototype)).
`workspace/contract_tests.rs` connects a screen reader to a view test's
window (gpui 0.3.0's `simulate_accessibility_activation`) and judges
every frame the test draws from there on, by the tree GPUI made for the
reader (`Window::debug_a11y_tree_json`). Every fixture of the workspace
does so, and the workspace walk judges the same after each step (its
rule 9), so a view needs no accessibility test of its own: any test that
puts it on screen is one. A frame breaks the contract when

1. an element with a role a reader names has no name (a `Label` is named
   by its value, as AccessKit's adapters read it);
2. an element with a selected state, or a button, has no Click;
3. a keyboard shortcut is empty or an action's name;
4. a masked field publishes its value;
5. a label, description, tooltip or placeholder holds a Matrix
   identifier, but for the two made-up ones the forms explain themselves
   with;
6. the keys move a selection that a reader is told nothing of: the focus
   is on an element with a selected entry inside it and none claims to
   be the active descendant, or it is in a text field beside a list with
   a selected entry, and no live region names that entry.

What the dump does not carry stays with the `a11y` tier: the
`accessibility_id`s, and what the platform's own tree makes of ours.

### 5. Property and model-based tests

**Proposed.** proptest 1.12.0 and proptest-state-machine 0.9.0 (both
2026-10-10, MIT OR Apache-2.0, MSRV 1.88; checked on crates.io
2026-11-28). Every counterexample a property test finds is added as a
fixed `#[test]` regression case; `proptest-regressions/` seed files are
gitignored and not committed, because RNG seeds silently stop testing
the original bug when a strategy changes and tests run on CI.

Two different kinds of property test exist, and they must not be
confused:

1. **Spec-intent tests** check that a core spec says what the design
   meant. They are designed in
   [verification.md](verification.md#property-tests-in-the-shell) and
   not repeated here.
2. **Differential tests of shell glue** check that the shell carries out
   exactly what the core decided. They are designed here.

**The oracle is the core's exec code.** Verus erases spec functions in a
plain `cargo` build, so a shell test cannot call "the spec". It calls
the same exec functions the proofs cover, which is the next best thing:
once a component's ledger entry records it as verified, they are proved
against the spec. Until then the oracle is only as good as the core's
own tests, and a disagreement may be the core's bug. The system under
test is the shell crate running under fakes. The test feeds both the
same inputs and compares the shell's observable effects with the core's
answer.

With proptest-state-machine, the *reference state machine* is plain data
advanced by calls into `kyubi-core`, and the *system under test* is the
shell. Planned machines:

| Shell glue | Generated transitions | Compared after every step |
|---|---|---|
| `kyubi-ui` workspace reconciliation | layout edits, focus moves, region moves, link changes, panel opens and closes, as actions and keystrokes; pointer moves; background events and dependency failures between any two steps ([family W](bug-ledger.md#checks-the-entries-call-for)) | The GPUI entity set equals the core's panel set; the focused GPUI handle is the core's focused panel; every link target exists; the frame drawn equals a forced full redraw's; what is drawn agrees with each `Snapshot`; every state kept per panel names a live panel |
| `kyubi-ui` timeline | `VectorDiff` batches from `FakeAccount`, selection moves | The rendered row order and selection equal the core's splice and selection results |
| Receipts and typing (D11) | focus changes across two fake accounts, reads, typing | Every receipt and typing command `FakeAccount` recorded was issued under a `ReceiptPermit` for the focused panel's account, and no other was sent |
| `kyubi-matrix` key-pool coordinator | accounts signing in, locking, pausing and moving profile; `security.key_pool.enabled` toggles; undecryptable rows; keys arriving | Every account asked holds a `KeyPoolPermit` for that row's account and room, in the core's candidate order; no account of another profile is ever asked; pooled rows disappear when the core's candidate set no longer holds their decrypting account |
| `kyubi-settings` store | edits from the UI, edits from outside, file reloads | The value subscribers see equals the core resolver's value over the parsed layers |
| `kyubi-net` client recipe | network policies, destination classes, stages (onboarding or a running account), URL shapes | The client's route equals the core's egress decision ([D16](architecture.md#decision-records)); `tor`, `tor-external` and `proxy` clients carry exactly one `Proxy::all` and every other client calls `no_proxy()` ([D20](architecture.md#decision-records)); every client sends the User-Agent `matrix-rust-sdk` ([D23](architecture.md#decision-records), [layer 12](#12-what-kyubi-presents-on-the-wire)) |

**The workspace walk, built 2026-12-19** (`kyubi-ui`'s
`workspace/walk_tests.rs`,
[family W](bug-ledger.md#checks-the-entries-call-for)). The first
machine of the table stands as a walk that judges by rules rather than
against the core: random walks of up to 40 steps over a workspace of two
fixture accounts whose actors take every command and answer none. Its
steps are actions (the key map's, with their arguments, and every action
that builds without them), layout edits taken more often than one action
among all, key bindings, plain keys, pointer moves and presses at random
points, turns of the clock, background events (log records, room-list
reorders, mentions, messages, account states, an account's removal, the
next call of the log reloader, the clipboard or the secret clipboard
failing), and an event racing a press or a key in one update. After
every step it judges: the frame drawn equals the frame a forced full
redraw draws; nothing is painted over an element but its descendants and
marked overlays; the focused element is drawn, and focus on a panel's
own handle is where its rule puts it; every state kept per panel names a
live panel of its kind; what is drawn agrees with the snapshot; the
docks and the groups have the places and sizes the core gives them, and
the centre's fill the rest (B277); a selection follows its entry across
a background event; enter in a new-tab panel opens the entry last drawn
selected; the log filter the settings claim is the one running. At its
end, save, restore and save again gives the same file. The two frame
checks are `kyubi-ui`'s `paint::checks` (`frame_is_current`,
`paint_order`), which any view test can call; the paint-order check
judges quads alone and its limits are in `paint.rs` and `TODO.md`'s
item. The test runs a fixed 24 cases from proptest seed 1 in every
`kyubi-ui` run (14.4 s on a Linux runner, 2026-12-19); `WALK_CASES` and
`SEED` widen it:

```sh
just gh workflow run on-ci.yml --ref <branch> -f os=linux -f setup=build \
  -f run='WALK_CASES=200 SEED=7 cargo nextest run --workspace --locked -E "test(the_workspace_holds)"'
```

A walk's failure prints the steps it took and proptest's shrunk input;
each real bug it found is a fixed regression test beside it.

Boundary code under D15's exception classes (floating-point pixel
geometry, text shaping, library parsing: EX-1, EX-2, EX-3 and EX-5 in
[verification.md](verification.md#exception-classes)) is covered by
ordinary property tests at the boundary: round-trips, bounds, and
"output converts into a valid core value".

**Verified islands** ([D18](architecture.md#decision-records)) add two
kinds of property test, both designed in
[verification.md](verification.md#verified-islands):

- **Trusted library specifications are exercised.** Every
  `assume_specification` or `external_type_specification` an island
  relies on names a property test in the same crate that calls the real
  library function and checks the assumed postcondition. The proof is
  only as good as these assumptions, so this test is the one check on
  them.
- **Islands that did not verify are tested.** The island candidates
  (timeline merge and local-echo reconciliation in `kyubi-matrix`, the
  SOCKS handshake step in `kyubi-tor`, the format-to-core conversions in
  `kyubi-settings`, the attachment decision inputs in `kyubi-media`) are
  attempted in Verus first. While an attempt is in progress, or after
  one fails, the island stays ordinary code, and a property test of its
  candidate properties covers what the island's
  [ledger entry](verification-ledger.md) records under "Left
  unverified". An island that verified keeps its boundary tests but
  needs no property test of what was proved.

**Command:** part of `just test`. A deeper run sets `PROPTEST_CASES` and
`ITERATIONS` higher in the nightly CI job.

### 6. Snapshot tests

**Proposed.** insta 1.49.0 and cargo-insta 1.49.0 (2026-10-03), with the
`json`, `yaml` (for the semantic snapshots) and `redactions` features,
as [dependencies.md](dependencies.md#errors-tests-and-fuzzing) lists
them.

- **What is snapshotted.** Output too large to write by hand: the
  generated JSON Schemas and diagnostics in `kyubi-settings`, the
  generated keymap schema, golden semantic snapshots of views, and the
  rendering of representative `formatted_body` samples into kyubi's
  rich-text model.
- **Redactions** replace event IDs, timestamps, `acct-` UUIDs and ports,
  so snapshots are stable and hold no identifiers.
- **`just test` and CI** both run snapshot tests as
  `cargo insta test --check --unreferenced=reject`, so an unreferenced
  snapshot that passes locally cannot fail only in CI. Snapshot files
  are LF.
- **Agents never accept snapshots blindly.** Running
  `cargo insta accept` or setting `INSTA_UPDATE=always` to make a test
  pass is forbidden. An agent shows the diff
  (`cargo insta pending-snapshots`) and justifies each change in the
  commit message.

**Command:** part of `just test`; `just snapshots` lists pending
snapshots for review.

*Built, 2026-12-06:* insta 1.49.0 is a dev-dependency of
`kyubi-settings` (the four generated scope schemas, `tests/schema.rs`),
`kyubi-ui` (representative `formatted_body` samples through the HTML
parser and the sanitizer, under a light and a dark theme,
`rich_text_tests.rs`) and `kyubi-automation-proto` (the protocol's JSON
Schema with `PROTOCOL_VERSION`, `tests/it/main.rs`). Its `json` and
`yaml` features are on; `redactions` is off until a snapshot needs one,
because it brings pest and four crates with build scripts that
`deny.toml` would have to admit. `just test` runs the root workspace
through
`cargo insta test --test-runner nextest --check --unreferenced=reject`,
after `cargo metadata --locked`, since `cargo insta` takes no
`--locked`; without cargo-insta it runs nextest with `INSTA_UPDATE=no`
and reports the unreferenced-file check as skipped. CI installs
cargo-insta in the `test` job.

*Built, 2026-12-13 (M6 task 7C):* golden semantic snapshots of views, in
`kyubi-ui`'s `workspace/golden_tests.rs`: the regions of a new window,
the navigator and a timeline panel, each the `Debug` form of the
semantic snapshot of one account with a fixed `acct-id` and synthetic
rooms and messages, and no snapshot holds the accounts list, so none
needs a redaction. `kyubi-matrix`'s log-event list is an insta snapshot
too ([Log event names](#7-log-event-names)). Not snapshotted yet: the
keymap schema, which nothing generates until the user keymap loader
exists ([User keymap files](ui-and-keyboard.md#user-keymap-files)); the
other views (settings editor, account manager, space browser, thread
panel, log); and the log-event lists of `kyubi-net` and `kyubi-tor`
([TODO.md](../TODO.md), the test layers).

### 7. Log event names

**Proposed**, implementing [D22](architecture.md#decision-records)
(itself proposed) and the log design in
[privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor).
D22 lets an agent debug from the `kyubi logs` outline, which shows event
names and field names and types but no values. The outline is safe to
read only while every name is a written-out constant that carries no
data, so this layer holds kyubi's own events to that. The pattern is
den's, whose tests check that every logged event is a written-out
constant before its outline is trusted.

- **Names are declared once.** Each crate that logs declares its events
  in one `log_events` module: a constant per event, holding its name,
  its level and the names and JSON types of its fields. Call sites pass
  the constant through tracing's `name:` argument. tracing 0.1.44
  (2025-12-18, checked on crates.io 2026-11-29) accepts
  `name: $name:expr` on `event!` and the level macros and stores it in
  the callsite's `static` metadata (`src/macros.rs`, read 2026-11-29),
  so a `const` works and a value computed at run time does not compile
  there. The macro or table type that declares the constants, and the
  crate it lives in, are settled with the first logging code; the crate
  map names no shared logging crate.
- **The list is pinned.** A test per crate snapshots the declared list
  (name, level, field names and types) with insta
  ([Snapshot tests](#6-snapshot-tests)). Adding, renaming or removing an
  event, or changing a field's name or type, is then a snapshot diff
  that the commit justifies, under the same rule that agents never
  accept snapshots blindly. A test in `kyubi` takes the union of every
  crate's list and fails on a duplicate name, on a name outside the
  lowercase dotted form (`net.client_built`, `tor.helper_exited`), and
  on a field name from a short deny list (`token`, `password`, `body`,
  `display_name` and the like) drawn from the rust skill's
  [field rules](../.agents/skills/rust/references/logging.md#what-a-field-may-hold),
  because a field with such a name is meant to hold what no field may.
- **Every call site uses a declared name.** A capturing subscriber
  receives only the events a test emits, so it cannot see a call site
  the suite never reaches. A source walk therefore does den's check
  statically: it parses each crate's `src/` with `syn`, finds every
  tracing event macro, and fails unless the macro has a `name:` argument
  that is a path into that crate's `log_events` module. A string
  literal, a `format!` or a missing `name:` fails, and so does a field
  set at the call site that the declaration does not list.
  *Built 2026-12-23* for levels and fields too
  ([D770](architecture.md#decision-records)), over the source's text
  rather than with `syn`: `every_event_call_site_is_as_declared` in
  `crates/kyubi-matrix/tests/log_events.rs`. A declared event that
  nothing emits fails as well.
- **Declared fields match emitted fields.** The integration tests run
  with a capturing layer (`tracing::subscriber::with_default` on a
  current-thread runtime, as the rust skill's
  [logging reference](../.agents/skills/rust/references/logging.md#testing-logs)
  requires). Each captured kyubi event's field names and JSON types must
  equal its declaration. This catches a field whose type changed, for
  events the suite fires; the source walk covers the rest by name only.
- **The outline holds no values.** A fixture log file is written with
  seeded synthetic values in every field kind, including tagged
  identifiers from the redactor. `kyubi logs` on it must print every
  record's time, level, target, event name and field names and types,
  and none of the seeded values. `kyubi logs --show FIELD` must print
  the values of that field and no other. `kyubi-ctl logs`, which reads
  the automation endpoint's log ring buffer, gets the same two tests
  ([Subcommands](#subcommands)).
- **Bodies never reach a log.** The sentinel-body test of the rust
  skill's
  [privacy tests](../.agents/skills/rust/references/testing.md#privacy-tests)
  runs a unique message body through every timeline path at `trace`
  level and asserts that it appears in no record, redacted or not.

What this layer cannot see: events from matrix-sdk, GPUI and other
dependencies pass through kyubi's layer and redactor, but their names
are whatever the dependency gives them, so they are not pinned
([privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor)).
The redactor itself is a `kyubi-core` component, to be verified
([verification.md](verification.md#6-log-redactor)); its proof and the
rust skill's redactor-corpus test check it, not this layer.

*Built:* `kyubi-matrix` and `kyubi-net` declare their events in a
`log_events` module, and `tests/log_events.rs` in each checks the form
of every name and field; `kyubi-matrix`'s also runs the source walk
above over kyubi's crates. `kyubi-tor`'s helper names each event with an
`event = "helper.<name>"` field, which its `tests/log_events.rs` reads
from the sources. All three lists were pinned in hand-kept
`tests/golden/log-events.txt` files; since 2026-12-13 (M6 task 7C)
`kyubi-matrix`'s is an insta snapshot
(`tests/snapshots/it__log_events__*.snap`), one line per event as the
file had it. `kyubi-net`'s and `kyubi-tor`'s are still files: `tor/`'s
workspace has no insta ([TODO.md](../TODO.md), the test layers).

**Command:** part of `just test`.

### 8. Fuzzing

**Proposed**, following
[dependencies.md](dependencies.md#errors-tests-and-fuzzing). cargo-fuzz
0.13.2 (2026-06-09) with libfuzzer-sys 0.4.13 (2026-06-04), in a `fuzz/`
directory that is a third Cargo workspace on a pinned, dated nightly.

**Targets.** Every parser of untrusted input that is not verified code:

| Target | Input | Why |
|---|---|---|
| `formatted_body` HTML parsing | arbitrary bytes as `formatted_body` | The HTML parser in `kyubi-ui` is a library (EX-3); the sanitizer after it is a `kyubi-core` component to be verified ([verification.md](verification.md#16-rich-text-sanitizer), [ui-and-keyboard.md](ui-and-keyboard.md#rich-text-formatted_body-to-kyubis-span-model)). The target runs parse then sanitize and asserts no panic and a valid output |
| `composer_markdown`: the composer's draft | arbitrary bytes as a draft | A draft may be pasted from anywhere, and the parser (`comrak`, EX-3) runs on each change on the UI thread and at each send in the account's actor (D180). The target includes `kyubi-matrix`'s reader and runs a send and the colours: no panic, a draft without formatting goes out as typed, a formatted one is within its size limit and says in `body` that it hides something, and every coloured stretch is whole characters |
| Settings readers | arbitrary bytes as JSONC, YAML and TOML | Hand-edited files and synced account data are untrusted ([configuration.md](configuration.md)). The parsers are EX-5; the conversion of their documents into core layers is a verified-island candidate, and the target runs through it whether or not that island has verified |
| Keymap parser | arbitrary bytes as a keymap file | User-supplied, and a crash at startup locks the user out |
| `kyubi-socks` `feed` | arbitrary handshake bytes | The parser is a verified component (SX-1 to SX-8, [verification.md](verification.md#7-kyubi-socks)) once its ledger entry says so; fuzzing checks the exec code, the trusted base the proof rests on, and the boundary ([verification.md](verification.md#property-tests-in-the-shell)). `kyubi-socks` depends on `vstd` only, so `fuzz/` can depend on it by path |
| Helper stdout protocol | arbitrary lines from `kyubi-tor` | `kyubi-net` reads it; a confused supervisor could misreport Tor as up |
| `drawing`: a received SVG | arbitrary bytes as the file | resvg reads and draws whatever people send (D930), in the decoding process. It is known to panic, to run without end and to take all memory on files made for that, which is what the process and its two seconds are for, so `scripts/fuzz.sh` runs it in libFuzzer's fork mode and lets those pass. It fails for an error in memory that the address sanitizer reports, and for a drawing whose longer side is not the one asked for |
| `decoder_answer`: what the decoding process writes | three bytes that choose the question, then arbitrary bytes as the process's output | A crafted file may take that process over (D850), and then it writes whatever it likes to kyubi. The target asserts no panic, a permit only for the one report of a confined process, and that a picture that is accepted has the size it says, within the bound that was asked, that a drawing has exactly the side that was asked for, and that no file answers for a picture and no picture for a theme's font (D1005) |
| `player_answers`: what the playing process writes | two bytes for the room for pictures, then arbitrary bytes as the process's output, with one before each answer that chooses the next question | The same for the process that plays a video or a sound (D851), which answers for as long as the file is open. The target reads as `kyubi-player` does and asks the core about each message. It asserts no panic, that a picture fits the room with every pixel written, that a sound holds only what a speaker takes, and that nothing is asked once an answer was wrong |
| `still_items`: what a HEIC or AVIF file says of its pictures | arbitrary bytes as the file | `kyubi-player` reads it in the confined process before FFmpeg does (D856), and writes the file that FFmpeg gets. The target asserts no panic, and that the new file, read again, says the same and is written the same, byte for byte |
| `session_file`: saved layouts in `session/windows.enc` | arbitrary bytes as the file's plaintext | Read at startup (D110). The layouts a profile keeps under a name (D480) are in it too, and go through the same loader. The target includes `kyubi-ui`'s parser and converter, then runs the core's `restore_session_within` on what it makes. It asserts no panic; that a parsed file is written and read back unchanged, the fields it does not read and the windows after the first kept (their values compared by key, since a float may move in its last bit); and that the loaded workspace describes itself, goes back to the file form, and is written as a file that parses to that form. A window's saved geometry (D121) is written back unchanged and placed by `window_place::place` among two synthetic displays, which must keep it on a display that shows its bar or move it within the main display, no larger |
| Attachment processing | arbitrary bytes as a file the user picks | `kyubi-media`'s sniff, metadata parsers (EXIF, image parts, audio tags, PDF, ZIP), strip and decode run on files that may come from anyone; what they report is what the core's permit reads ([verification.md](verification.md#17-attachment-decisions)) |

The SOCKS bridge glue around `feed` in `kyubi-tor` is not a `fuzz/`
target. `kyubi-tor` is a binary that depends on arti, and a fuzz
workspace that held it beside the `kyubi-ui` and `kyubi-settings`
targets would also pull in matrix-sdk, whose patched SQLite cannot serve
arti too ([D761](architecture.md#decision-records)). Fuzzing the bridge
needs a library target in `kyubi-tor` and a separate `tor/fuzz/`
workspace; until then the bridge is covered by its recorded-handshake
tests. The step between `kyubi-socks` and arti is D18's SOCKS-handshake
island candidate ([verification.md](verification.md#verified-islands));
those tests cover what its ledger entry leaves unverified.

Corpora are seeded from recorded fixtures (handshakes from reqwest's
SOCKS5 client, real-shaped settings files, Matrix spec examples) with
synthetic content only.

**Windows status: answered 2026-12-06 by a run
([Q94](open-questions.md#settled-by-a-test-or-prototype)): libFuzzer
runs on Windows with the MSVC AddressSanitizer runtime on `PATH`.**
cargo-fuzz's
[README](https://github.com/rust-fuzz/cargo-fuzz/blob/main/README.md)
says libFuzzer works "only on Unix-like operating systems (not
Windows)". The Rust Fuzz Book's
[Fuzzing on Windows](https://rust-fuzz.github.io/book/cargo-fuzz/windows.html)
chapter and its
[setup page](https://rust-fuzz.github.io/book/cargo-fuzz/windows/setup.html)
document a setup through the MSVC "C++ AddressSanitizer" component and
the ASan DLL directory on `PATH` (all read 2026-11-28). On 2026-12-06
cargo-fuzz 0.13.2 on `rustc 1.102.0-nightly (2026-12-04)` built every
target with its default address sanitizer, and the targets ran once
`clang_rt.asan_dynamic-x86_64.dll` from the Visual Studio 2022 Build
Tools' `bin/Hostx64/x64/` was on `PATH`; without it they stopped with
`STATUS_DLL_NOT_FOUND`. The Build Tools had the DLL already, so nothing
was installed. The owner approved the nightly toolchain and cargo-fuzz
on 2026-12-06 ([AGENTS.md](../AGENTS.md#the-toolchain)).

**Command:** `just fuzz <target> [seconds]`; CI runs each target for a
short smoke time on every pull request that touches a parser, and longer
nightly.

*Built, 2026-12-06:* `fuzz/` is the third workspace, with three targets:
`matrix_uri` (`kyubi_core::ids::MatrixUri`'s `parse`, `parse_matrix_to`
and `parse_link`), `formatted_body` (`kyubi-ui`'s `html::tokens`, whose
source file the target includes so that GPUI stays out of the build,
then `rich_text::sanitize` under a normal and a high-contrast theme,
asserting balanced tokens and HS-5's bounds) and `socks_feed`
(`Handshake::feed` driven as the helper's bridge drives it, asserting
SX-8's ten feeds and 1,032 bytes and that no handshake connects without
the registered credentials). Seeds are in `fuzz/seeds/<target>/`: spec
example URIs, synthetic HTML, and the four handshakes reqwest recorded
(`tor/kyubi-tor/tests/reqwest-socks5.txt`). What runs find goes to
`fuzz/corpus/` and crashes to `fuzz/artifacts/`, both ignored by git.
`just fuzz [<target>|all] [seconds]` (`scripts/fuzz.sh`) runs them; on
Windows it puts the MSVC AddressSanitizer runtime's directory on `PATH`
first. The first run, 60 seconds each on Windows on 2026-12-06, found
nothing: 2,096 runs of `formatted_body` (33 a second, 415 corpus
entries), 15,771 of `matrix_uri` and 17,131 of `socks_feed`, on a
machine other builds were loading. Fuzzing is not part of `just ci`: it
needs the nightly toolchain and a sanitizer build of its own, about five
minutes cold for these three targets, so it runs from `just fuzz` and
from `.github/workflows/fuzz.yml` (Linux, a dated nightly, 60 seconds
per target on a push or pull request that touches a fuzzed parser, 15
minutes nightly).

*Built, 2026-12-12 (M6 task 1C):* five more targets.

- `settings_jsonc`, `settings_yaml` and `settings_toml` run one scope
  file's bytes through the store's reading pipeline
  (`fuzz_targets/shared/settings.rs`): `store::parse` in the format,
  then `read::read` as each of the four kinds of scope file against its
  compiled schema, then `convert::to_core` and `convert::conditions` on
  every value the reader keeps. They assert that every span the parser
  and the reader give lies within the text on character boundaries, and
  that every kept value is a known setting the core can take. The
  registry is `kyubi-settings`' own groups; module groups are not linked
  in, so their keys read as unknown.
- `helper_stdout` splits the input into lines as tokio's `Lines` does,
  parses each with `kyubi-net`'s own reader
  (`crates/kyubi-net/src/tor/line.rs`, which the supervisor uses and the
  target includes by path, so reqwest and tokio stay out), feeds the
  event each line maps to into the verified `restart_step`, and ends
  with the instance's exit. It asserts that the gates open only after a
  `listening` line and then a ready `bootstrap` line, on the port that
  `listening` line named, that the exit closes them, and that a
  bootstrap percentage is at most 100. The reader is in `kyubi-net`, in
  the root workspace, so the target is in `fuzz/` and needs no
  `tor/fuzz/` workspace; the helper's reading of its stdin, which only
  kyubi writes, has no target.
- `attachment` runs `kyubi-media`'s processing step (`process`) under
  original quality and without it, with stripping on: the sniff, the
  metadata parsers, the core's action, then the strip and re-parse or
  the decode under kyubi's limits. It asserts that a stripped image
  still sniffs as its type. Its first run found that an MP3 with bytes
  between its ID3 tag and its first frame no longer sniffs as MP3 once
  stripped ([Q255](open-questions.md#for-the-user)), so audio is left
  out of that assertion until Q255 is answered.

Seeds: synthetic settings files in each format, made-up helper sessions,
and eleven of `kyubi-media`'s corpus files (made-up metadata,
[verification.md](verification.md#17-attachment-decisions)).
`fuzz/Cargo.lock` now holds the root lockfile's version of every crate
both workspaces lock
([dependencies.md](dependencies.md#errors-tests-and-fuzzing)); the graph
holds no GPUI, matrix-sdk, ruma, tokio, reqwest or SQLite crate
(`cargo tree`, 2026-12-12). The first runs, 60 seconds each on Windows
on 2026-12-12 with the 2026-12-04 nightly, on a machine other builds
were loading: `helper_stdout` 43,607 runs, `settings_jsonc` 16,141,
`settings_toml` 13,349, `settings_yaml` 3,928 (the slowest, about 65 a
second), and `attachment` 2,600 after the change above, none failing;
the first three targets ran 20 seconds each on the new lockfile, none
failing; and a later 10-minute run of `attachment` made 18,014 runs,
none failing. The cold sanitizer build of all eight targets took 26
minutes on that machine and left 1.1 GB in `fuzz/target/`.

On Windows a target that panics ends through Rust's abort, a fail-fast
(`0xc0000409`) that libFuzzer's crash handler does not see, so the input
is not written to `fuzz/artifacts/`, and `fuzz.yml` keeps no crash input
either ([TODO.md](../TODO.md), "Keep the input of a fuzz crash"). The
keymap parser has no target yet ([TODO.md](../TODO.md), the test
layers). `scripts/fuzz.sh` sets `RUSTUP_AUTO_INSTALL=0`: rustup 1.29.3
installs a missing toolchain named with `+` on the first command that
names it, so on 2026-12-12 the script's own check began downloading a
nightly instead of reporting `SKIPPED`.

*Built, 2026-12-21 (D180):* `composer_markdown`, which includes
`kyubi-matrix`'s `markdown.rs` by path so that matrix-sdk stays out, and
runs one draft through `render`, as a send does, and `marks`, as the
composer's colours do. Seeds are drafts of each form the reader takes.
The property tests beside the module (`markdown/tests.rs`) judge more,
since they know which words they hid.

### 9. Bounded model checking with Kani

**Decided** (D105, D109): Kani runs as a Linux CI job, nightly and on
demand, and agents add harnesses where the criteria below fit. Built
2026-12-18. kani-verifier 0.68.0 (2026-09-16, MIT OR Apache-2.0;
[crates.io](https://crates.io/api/v1/crates/kani-verifier), read
2026-12-18); its toolchain and install are in
[dependencies.md](dependencies.md#development-tools).

Kani checks every input up to a bound for panics, overflow and failed
assertions. A passing Kani harness is "model-checked up to a bound", not
"verified", which the glossary reserves for Verus. Kani never replaces a
Verus attempt: under [D18](architecture.md#decision-records), code that
Verus might prove is attempted there first, and Kani is for what is
left.

**When a harness makes sense** (D109). Shell code gets a harness when
all of these hold:

- it is outside `kyubi-core` and the verified islands: code under one of
  the exception classes EX-1 to EX-5
  ([verification.md](verification.md#exception-classes)), or input
  conversion at the boundary;
- it does arithmetic, indexing, slicing, a hand-written parse, a numeric
  cast or conversion, or holds `unsafe`, on input it does not control;
- its inputs fit a small bound: integers and floats of any value, byte
  arrays of a few dozen bytes, a handful of enum or bool fields;
- it reaches no async code, I/O, FFI, inline assembly, GPUI, hashing
  with a random state or heavy formatting.

Code that decides over plain data is not a harness's place: it moves
into the core (D15), and a harness is never the reason it stays out. A
wide input (a whole file, a long string, a collection of many entries)
is a property test's or the fuzzer's; a harness can still check the same
code on the inputs that fit the bound. Library code (img-parts, serde,
url) is not checked: the harness covers kyubi's code around it.

**What each harness states.** At least that the code never panics on any
input up to the bound, which every harness gets from Kani's automatic
checks. Better, a property in the code's own terms: a parse covers its
input in order, a conversion reads back, a clamp stays in range. Each
harness's doc comment says what it states and its bound.

**Built** (2026-12-18). Harnesses live beside the code in a
`#[cfg(kani)] mod model_check`, so ordinary builds never see them; the
workspace's `check-cfg` declares `cfg(kani)`. `scripts/kani.sh` lists
the crates that hold harnesses.

| Crate | Code (class) | Harnesses: what each states | Bound |
|---|---|---|---|
| `kyubi-media` | `sniff` (EX-5) | `sniffing_{3,12,20}_bytes_answers`: no panic; the stem is the one the type gives | inputs of 3, 12 and 20 bytes |
| `kyubi-media` | the JPEG part walk (EX-5) | `a_part_of_a_jpeg_follows_fill_bytes_alone`: one step of the walk (`jpeg_part`), from anywhere: no panic; the part is not empty, in bounds, and has only fill bytes before it. `a_jpeg_of_4_bytes_lists_every_byte_but_fill`, the steps together: the head first, then parts in order, the last ending the file | every place in files of 12 bytes; files of 4 bytes |
| `kyubi-media` | the GIF block walk (EX-5) | `a_gif_of_{14,17}_bytes_lists_every_byte`: as for JPEG, with no gap at all; no more images than parts | files of 14 and 17 bytes |
| `kyubi-media` | the chunks of a WebP animation frame (EX-5), `frame_chunk_spans` | `a_frame_of_{12,24,40}_bytes_reads_as_whole_chunks`: chunks follow the 16-byte header without a gap, each at least 8 bytes and of even length, the last ending the data | frames of 12, 24 and 40 bytes |
| `kyubi-media` | `webp_claims_fit`: the walk that finds a WebP profile or EXIF block longer than its file (EX-5, B688) | `a_webp_of_{20,32}_bytes_holds_what_it_claims`: no panic; such a block is found as the first chunk, and as the second after an empty one | files of 20 and 32 bytes |
| `kyubi-media` | `exif_block`: the search for a picture's EXIF block and the walk that bounds it (EX-5, B580) | `a_box_of_20_bytes_is_cut_whole`: no panic; a box's header, of 8 or 16 bytes, its body and what follows it are all the bytes there are; `an_entry_points_without_a_panic`: no panic for any type, count and offset | 20 bytes; an entry in a block of 16 bytes |
| `kyubi-media` | the avatar's `fit` (pixel sizes) | `fitting_never_panics`; `fitting_shrinks_up_to_{64,255}`: never enlarges a side or leaves one at zero, the shorter side at most `side`, the longer at most eight times that | every `u32` for the first; sides and sizes up to 64 and 255 for the others |
| `kyubi-net` | the helper's bootstrap `percent` (EX-5) | `every_fraction_is_a_percentage`: at most 100; 0 for NaN and nothing done, 100 for done | every `f32` |
| `kyubi-settings` | number conversion to and from the core's `Value` | `every_i64_converts_and_back` (each direction alone), `a_larger_integer_is_refused`, `a_fraction_is_refused` | every `i64`, `u64` and finite `f64` |
| `kyubi-ui`, built by Kani in `kyubi-media` | `workspace::window_place::place`, where a saved window opens (EX-1 geometry, D121) | `one_display_places_within_it`, `two_displays_place_within_one`: no overflow; `None` only for no display or a size below the grab; a kept window is unchanged and its display shows the grab of its bar; a moved one lies within the main display and is no larger than it or than it was | every `i32` place, `u32` size, main and named display and grab, with one and two displays |
| `kyubi-ui`, built by Kani in `kyubi-media` | `device_px`: the device pixels a picture covers and a thumbnail's drawn size (EX-1 geometry, D143) | `a_span_never_panics`, `a_thumbnail_size_never_panics`: no panic and no NaN computed, and nothing more | every `f32` start and length within a million and scale up to 100; every `u32` side and `f32` bound |
| `kyubi-ui`, built by Kani in `kyubi-media` | `workspace::view_place`: where the media viewer draws its image (EX-1 geometry, D301) | `a_moved_image_leaves_no_gap`: an image the stage holds stays in its middle, and a larger one never moves further than its edge, whatever the offset; `a_place_never_panics`: whether a point is on the image, nothing more | every `f32` offset; lengths up to a million |
| `kyubi-ui`, built by Kani in `kyubi-media` | `workspace::network_map::sim`: the map's camera and curves (EX-1 geometry, D1070) | `camera_zoom_stays_clamped_and_finite`: after any zoom about any point the zoom is within its bounds and the camera's place finite; `quad_arc_control_is_finite_and_panic_free`, `eval_quad_bezier_stays_finite`: no panic, and a finite point | every `f32`, NaN and infinity too |

Condition names to and from `CondSet` are checked by an exhaustive unit
test of all 128 sets (`every_condition_set_reads_back` in
`kyubi-settings/tests/convert.rs`), not by Kani: the round trip through
heap strings grew past half a million steps and lost its runner.

Not covered by Kani, and why:

- `strip` itself: its WebP arm clones img-parts' recursive RIFF chunks,
  and copying the kept parts made even a 4-byte JPEG check lose its
  runner. The walks it rests on are checked above, and the `attachment`
  fuzz target runs `strip` on whole files.
- `frame_chunks`' wrapping of each span in `Bytes`, whose reference
  counting Kani did not finish; the spans are checked.
- What `kyubi-ui`'s `device_px` answers (D143): a harness holding a
  thumbnail within its bound ran into the job's 150-minute limit on
  2026-12-21, on a division of two symbolic `f32`s. Unit tests state the
  properties instead: `every_thumbnail_fits_its_bound` over every
  picture up to 4096 pixels a side at the 240-pixel bound, and
  `every_span_is_within_a_pixel_of_its_length` over a grid of places,
  lengths and nine scale factors.
- GIFs of 18 bytes and more, and any GIF holding an image (26 bytes at
  least): the 18-byte check lost its runner while solving.
- The divider drag's pixel rounding and other EX-1 geometry in
  `kyubi-ui`, and `kyubi-feature-polls`' share of the voters, take GPUI
  types; `kyubi-ctl`'s ref parsing builds its platform accessibility
  stack. Kani cannot build a crate that builds GPUI: tried on 2026-12-20
  with `kyubi-ui`, Kani 0.68.0's nightly rejects `backtrace` 0.3.77,
  which GPUI pulls in (E0659, an ambiguous `unreachable!`). Code split
  out over plain numbers, in a file that uses no other crate, is checked
  from a crate Kani builds instead: `window_place` (D121) is included
  into `kyubi-media` under `cfg(kani)` through `#[path]`, as the fuzz
  targets include files. The others are worth a harness once their
  arithmetic is split out so.
- `kyubi-ui`'s `workspace::id_words`, the words a text holding
  identifiers wraps between (EX-2, D130): split out as above, its
  harness over texts of up to five characters of eight in a `String`
  lost its runner after an hour on 2026-12-21, and one of up to four
  characters of six ran 45 minutes without a verdict. A unit test,
  `id_words::tests::words_cover_the_text_and_never_cut_an_identifier`,
  states the same property over every text of up to five characters of
  the eight and every placement of one identifier, about 754,000 cases,
  as `every_condition_set_reads_back` does for `CondSet`.
- The network map's tree of nodes. On its first form, a quadtree that
  nodes were put into one by one, two nodes in one place ran 44 minutes
  without a verdict at the app's depth of 20, and 8 at a depth of 2
  (2026-12-30). Since D1280 the tree is cut from a sorted list and goes
  16 levels deep by construction. Unit tests in
  `workspace/network_map/layout.rs` state that each node is in one leaf
  (`leaves_hold_each_node_once`) and that no place becomes infinite or
  not a number (`places_stay_finite`).

**How it runs.** `just kani [<crate>|all] [<harness>]` runs
`scripts/kani.sh`, which runs
`cargo kani -p <crate> --output-format terse` per crate, or with
`--harness <path> --exact` for one harness, and prints `RAN` or
`FAILED`; where Kani is not installed (the development machine) it
prints `SKIPPED`. `.github/workflows/kani.yml` installs kani-verifier
0.68.0 on `ubuntu-26.04`, outside the tree so that `rust-toolchain.toml`
does not build the launcher, runs `cargo kani setup`, then `just kani`:
nightly at 03:17 UTC and on `workflow_dispatch` with an optional crate
and harness. No push or pull request starts it, so no landing waits for
it; `just attention` reports a failed nightly on master. `cargo kani`
builds with Kani's pinned nightly, not 1.100.0
([dependencies.md](dependencies.md#development-tools)).

**Results** (2026-12-18 and 19). No harness found a bug. Every harness
above passed alone (temporary trial runs 50413457337, 50418075626,
50419978863 and 50423750258 on the Kani branch): each job, install and
build included, took under five minutes, except sniffing 20 bytes at 17
minutes. The whole suite passed in one job, as `kani.yml` runs it, in 21
min 38 s (run 50423750258); sniffing 20 bytes took 12 minutes of that,
the GIF of 14 bytes 3 and the JPEG of 8 bytes 2.4, and every other
harness under 25 seconds. Getting there took six trials (recorded in
[check-ledger.md](check-ledger.md)), and taught what a harness here must
avoid:

- an input of symbolic length when the code pushes to a `Vec` in a loop:
  fixed-length arrays, one harness per length, finish;
- recursive drop glue and clones (serde_json's `Value`, the settings
  `Value`, img-parts' RIFF chunks), which Kani unrolls to the bound
  whatever the value: call plain-slice code, or hold the value in
  `ManuallyDrop` and drop by hand what owns heap memory, since Kani
  checks for leaks;
- `Bytes` and heap strings;
- an unwind bound looser than the input allows, which multiplies through
  nested loops: the 17-byte GIF lost its runner at 19 and passed in
  under two minutes at 7;
- loops within a loop that fills a list: whether the walk over an 8-byte
  JPEG finished turned on what else the workspace builds. It took 2.4
  minutes on 2026-12-18, and on 2026-12-29 it lost its runner after two
  hours, with the walk unchanged. A tighter bound and other solvers
  helped on one try and not on the next. One step of the walk, from
  anywhere, takes 8 seconds and shows more;
- 64-bit products of a symbolic quotient: `fit`'s size properties did
  not finish for sides up to 4096 with CaDiCaL or Kissat.

A harness that loses its runner shows only "The operation was canceled"
or "The runner has received a shutdown signal", with Kani's last line a
solver runtime: read it as out of memory.

**Command:** `just kani`.

### 10. Fault injection

**Proposed.** The fail-closed rules in
[privacy-and-security.md](privacy-and-security.md#fail-closed-rules) and
D6 are claims about failure, so they are tested by causing failures.

| Fault | How it is injected | Asserted |
|---|---|---|
| Tor helper killed mid-request | The test kills the `kyubi-tor` child (or the fake SOCKS server) while a sync and a send are in flight | Requests fail; nothing goes direct (the leak harness sees no connection); the account shows "waiting for Tor"; the send queue keeps the message; after the supervisor restarts the helper, sync resumes and the message is sent once. Built for a cut network without Tor (2026-12-22, `kyubi-e2e`'s `outage` module, D320); not yet with a killed helper |
| Helper exits with an obsolete-consensus `exit(1)` | A fake helper binary that exits with code 1 after printing `ready` | Same as above; the window stays up (D5) |
| Helper stalls (no `ready`) | A fake helper that never reports `ready` | The connect gate stays closed; no request is attempted |
| SOCKS server drops the connection after N bytes, or stalls | A fault plan in the fake SOCKS server | Timeouts fire as configured ([Q41](open-questions.md#settled-by-a-test-or-prototype)); no retry outside the proxy |
| Homeserver errors | `MatrixMockServer` mocks with `error500`, `respond_with` a 429 with `Retry-After`, a 401 `M_UNKNOWN_TOKEN` | Back-off, soft logout and the "signed out on the server" state behave as [accounts-and-crypto.md](accounts-and-crypto.md#token-refresh-and-server-side-sign-out) designs |
| Slow server | wiremock response delays on sync and send | The UI stays responsive; `kyubi-ctl wait idle` still converges |
| Keyring unavailable | The fake keyring store returns errors | The passphrase fallback is offered; no secret is written in plain text |
| Crash during a settings write | The adapter's atomic write is interrupted between temporary file and rename | The old file is intact; no half-written file is read |
| A history share's upload fails (M5) | `kyubi_e2e_peer::relay::Relay`, a loopback HTTP/1.1 relay in front of the harness homeserver, answers media uploads with `413 M_TOO_LARGE` while armed | The invite is not sent; the failure waits for retry or invite without history (Q70; [E2EE scenarios](#e2ee-scenarios)) |
| A lost network (D107, bug B2) | The same relay, cut: it closes every connection it relays and each new one once accepted, then relays again when restored (`Relay::cut`) | The account shows `Offline`, its restarts fail without leaving it, and it syncs again in the same actor once the network is back; a wake brings it back before its delay, and so does a resume or a network change passed through `wake_all`, the conversion the app calls (D111; the app's own task and the platform's callbacks are not in the test) (`kyubi-e2e`'s `tests/outage.rs`, 2026-12-18 and 2026-12-19) |
| One of the two syncs comes late (D394, bug B451) | The same relay: `fail_holding` with `Fault::LateOnce` holds the answer to one request, named by path and by what its body holds, until `relay_all`; `count` says how often a request was made | `e2ee::a_ready_that_comes_before_its_key_is_read_again` |

The fake helper and the fault plan live in test support code. Kyubi
itself gets no fault-injection hooks in release builds. Dev builds may
expose a few through the automation endpoint
([Subcommands](#subcommands)), as Zed's `remote_debug` actions do.

**Command:** the in-process cases run in `just test`; the helper and
server cases also run in `just e2e`.

### 11. The network-leak harness

**Proposed**, implementing D6 and checking
[D16](architecture.md#decision-records) and
[D20](architecture.md#decision-records). It shows by measurement that a
`tor` or `tor-external` account makes no connection and no DNS lookup
outside the SOCKS path, and that no client takes a proxy from the
environment. It becomes the check that every row of the egress inventory
in [privacy-and-security.md](privacy-and-security.md#the-inventory)
routes the way the inventory says. A measurement is a test, not a proof:
the routing decision is to be proved in `kyubi-core::egress`
([verification.md](verification.md#the-egress-route)), and this harness
checks that the shell and its dependencies carry it out.

**In-process, every platform, every pull request.**

- **A fake SOCKS5 recorder** (a small tokio server in test support, or
  built on fast-socks5 1.0.0 (2026-01-20, checked on crates.io
  2026-11-29), a candidate in
  [dependencies.md](dependencies.md#dev-only-crates-automation-and-end-to-end-tests))
  records every CONNECT: address type, host, port, and the SOCKS
  username that selects the slot. It forwards only the synthetic host
  `hs.test` to the real backend (`MatrixMockServer` or the local
  homeserver) and refuses everything else with reply `0x02`, recording
  the attempt.
- **The homeserver URL is `http://hs.test`.** The name never resolves,
  so a direct connection cannot quietly succeed. kyubi refuses an
  `http://` homeserver that is not `.onion`, so this URL is admitted
  only through the harness allowlist
  ([Harness homeservers and the `https` rule](#harness-homeservers-and-the-https-rule)).
- **Network policies under test.** `tor-external` points at the
  recorder. The `tor` policy runs with the fake helper binary of
  [Fault injection](#10-fault-injection), which reports `ready` with the
  recorder's port, so no leak run ever starts the real `kyubi-tor` and
  arti never contacts the Tor network.
- **A plain TCP listener** stands in for a direct destination and must
  see no connection.
- **A panicking DNS resolver** is installed on Tor clients in tests, to
  catch local resolution.
- **Hostile environment** ([D20](architecture.md#decision-records)). The
  tests also run with `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and
  `NO_PROXY` set to values that would reroute traffic, pointing at a
  second listener that must see no connection. They run for every
  policy, not only Tor: a `direct` client must ignore them because it
  calls `no_proxy()`, and a `proxy` client must use only the proxy the
  account names. A running `tor-external` account is also started with
  `TOR_SOCKS_HOST` and `TOR_SOCKS_PORT` pointing at that listener, which
  may pre-fill onboarding but must not change the account's route. The
  variables are set on a child process with `Command::env`, never with
  `std::env::set_var`, as the rust skill's
  [privacy tests](../.agents/skills/rust/references/testing.md#privacy-tests)
  require.
- **Assertions:** every CONNECT uses the domain address type (showing
  `socks5h`), every target is on the allowlist, the plain listener, the
  environment's listener and the resolver saw nothing, and after the
  SOCKS server stops, requests fail and the plain listener still sees
  nothing. Two accounts never present the same SOCKS username
  ([D6](architecture.md#decision-records)), and an onboarding attempt
  uses a username no account uses (the throwaway slot of the egress
  decision's onboarding stage, [D16](architecture.md#decision-records)).
  This is the `tor_policy_never_connects_directly` test of
  [privacy-and-security.md](privacy-and-security.md#fail-closed-rules),
  extended from `kyubi-net` to the whole account actor through kyubi's
  real client constructor.

**Whole process, OS-level (opt-in, elevated).** The in-process tests
cannot see a socket opened by a dependency that bypasses reqwest. The
OS-level tier watches the whole `kyubi` process:

- **Linux (sudo).** A network namespace (`ip netns add`) with only `lo`
  and a `dummy0` default route. kyubi and the fake SOCKS server run
  inside; the SOCKS server reaches the backend through a Unix socket
  bridged from the host with `socat`. `tcpdump -i dummy0` must capture
  nothing, DNS included. `strace -f -e trace=%network` must show every
  `connect()` going to the SOCKS port or to an allowlisted `AF_UNIX`
  path (D-Bus, the display server, the automation socket). Rootless
  namespaces are not used, because Ubuntu 24.04 runners restrict
  unprivileged user namespaces (search snippet only).
- **Windows (admin).** Enable Filtering Platform connection auditing
  with `auditpol`, run kyubi, and assert from Security events 5156 and
  5157 that the only destination for `kyubi.exe` is `127.0.0.1:<socks>`
  (event fields from a search snippet only). Add an outbound block rule
  for the binary on all non-loopback addresses as defence in depth. DNS
  on Windows is attributed to the Dnscache service rather than to kyubi,
  so the panicking resolver remains the DNS check (inferred). The tier
  restores the audit policy afterwards. Because it changes machine-wide
  policy, it runs only in CI or with the user's go-ahead on a
  development machine. GitHub's Windows runners allow both changes, and
  event 5156 records loopback connections; Windows Firewall does not
  filter loopback, so a block rule only ever covers non-loopback
  addresses ([Q90](open-questions.md#settled-by-a-test-or-prototype),
  answered by a runner probe on 2026-12-02).

**Which build the leak tier runs.** Two runs, both against the local
homeserver through the fake SOCKS server:

1. A dev build **without** the automation feature, started on a
   pre-seeded isolated data root, which logs in, syncs and idles. This
   is the configuration closest to a release. It runs without a
   keyboard, so its credentials come from the fixture credential store
   in the isolated root, never from the keyring or a passphrase prompt
   (CI has no Secret Service); the store's design is in
   [Gating: dev builds only](#gating-dev-builds-only). The run depends
   on the data-root override of [D26](architecture.md#decision-records)
   (Q83, answered).
2. A dev build **with** the automation feature, driven by `kyubi-ctl`
   through the automation endpoint on its local socket (named pipe or
   Unix socket, never TCP) to exercise sending, media, pagination and
   every inventoried path. It uses the same fixture credential store.
   The endpoint's socket path is on the allowlist; the optional TCP
   transport is compiled out of leak-tier builds, which never enable its
   `automation-tcp` feature.

*Built, 2026-12-01 (M4), the in-process tier.* `just leak-test` runs
`crates/kyubi-e2e/tests/leak.rs` through `e2e/harness/leak.sh`, and
`just e2e` runs the same script as its `leak` tier. Each test starts
`kyubi-leak-probe` (a `kyubi-e2e` binary built with `kyubi-net`'s
`leak-harness` feature) as a child process, with `ALL_PROXY`,
`HTTPS_PROXY`, `HTTP_PROXY` (both cases), `NO_PROXY` naming the harness
hosts, and `TOR_SOCKS_HOST`/`TOR_SOCKS_PORT` set through `Command::env`.
The probe runs kyubi's real path for each account: `login_password` (the
onboarding client on the throwaway slot, then the account's client), the
account actor for a few seconds of sync, and a media upload. The sensors
are the fake SOCKS5 recorder (`kyubi_e2e_peer::leak::Recorder`, written
for the harness instead of fast-socks5, which is not used), a plain
listener and an environment-proxy listener (`Sentinel`, on `127.0.0.1`
and `[::1]`), and the tripwire resolver, which the `leak-harness`
feature installs on Tor clients and which records a trip and panics.
Only `kyubi-e2e` enables that feature:
`cargo tree -p kyubi -e features`, with and without
`--features automation`, shows no `leak-harness` (2026-12-01). That an
environment proxy would intercept the `direct` run's loopback homeserver
rests on reading hyper-util 0.1.21's matcher, which exempts only
`NO_PROXY` hosts; it is not tested. The `tor` run starts
`kyubi-fake-tor` through `kyubi-net`'s real supervisor (since
2026-12-01, with the supervisor): the probe starts
`kyubi_net::tor::Supervisor` with the fake helper as its binary (the
`helper-override` feature, D45), and the fake prints the helper
protocol's `listening` event with the recorder's port, a ready
`bootstrap` event once `configure` arrives, and exits on EOF. Each
account takes a lease, so its slots are registered with the fake helper
and its client sits behind its connect gate, as a real `tor` account's
does. One function, `verdict`, judges every run. The runs are: `direct`
under the hostile environment, two `tor-external` accounts, a `tor`
account with the fake helper, every URL shape through a Tor client (the
plain listener by IPv4 and IPv6 literal, a `.onion` name, `https` on a
non-default port, and a redirect from the allowlisted `redirect.test` to
the plain listener, whose hop the verdict requires at the proxy), a
fresh account with the SOCKS server stopped, which must fail its login,
and the same `tor-external` run with one deliberately injected direct
request, which must FAIL.

*Built, 2026-12-14 (M6, T6), the downgrade run and the OS-level tier.*

- **The downgrade run**
  (`an_https_to_http_redirect_is_refused_under_the_hostile_environment`,
  Linux only). `scripts/leak-tls-front.py` makes a throwaway CA and a
  certificate for `127.0.0.1` with `openssl`, listens for `https` on
  loopback, and answers every request with a `302` to the plain listener
  over `http`. A `direct` account logs in to it under the hostile
  environment. Its client has the core's revocation permit (EG-9), so it
  uses the platform verifier. On Linux that verifier reads
  `SSL_CERT_FILE` (rustls-native-certs 0.8.5, `CertPaths`), which the
  harness sets on the child to the throwaway CA. The verdict requires
  four things: the front answered at least one request, no login
  completed, a login error's chain holds the core's refused hop
  (`kyubi_net::HopRefused` with `downgrade`, EG-16), and neither
  listener saw anything. Two halves stay open, for a reason the harness
  cannot remove without a test hook in `kyubi-net`'s constructor (D19
  did not take the test-CA design). A Tor client verifies against the
  bundled roots alone, so no Tor run can complete the handshake.
  Windows's platform verifier reads the system store, not
  `SSL_CERT_FILE`.
- **The OS-level tier.** It runs the same runs with `KYUBI_LEAK_OS=1`,
  and leak.rs then adds an OS sensor around the probe's whole process.
  Every connection the sensor records must go to the one loopback
  address the run allows: the recorder for Tor runs, the mock server for
  `direct`, the front for the downgrade run. An `AF_UNIX` connection
  fails the run, and so does an empty record. Two canaries, ignored
  outside the tier, must each FAIL that verdict: a connection to
  TEST-NET-1 (`192.0.2.10:80`), and a system lookup of
  `kyubi-leak-canary.invalid` (Linux only).
  - **Linux** (`e2e/harness/leak-os.sh`, as root or through `sudo -n`).
    A network namespace has only `lo` and a `dummy0` interface that
    carries the IPv4 and IPv6 default routes. Its `resolv.conf`
    (`/etc/netns/<ns>/resolv.conf`) names `192.0.2.53`, reached through
    `dummy0`. The tests run inside as the invoking user, each probe
    under `strace -f` (`connect`, `sendto`, `sendmsg`, `sendmmsg`). The
    leak tier and the canaries share the namespace: the backend is the
    in-process mock server, so the `socat` bridge to a host homeserver
    described above is not needed. `tcpdump` on `dummy0` must capture
    nothing during the leak tier, the kernel's own IPv6 multicast
    housekeeping aside. It must capture the canary's packets.
  - **Windows** (`e2e/harness/leak-os-windows.ps1`, elevated). Auditing
    of the "Filtering Platform Connection" subcategory is turned on, and
    an outbound block rule is added for the probe binary. After each
    probe exits, leak.rs reads the outbound 5156 and 5157 events for its
    process (`wevtutil`). The external canary runs only while every
    firewall profile is on, so the rule keeps it on the machine. The
    script restores the subcategory's previous setting and removes the
    rule afterwards.

CI runs the tier in the trial jobs `leak-os-linux` and
`leak-os-windows`, which `gate` does not need yet. Their first run
(49186311671, 2026-12-14) passed on both systems: every clean run
passed, the injected run and every canary failed the verdict, and
tcpdump captured nothing during the clean runs (TODO.md has the detail).
Not built: the `proxy` policy, whose route is not wired, and the two
whole-process runs above, which need a seeded data root with a
`tor-external` account pointed at a recorder, a display inside the
namespace, and allowlisted `AF_UNIX` paths for the display server and
D-Bus (TODO.md, "The network-leak harness beyond its in-process tier").

**Command:** `just leak-test` runs the in-process tier;
`just leak-test --os` adds the OS-level tier and prints
`SKIPPED tier=leak-os reason=not-elevated` when it lacks rights. The
tier changes system state while it runs, so it runs in CI, or on a
development machine only with the owner's go-ahead.

### 12. What kyubi presents on the wire

**Decided** by [D23](architecture.md#decision-records): nothing on the
wire names kyubi, and kyubi presents itself as a plain matrix-rust-sdk
client. The tests below are **proposed**. Each one fails when a change
in kyubi, or a dependency bump, makes kyubi's requests differ from what
matrix-sdk's own defaults produce. They check what a homeserver, an
authorization server or a network observer receives; they do not check
behaviour, where D23 lets kyubi's privacy defaults stand out.

- **User-Agent equals the pinned SDK's own.** matrix-sdk 0.20.1 sends
  `matrix-rust-sdk` only when it builds its own HTTP client: the literal
  is in `src/http_client/native.rs` (L242 per
  [research/privacy-fingerprinting.md](research/privacy-fingerprinting.md);
  whether the SDK exports it as a public constant is unchecked).
  `ClientBuilder::http_client(..)` bypasses that default, and reqwest
  sends no User-Agent of its own, so `kyubi_net::make_http_client` sets
  it explicitly to kyubi's pinned value. The test reads the literal from
  the pinned SDK source (the matrix-sdk package that `cargo metadata`
  resolves), as D23 requires, and asserts that kyubi's pinned value
  equals it. It also sends one request through kyubi's real constructor
  and one through the scripted-peer constructor, which calls
  `matrix_sdk::Client::builder` without `http_client`
  ([Test crates](#a-throwaway-local-homeserver)), to the same
  `MatrixMockServer`, and asserts that both `User-Agent` values are
  byte-identical, so the comparison holds for what the SDK actually
  sends and not only for its source text. An SDK bump that changes the
  default therefore fails here. These comparisons live in `kyubi-e2e`,
  where the peer constructor is available. In `kyubi-net`, the
  client-recipe differential test
  ([layer 5](#5-property-and-model-based-tests)) asserts kyubi's pinned
  value for every network policy's client, so a recipe that forgets the
  header, and sends none, fails too.
- **Header set against a golden value.** A raw loopback TCP listener,
  not wiremock, reads the request bytes, so the order is the one on the
  wire and not a parsed map's. For a `GET` (`/versions`), a JSON `POST`
  (login) and a media upload, an insta snapshot records the header names
  in order and the values of every header except `authorization`, which
  is reduced to its scheme. The research expects
  `authorization, content-type, accept, user-agent, accept-encoding`
  with `accept-encoding: gzip`; that order is inferred, not captured.
  The snapshot also fails on any `accept-language`, `cookie`, `referer`
  or other header the SDK's own client does not send. The capture is
  HTTP/1.1 on loopback; HTTP/2 framing is not compared.
- **ClientHello against a golden fingerprint.** Every harness URL is
  plain HTTP, so this test has its own listener: a loopback TCP listener
  that reads the first TLS record, parses the ClientHello and closes,
  with no certificate needed because the handshake never completes.
  kyubi's real constructor connects to it at a host name, not an IP
  literal, so SNI is sent as it is in production. The test compares the
  JA4 fingerprint and the parsed lists of versions, cipher suites,
  extensions, supported groups in order, signature algorithms and ALPN
  with an insta snapshot. JA4 is used rather than JA3, because rustls
  randomizes extension order; the extension list is compared as a set,
  and the client random, session ID and key-share bytes are left out.
  The research's value for rustls 0.23.46 in matrix-sdk's default
  feature set is JA4 `t13d1011h2_61a7ad8aa9b6_0d308c48d2a3` with groups
  `X25519, secp256r1, secp384r1, X25519MLKEM768`; it was computed from
  source and matches a public capture of plain reqwest. Since 2026-12-23
  ([D720](architecture.md#decision-records)) the golden has the same
  JA4, the groups `X25519MLKEM768, secp384r1, X25519, secp256r1` and key
  shares for the first two; with `network.connections.key_exchange` at
  `classical`, the hybrid and its share are missing. A diff here is a
  bug or an upstream change to review, never a choice. The test runs for
  the `direct` client and, through the fake SOCKS recorder forwarding to
  this listener, for `proxy` and `tor-external`. What a server then ends
  up with is tested in memory in `kyubi-net` (`src/tls.rs`): servers
  with the hybrid, without it, with X25519 or P-256 alone and with TLS
  1.2 alone, and that `classical` never sends a long message to any of
  them.
- **No device display name at login.** Against `MatrixMockServer`, the
  password and SSO login requests are captured, and the test asserts
  that the body has no `initial_device_display_name` key: absent, not
  `null` and not `""`, because an empty name is stored and returned to
  key queries and stands out. A dehydrated device's upload is asserted
  the same way. matrix-sdk names a dehydrated device "Dehydrated device"
  by default (research), and whether 0.20.0 lets a caller send no name
  is unchecked, so this assertion may expose an SDK limit before it
  passes. The server side, OAuth and a typed name are checked end to end
  in the [Device names scenario](#e2ee-scenarios).
- **Minimal OAuth client metadata.** The dynamic-registration request
  sent to `MatrixMockServer::oauth()` is snapshotted. It never contains
  `logo_uri`, and contains `policy_uri` or `tos_uri` only when the
  mocked server is configured to require one. It is the one request
  allowed to describe the client, so it is excluded from the next check.
- **No kyubi identifiers by default.** With default settings, a T1a run
  logs in, syncs, sends and idles against tuwunel, and the test fails if
  any request kyubi sent (headers, paths, bodies) other than the OAuth
  registration contains `kyubi` in any letter case, or if any event type
  or account-data type kyubi wrote is outside the spec and SDK
  identifiers on a reviewed list. Settings sync
  ([Q18](open-questions.md#for-the-user)) is off by default; a view test
  checks that turning it on shows the notice that the homeserver will
  learn the client's name.

The goldens are recorded from kyubi's own requests on the pinned graph
and reviewed against the research values above before they are first
accepted. A matrix-sdk, reqwest or rustls bump that changes them is a
snapshot diff the commit justifies, under the same rule that agents
never accept snapshots blindly ([Snapshot tests](#6-snapshot-tests)).

*Built, 2026-11-30 (M2), in part.* In `kyubi-net`,
`direct_client_sends_the_golden_get_headers` reads a direct client's GET
from a raw loopback listener against `tests/golden/direct-get.txt`
(`accept: */*`, `user-agent: matrix-rust-sdk`, `accept-encoding: gzip`,
after `host`), and the proxy permit is refused until its route is wired
(the Tor routes were wired in M4, below). In `kyubi-e2e/tests/wire.rs`:
`pinned_user_agent_equals_the_sdk_source_literal` (`cargo metadata`
resolves the one matrix-sdk 0.20.0, whose `native.rs` has one
`let user_agent =` line),
`kyubi_and_a_plain_sdk_client_send_the_same_user_agent` (against one
`MatrixMockServer`), and
`login_requests_match_a_plain_sdk_client_and_the_golden_headers`. That
last one records kyubi's and the scripted peer's `/versions` GET and
password-login POST on a raw listener, checks them equal in header
names, order and values (host and content-length left out), checks them
against `tests/golden/login-headers.txt` (the POST adds
`content-type: application/json` before `accept`), and checks that
neither login body has an `initial_device_display_name` key and that no
request kyubi sent contains `kyubi`. The golden was compared with the
research's expected order and agrees for the headers present. Not built:
OAuth metadata, the dehydrated-device name, and the T1a identifier scan
of a whole run.

*Built, 2026-12-01 (M4):* the media upload and the ClientHello. The same
test uploads a PNG from both clients (`POST /_matrix/media/v3/upload`,
after `GET /_matrix/client/v1/media/config`), and the golden records
`content-type: image/png`, `authorization: Bearer <token>`, `accept`,
`user-agent` and `accept-encoding`, the same for kyubi and the plain
client. The research expected `authorization` before `content-type`; the
wire has them the other way round. `crates/kyubi-e2e/tests/tls.rs` holds
`direct_client_hello_matches_the_golden_fingerprint` and
`tor_external_client_hello_matches_the_golden_fingerprint`; both match
`tests/golden/client-hello.txt`, JA4
`t13d1011h2_61a7ad8aa9b6_0d308c48d2a3`, and the first also asserts that
the extension order changes between connections
([Q79](open-questions.md#settled-by-a-test-or-prototype)).
`proxy_client_hello_matches_the_golden_fingerprint` and
`classical_client_hello_matches_the_golden_fingerprint` joined them on
2026-12-23 (D720). JA4 is computed in the test with `sha2`; insta is
still not installed, so the goldens are plain files.

**Command:** `just test` runs the in-process cases on every platform;
the identifier scan runs in `just e2e`.

### Step functions and the async shell

**Decided** in principle by [D18](architecture.md#decision-records):
shell crates are written sans-IO, and await ordering, cancellation and
races stay in the async shell, where Verus cannot follow them, and are
tested. The tests below are **proposed**.

Async code keeps every `.await`, task, timeout and I/O call. The logic
between two awaits is a synchronous step function: the input that just
arrived and the current state go in, the next state and the actions to
perform come out. [verification.md](verification.md#sans-io-shells)
sends each step function one of three ways, and each way is checked
differently:

| Step function | Checked by | Recorded in |
|---|---|---|
| It decides over plain data, so it is a `kyubi-core` (or `kyubi-socks`) function ([D15](architecture.md#decision-records)), such as `Handshake::feed`, `restart_step` or the actor's `UnknownToken` step | Verus; here only the [differential tests](#5-property-and-model-based-tests) of the glue that calls it | its component's ledger entry |
| It converts or works on library types, so it is a verified-island candidate | Verus first; property tests of what the attempt left ([layer 5](#5-property-and-model-based-tests)) | the island's ledger entry |
| Neither | plain `#[test]` and proptest: a sequence of inputs, recorded or generated, fed to the function with no runtime, clock or socket, asserting on states and actions | the exception class it falls in, in [verification.md](verification.md#exception-classes) |

The async code around the step functions (EX-4) is tested for what the
step functions cannot show:

- **Ordering and interleaving.** GPUI view tests run their async drains
  under many seeds (`iterations = 50` in CI,
  [layer 4](#4-gpui-view-tests)). Account actors run under
  `#[tokio::test]` against `MatrixMockServer`, with response delays that
  reorder replies ([Fault injection](#10-fault-injection)).
- **Timeouts and failure mid-flight.** The helper killed mid-request, a
  stalled SOCKS server, a crash during a settings write
  ([Fault injection](#10-fault-injection)).
- **Cancellation.** Each actor lists, beside its step function, the
  awaits where a task can be dropped (a closed command channel, a panel
  closing, account shutdown). A test per listed await drops the task
  there, restarts the actor from its stored state and asserts that the
  step function accepts that state and that nothing is sent twice.
- **Timing across accounts.** [D11](architecture.md#decision-records)'s
  delays come from the core's timing schedule
  ([verification.md](verification.md#11-timing-schedule)); the shell's
  waiting on them is tested through the injected clock
  ([layer 3](#3-unit-and-integration-tests)).

A shell test that needs a runtime to check a decision is a sign that the
decision sits inside an `async fn`, which verification.md's review rule
treats as a defect: the decision moves into a step function. No layer
here explores task interleavings systematically, so an order the tests
never produce is untested.

## End-to-end Matrix tests

### Tiers

**Proposed**, after
[research/testing-matrix-e2e.md](research/testing-matrix-e2e.md#bottom-line).
One recipe, `just e2e`, runs the tiers it can and reports the rest as
skipped.

| Tier | What runs | Windows dev | Windows CI | Linux CI |
|---|---|---|---|---|
| T0 mock | `MatrixMockServer` and GPUI `TestAppContext`, all in-process | yes, nothing to install | yes | yes |
| T1a real server, headless | a throwaway homeserver (tuwunel by default, continuwuity second), seeded; scripted matrix-sdk peers; kyubi's account actors through its real constructors, no window | tuwunel in a WSL2 distribution dedicated to the harness ([Q81](open-questions.md#for-the-user)) | no (see below) | every PR, tuwunel's binary run natively |
| T1b real server, GUI | as T1a, plus the `kyubi` binary under automation in a live window | as T1a | a trial on every push since 2026-12-06: the `gui-windows` job, tuwunel in a WSL2 distribution setup-wsl installs; green on every run whose build compiled since the first, 2026-12-07, and outside `gate` until the owner agrees | every push since 2026-12-06, under Xvfb (the `gui-linux` job); in `gate` since 2026-12-07, when its green runs answered [Q100](open-questions.md#settled-by-a-test-or-prototype) |
| T2 OAuth | tuwunel's built-in OAuth 2.0 server; then Synapse with Matrix Authentication Service and PostgreSQL for the tests that need MAS, such as [Q12](open-questions.md#settled-by-a-test-or-prototype). How the test drives MAS's login page is [Q97](open-questions.md#settled-by-a-test-or-prototype) | tuwunel as T1a; the MAS tests are skipped | no | nightly |
| T3 leak | the [network-leak harness](#11-the-network-leak-harness) | in-process yes; OS-level with admin | yes | yes |

GitHub-hosted Windows runners cannot run Linux containers or service
containers (search snippet only, 2026-11-28), so T1a and T2 run in CI
only on Linux. WSL2 is available on the hosted Windows runners from a
later `windows-2022` image on, with no distribution installed (the
[setup-wsl README](https://github.com/Vampire/setup-wsl), read
2026-12-06), and ci.yml's `gui-windows` job tries T1b there in the
distribution that action installs (`KYUBI_HARNESS_DISTRO`). T1b on Linux
needs GPUI's wgpu renderer to present a live window under Xvfb with Mesa
lavapipe on a GitHub runner. The a11y tier already does that
([Q89](open-questions.md#settled-by-a-test-or-prototype), answered
2026-12-03), with the window shown, since Xvfb has no window manager to
draw a minimized one; ci.yml's `gui-linux` job runs T1b the same way
(`KYUBI_E2E_WINDOW=shown`), and its green runs answered
[Q100](open-questions.md#settled-by-a-test-or-prototype) on 2026-12-07.
Screenshots are asserted only on Windows and macOS, where `screenshot`
is built; on Linux the test logs what the call returned. With no flags,
`just e2e` runs T0, then probes for a homeserver runtime: the tuwunel
binary on Linux, or the harness's WSL2 distribution with that binary on
Windows. If none is found it writes
`SKIPPED tier=real reason=no-homeserver-runtime` to the console and to
`target/e2e/summary.json`.

### Harness homeservers and the `https` rule

**Proposed in [D19](architecture.md#decision-records), kept dev-only by
[D26](architecture.md#decision-records), pending
[Q74](open-questions.md#settled-by-a-test-or-prototype).** Q74 asks how
tests reach a plain-HTTP loopback homeserver without weakening the
production rule; D19's "harness homeservers only" rule records design 1
below as the answer, and D26 limits it to development builds under a
data-root override that carries a harness file. Q74 was answered on
2026-11-30 (M2): design 1 is built, and T0 tests through kyubi's own
constructor show it admits only listed harness homeservers. kyubi
accepts an `http://` homeserver only when its host ends in `.onion`;
every other homeserver must use `https://`. One `kyubi-core` function
decides whether an account may start, and it applies that rule
([privacy-and-security.md](privacy-and-security.md#onion-homeservers);
NP-1 in
[verification.md](verification.md#account-policy-and-accepted-urls)).
Every harness URL in this document breaks it: `mock.uri()` is
`http://127.0.0.1:<port>`, the leak harness uses `http://hs.test`, and
the local homeservers listen on plain HTTP, on random ports in test runs
and on a fixed port per worktree in live sessions
([Test-account control](#test-account-control)). wiremock has no TLS, so
switching the URLs to `https` does not work on its own. Without a
designed exception, the T0 actor tests through kyubi's real constructor,
the leak harness, T1a, T1b and `kyubi-ctl fixture login` would all be
refused.

The exception has to reach three build configurations: T0 actor tests
inside `kyubi-matrix`, leak run 1 (a dev build *without* the automation
feature), and automation builds. Two designs reach all three. D19 takes
the first; the second is recorded as the alternative not taken.

1. **A harness allowlist as a core input (D19).** The core's
   account-start decision takes one more plain-data input, a list of
   harness homeservers given as scheme, host and port. When the list is
   empty, as it always is in a release build, nothing changes. When it
   is not empty, the core admits `http://` for exactly the listed
   homeservers and refuses every homeserver that is not listed, so a dev
   build pointed at the harness cannot log in to a real server either.
   T0 tests pass the list directly. Dev builds read it from a harness
   file in the isolated data root, and only when the data-root override
   (D26) is in effect and `debug_assertions` is on; otherwise kyubi
   passes the empty list. A release build started with `--data-root`
   always passes the empty list.
2. **TLS with a test CA.** The harness serves `https` through a
   TLS-terminating front with a certificate from a test CA, and a test
   constructor in `kyubi-net` trusts that CA alone. Dev builds would
   still need a dev-only input to choose that constructor, so this
   design needs the same gating as design 1 and adds a TLS front to
   every tier. Not taken.

The allowlist changes a `kyubi-core` decision, so under
[D15](architecture.md#decision-records) and D19 it is proved like any
other: with an empty list the answer is NP-1's, and with a non-empty
list no homeserver outside it is admitted. privacy-and-security.md needs
the exception written beside the `https` rule, and verification.md needs
the input added to NP-1. Design 1 also gives the refusal that
[Redaction and the D16 review](#redaction-and-the-d16-review) relies on:
in automation mode the account manager cannot be driven to log in to a
real homeserver.

### Mock homeserver through kyubi's own constructor

**Proposed.** matrix-sdk 0.20.0's `testing` feature (dev-dependency
only) exposes `matrix_sdk::test_utils::mocks::MatrixMockServer`, a
wiremock server with about 150 `mock_*` builders, including simplified
sliding sync (`mock_sliding_sync().ok(..)`), `/versions` with
`with_simplified_sliding_sync()`, keys, backups, OAuth
(`MatrixMockServer::oauth()`) and the encryption helpers.
matrix-sdk-test 0.20.0 adds `EventFactory`, `SyncResponseBuilder` and
the room builders. docs.rs does not document them, because it builds
without `testing`; read the source at the tag.

Actor tests build their `Client` through kyubi's real path,
`kyubi_net::make_http_client` then
`kyubi_matrix::account::build_client`, pointed at `mock.uri()` (or at
`http://hs.test` through the fake SOCKS server for Tor policies), with
the harness allowlist naming that URL
([above](#harness-homeservers-and-the-https-rule)). They do not use
`MockClientBuilder`, which pre-sets server versions and a session and so
skips discovery. The test therefore mounts
`mock_versions().with_simplified_sliding_sync()`, `mock_who_am_i()` and
the sliding-sync mock itself.

**The exception: E2EE tests.** The encryption mocks map a bearer token
to a user only for clients built with
`client_builder_for_crypto_end_to_end`, which registers a `TOKEN_<n>`
mapping and returns a `MockClientBuilder`; a request with any other
token hits `.expect("Expect this token to be known, …")` (matrix-sdk
0.20.0, `src/test_utils/mocks/encryption.rs`, read 2026-11-29). An actor
built through `make_http_client` and `build_client` therefore cannot
take part. The T0 E2EE scenarios use `MockClientBuilder` clients, and
the same scenarios run through kyubi's own constructor in T1a. Restoring
the session token that `client_builder_for_crypto_end_to_end` registered
into kyubi's client closes the gap: a test shows a client built by
`build_client` with the restored `TOKEN_<n>` takes part in the mocks
([Q99](open-questions.md#settled-by-a-test-or-prototype), answered
2026-11-30). The T0 E2EE scenarios can therefore move to kyubi's own
constructor. Key rotation is the first written there (2026-12-13,
`kyubi-e2e`'s `e2ee_mock` module, [E2EE scenarios](#e2ee-scenarios)):
kyubi's account actor runs on such a client, and the other members are
`MockClientBuilder` clients.

What T0 covers:

- discovery and D13's "server not supported" state, with `/versions`
  mocked with and without `org.matrix.simplified_msc3575` (none of the
  three servers below advertises the `.stable` flag, so kyubi uses
  `Discover`);
- login, OAuth login and token refresh against the OAuth mocks;
- room list, timeline, send queue and pagination through actor streams,
  converted into `TimelineRow`s;
- the E2EE scenarios below with `set_up_alice_and_bob_for_encryption()`
  and the to-device relay helpers, fully offline, on `MockClientBuilder`
  clients (the exception above);
- every fault in [Fault injection](#10-fault-injection) that a server
  can cause.

wiremock is pure tokio and hyper, so T0 is expected to run natively on
Windows (inferred).

### A throwaway local homeserver

**Proposed.**

**Servers** (versions read 2026-11-28 in the research record):

| Server | Version | Simplified sliding sync | OAuth | Runs on | Seeding users |
|---|---|---|---|---|---|
| Server | Version | Simplified sliding sync | OAuth | Runs on | Seeding users |
|---|---|---|---|---|---|
| tuwunel (default, [Q81](open-questions.md#for-the-user)) | v2.1.0 | advertises `org.matrix.simplified_msc3575` | built-in OAuth 2.0 server (`oidc_native_auth`), which also covers the device authorization grant (MSC4341) | Linux binaries and OCI images; natively in Linux CI, in the dedicated WSL2 distribution on Windows | registration token in `[global.registration]` |
| continuwuity (second) | v26.9.4 stable | advertises `org.matrix.simplified_msc3575` | native OAuth layer, `[global.oauth]` | Linux binaries and OCI images; run as tuwunel is | `registration_token`; open registration needs a source build with `openreg` |
| Synapse (only where a test needs it) | v1.166.0; also v1.151.0, the version matrix-rust-sdk's local Dockerfile pins | on by default; advertises `org.matrix.simplified_msc3575` | through MAS (T2) | Docker; not supported natively on Windows (the docs point to WSL) | open registration with `m.login.dummy`, from matrix-rust-sdk's `ci-start.sh` recipe with every `rc_*` limiter raised |
| MAS (T2) | v1.30.0 | n/a | the authorization server; needs PostgreSQL and Synapse 1.136.0 or later | Linux only | `mas-cli manage register-user`; `issue-compatibility-token` for scripted peers |

Every tier that needs a real server uses tuwunel unless a test names
another server. continuwuity runs the same suite as the second server,
so a result that holds on only one conduwuit-family server is visible.
Synapse runs only for tests that need it, which today means the MAS half
of T2, because MAS needs Synapse. Synapse with matrix-sdk 0.20 at v1.166
is untested upstream, which is why both versions run where Synapse runs;
[Q92](open-questions.md#settled-by-a-test-or-prototype) asked whether
v1.166 could be the default, and after Q81 only the version choice for
those tests is left. tuwunel and continuwuity also matter for
[Q7](open-questions.md#settled-by-a-test-or-prototype).

**How it starts.**

- **Loopback only.** The harness server has registration open or behind
  a fixed token, so it must not be reachable from the network. tuwunel
  and continuwuity, run natively on Linux or inside WSL2, bind
  `127.0.0.1`, never the `0.0.0.0` the research configurations use,
  because WSL2's mirrored networking mode can expose a `0.0.0.0`
  listener to the LAN (inferred, not tested). Docker, used only for
  Synapse, MAS and PostgreSQL, publishes a port on every host interface
  unless the mapping names an address, so every mapping is written
  `127.0.0.1::8008` (loopback, a random host port).
- **Linux CI:** the harness starts the pinned tuwunel or continuwuity
  release binary directly, with no container, on a random loopback port,
  then polls `/_matrix/client/versions` until healthy. The tests that
  need Synapse and MAS start them with
  `docker compose -p kyubi-e2e-<run-id> up -d` on random loopback host
  ports. Configuration files live under `e2e/compose/` (`tuwunel.toml`,
  `continuwuity.toml`, the Synapse patch, `mas/`). tuwunel runs with
  `error_on_unknown_opts = true`, so a misspelled key fails loudly.
- **Windows development** ([Q81](open-questions.md#for-the-user)): the
  same Linux binaries run inside a WSL2 distribution dedicated to the
  harness, not a distribution used for other projects, and are reached
  on `localhost` from Windows (WSL2 localhost forwarding; inferred).
  Docker Desktop is not used. The Synapse and MAS tests have no Windows
  setup; on Windows they print
  `SKIPPED tier=oauth-mas reason=linux-ci-only` and run in Linux CI.
- `server_name` is `hs.test` and federation is off.

**Test crates.** Two `publish = false` crates, both in the
[crate map](architecture.md#crate-map) and in
[dependencies.md](dependencies.md#dev-only-crates-automation-and-end-to-end-tests)
(proposed):

- `kyubi-e2e-peer`, a library: the scripted peers, the seeder's logic
  and the fake SOCKS recorder. `kyubi-ctl` depends on it to run peers in
  a live automation session, so it cannot be a test target.
- `kyubi-e2e`, the end-to-end tests and the `kyubi-e2e-seed` binary,
  depending on `kyubi-e2e-peer`.

Two existing rules need written exceptions for these non-shipping
members. Peers must call `matrix_sdk::Client::builder`, which the root
`clippy.toml` bans outside `build_client` ([Lints](#2-lints)), so the
one peer constructor carries
`#[expect(clippy::disallowed_methods, reason = "...")]`. A library that
needs matrix-sdk or wiremock in `[dependencies]` departs from
dependencies.md's rule that test-only crates go only in
`[dev-dependencies]`
([dependencies.md](dependencies.md#errors-tests-and-fuzzing)); the
exception is limited to `publish = false` members that no shipping crate
depends on, and the release check in [Gating](#gating-dev-builds-only)
proves that.

**Seeding.** A `kyubi-e2e-seed` binary uses matrix-sdk peers to register
users named `<role>-<run-id>`, create rooms (DMs, encrypted and
unencrypted rooms, a space with children, a 500-message room, a pending
invite) and write `target/e2e/fixture.json` with the homeserver URL,
synthetic user IDs, passwords and room IDs. The scenario lives in
`e2e/scenarios/<name>.toml`. Whether matrix-sdk 0.20 can register
through the registration-token UIAA stage against tuwunel and
continuwuity without custom code is untested
([Q91](open-questions.md#settled-by-a-test-or-prototype)). With tuwunel
as the default server, Q91 decides whether the default harness can be
seeded at all without custom code.

*Built, 2026-11-30 (M2).* Q91 is answered for tuwunel: the SDK's
`register` with ruma's `RegistrationToken` stage works, in the spec's
two requests. The seeder registers users, creates rooms and writes the
fixture as above, with these differences from the plan:

- **The scenarios are files** since 2026-12-13 (M6 12C):
  `e2e/scenarios/<name>.toml`, which `kyubi_e2e_peer::scenario` reads
  and seeds (its module documentation has the format, and every key is
  checked, so a misspelled one fails the seed). The seeder registers the
  users in the file's order, creates the rooms in its order, then has
  the invited users join, sets power levels, sends the messages and sets
  up recovery. Until then the one scenario, `default`, was written in
  the seeder. `default` has the users `peer-a`, `peer-b`, `kyubi-a` and
  `kyubi-b` (since M3, 2026-12-01, so two kyubi accounts share a room)
  and one unencrypted room, `general`, that all four have joined, with
  the space `team` and its room `planning`. Since M5 (2026-12-02) it
  also has the encrypted room `vault`, with `shared` history and only
  `peer-a` in it, so the key pool's GUI scenario can invite each kyubi
  user at its own moment. Since M6 (2026-12-04) `team` has a second
  child, the public room `lobby`, which only `peer-a` has joined, so the
  space browser has a room to preview and join. Since 2026-12-13 (M6
  R6-C) `team` also has the public subspace `projects`, with its own
  public room `roadmap`, both joined by `peer-a` alone, so the space
  browser shows a subspace in place; `kyubi-b` has power level 50 in
  `team`, the level its `m.space.child` events need, so it is the
  account the browser offers for adding and removing a child; and the
  room `hall` has `peer-a`, its creator, and `peer-b`, a moderator at
  level 50, for a members view of several members (a test invites a
  kyubi user there, as with `vault`). Since 2026-12-13 (M6 9C) the room
  `archive`, `peer-a`'s alone, holds a message `peer-a` pinned with 150
  messages after it, so a timeline opened there has not loaded the
  pinned one, and `kyubi-a` has power level 50 there, to pin; the GUI
  tier invites it, for the event panel (D68). No kyubi user is in any of
  these at first, so the navigator's tabs and lists are as before. The
  users are registered in that order, because tuwunel makes the first
  user a server admin and kyubi's accounts should be ordinary users.
- **No fixture user has a device.** Every seeding session logs out
  afterwards.
- **The kyubi users have an identity and recovery.** Since 2026-12-07
  the seeding sessions of `kyubi-a` and `kyubi-b` bootstrap their
  cross-signing identity and set up recovery (secret storage and a key
  backup, matrix-sdk's `Recovery::enable`) before they log out, and the
  fixture keeps each one's recovery key (`FixtureUser::recovery_key`).
  No kyubi instance bootstraps an identity of its own then: each
  instance's `kyubi-ctl fixture login` recovers with the key
  (`account_manager::Recover`), which signs the instance's device, so
  every instance of a seeded user can send encrypted under
  `IdentityBasedStrategy`, whichever logged in first. The scenario also
  has the encrypted room `cellar`, which only `peer-b` is in: the
  kyubi-ctl gui test invites `kyubi-b` to it and sends encrypted from
  its own instance of `kyubi-b`.
- **The scenario rooms beyond `default`** are the scenario `rooms`
  (2026-12-13, M6 12C), so the GUI tier's lists and the default seed's
  length stay as they were: the direct rooms `chat` (`peer-a` with
  `kyubi-a`) and `note` (`peer-b` with `kyubi-b`), each encrypted,
  `is_direct` and in both members' `m.direct` (the joining seeding
  session marks it, since it never synced the invite); the encrypted
  room `secrets`, with `shared` history, that `peer-a` and both kyubi
  users have joined; `history`, unencrypted, with 500 messages
  (`history message 1` to `500`); and `invitation`, which `peer-b`
  invited `kyubi-a` to and `kyubi-a` has not answered. Seeded encrypted
  rooms hold no messages: the seeding sessions log out, so no device
  would keep their keys. The fixture records each room's pending invites
  (`invited`) and whether it is direct (`direct`).
- **The fixture carries the registration token,** so tests can register
  users of their own.

The tuwunel config template is `e2e/compose/tuwunel.toml`.
`e2e/harness/hs.sh` fills in the database path, the port and a random
registration token for each start. The harness's other scripts are
`e2e/harness/install-tuwunel.sh` and `e2e/harness/e2e.sh`, which the
recipes below call.

**One command.**
`just e2e [--tier mock|real|gui|oauth|leak|tor|tor-live|gui-order|all] [--server tuwunel|continuwuity|synapse] [--scenario default] [--keep]`
defaults to `--server tuwunel` and maps `mock` to T0, `real` to T1a,
`gui` to T1b, `oauth` to T2 and `leak` to T3. When the selected tiers
include T1b, it first runs `just automation-build`, because T1b drives
that binary and `CARGO_BIN_EXE_*` exists only for binaries of the
package under test. It starts the stack, seeds it, runs
`cargo nextest run --workspace -E 'package(kyubi-e2e)'` with JUnit
output and the built `kyubi` binary's path
(`<target>/kyubi-ctl/bin/dev/kyubi`) in `KYUBI_E2E_BIN`, copies the
server logs to `target/e2e/artifacts/`, and tears the stack down unless
`--keep` is given. `just e2e-up` and `just e2e-down` start and stop the
stack alone, for live automation sessions.

*Built, 2026-11-30 (M2), in part.* `just e2e` runs `e2e/harness/e2e.sh`:

- **Tiers.** Without `--tier` it runs `mock`, `real` and, since M3
  (2026-12-01), `gui`, since M4 (2026-12-01) `leak`, which runs
  `e2e/harness/leak.sh` ([layer 11](#11-the-network-leak-harness)), and
  reports `oauth`, which does not exist yet, as
  `SKIPPED tier=oauth reason=not-built-yet`. Since M4 (2026-12-01) it
  also runs `tor`, on the private Tor network
  ([below](#a-private-tor-network)). `--tier all` selects all six;
  `tor-live`, which uses the public Tor network, and `gui-order`, which
  runs two gui tests in the other order, run only when named. A tier
  selected by name that does not exist is reported as
  `FAILED tier=<tier> reason=not-implemented` and makes the run exit
  non-zero. `--server` accepts only `tuwunel`.
- **Mock (T0).** `cargo nextest run --workspace` filtered to `kyubi-e2e`
  and `kyubi-e2e-peer`, without the `leak` test binary, which has its
  own tier. Since M4 (2026-12-02) it includes
  `crates/kyubi-e2e/tests/supervisor.rs`: the Tor supervisor with the
  fake helper exiting after ready, once onto a new port (the old
  client's gate stays shut, the new one opens) and five times (the
  supervisor gives up and reports an outdated helper). For now these are
  the scripted-peer constructor's tests against `MatrixMockServer`, in
  `crates/kyubi-e2e/tests/mock.rs`.
- **Real (T1a).** The tests are in `crates/kyubi-e2e/tests/real.rs`, and
  every one carries `#[ignore]`. `just test` therefore lists them as
  skipped. The recipe runs them with `--run-ignored only` and the
  fixture's path in `KYUBI_E2E_FIXTURE`. A T1a test run without that
  variable fails; it never passes vacuously.
- **Each run's fixture** is `target/e2e/runs/<run-id>/fixture.json`, so
  a test run never overwrites the fixture of a live `just e2e-up`
  session, which stays `target/e2e/fixture.json`.
- **The server** listens on a free loopback port that
  `kyubi-e2e-seed free-port` picks. It runs in `/tmp/kyubi-e2e-<run-id>`
  inside the runtime, and its log is copied to
  `target/e2e/artifacts/tuwunel-<run-id>.log` before teardown.
- **Results.** Each tier prints one line: `RAN tier=<tier> tests=<n>`,
  `SKIPPED tier=<tier> reason=<reason>` or
  `FAILED tier=<tier> reason=<reason>`. `target/e2e/summary.json`
  records the same, with the lists `ran`, `skipped` and `failed`. A tier
  that ran no test is `FAILED reason=no-tests`, so an empty run cannot
  look like a pass.
- **No runtime.** Without the runtime (the `kyubi-harness` distribution
  with the pinned binary on Windows, the binary on Linux), `real` is
  `SKIPPED reason=no-homeserver-runtime` and the run exits 0.
- **Setup.** `just e2e-setup` installs the pinned tuwunel: as root
  inside `kyubi-harness` on Windows, or with `sudo` on Linux. Every
  `wsl.exe` call names that distribution, never the default one.
- **JUnit** (2026-12-13, M6 12C). Every tier that runs nextest runs it
  under the `e2e` profile of `.config/nextest.toml` and leaves its
  report in `target/e2e/junit/<tier>.xml`; ci.yml uploads them.
- **Not built yet:** `KYUBI_E2E_BIN` (the GUI tier takes the binary from
  `kyubi-ctl launch`'s profile path instead), and continuwuity. The E2EE
  scenarios exist at the T1a level since M5 ([below](#e2ee-scenarios)).
- **Kyubi's own account in T1a** (M2, 2026-11-30). The tests
  `kyubi_actor_logs_in_sends_and_a_peer_reads_it` and
  `a_peer_message_reaches_kyubis_timeline_rows` log the fixture's
  `kyubi-a` in through `kyubi_net::make_http_client` and
  `kyubi_matrix::account::build_client`, with the fixture's homeserver
  as the harness allowlist, and drive the actor through `AccountHandle`
  only. A `RAN` line also names the tests that passed
  (`RAN tier=real tests=6 passed=...`), and `summary.json` records them
  as `passed`.
- **GUI (T1b)** (M3, 2026-12-01). `just e2e` runs it by default after
  mock and real. It builds what `just automation-build` builds, starts a
  fresh tuwunel with its own run ID and seed, and runs the `#[ignore]`d
  tests of `crates/kyubi-e2e/tests/gui.rs` with the fixture in
  `KYUBI_E2E_FIXTURE`, the `kyubi-ctl` binary in `KYUBI_E2E_CTL` and
  `target/e2e/artifacts/` in `KYUBI_E2E_ARTIFACTS`. The test drives the
  real window through `kyubi-ctl` alone, passing `--fixture-file` for
  the run's fixture and an instance named `gui-<run-id>`, so every run
  has a fresh root, which it shuts down and removes afterwards.
  `two_accounts_send_read_and_pool_keys_in_their_own_panels` (named
  `two_accounts_send_and_read_in_their_own_panels` until M5) logs
  `kyubi-a` and `kyubi-b` in, each by its own `fixture login`; checks
  the navigator's rail, its pinned tab (`general` only) and the `team`
  space tab (`planning` only); opens `general` through each account, the
  second panel beside the first; types and sends from each panel's
  composer; has `peer-a` read both messages with the right sender for
  each and reply; and checks that each panel shows the reply in its own
  account's timeline, that each panel's own message is `own` there and
  not in the other, and that the snapshot names each panel's account. It
  then edits settings through the editor, and runs the key pool's
  scenario (M5, 2026-12-02): `peer-a` invites `kyubi-a` to `vault`,
  which joins through `kyubi-ctl peer kyubi-a join`; `kyubi-a` sends
  there from its panel; only then is `kyubi-b` invited and joined.
  `kyubi-b`'s panel must show the message with `pool.state` `shown`,
  `by` `acct:1` and the badge "Decrypted with keys from your account
  Account 1"; selecting the row and `timeline::Reply` must open the
  confirmation naming both accounts, `pooled_row::Cancel` must set
  nothing, and `pooled_row::Continue` must make the next message the
  reply; with `security.key_pool.enabled` set to `false` in the profile
  file through the settings editor, the row must turn `undecryptable`
  with no text. Then the space browser (M6, 2026-12-04): from the
  navigator's `team` tab through account 1, `spaces::OpenBrowser` must
  list `planning`, joined, and `lobby`, not joined and public. Since
  2026-12-13 (M6 R6-C) the browser also lists the subspace `projects`:
  `right` (`spaces::Expand`) must list its room `roadmap` right under
  it, one level deeper, with `projects` expanded, and `left` must hide
  it again; `c` (`spaces::AddChild`) must offer account 2 alone, the one
  at the level in `team`, and `enter` open the room picker, where typing
  `vault` and `enter` must add that room through account 2 and the
  browser list it; `shift-d` on it must offer account 2 alone again, and
  `y` remove it. `spaces::Preview` on `lobby` must show the server's
  summary; the real keymap's `shift-enter` and `y` must join it and the
  row turn `joined`; and `spaces::Leave` must list `planning`, `lobby`
  and `team` last, only `team` chosen, after which choosing `lobby` and
  `spaces::ConfirmLeave` must remove the `team` tab and leave `planning`
  listed outside any space. Then, with account 2 on its `team` tab,
  `kyubi-ctl peer kyubi-b leave team` leaves the space from another
  device, and the navigator must browse the pinned tab, the only one
  left, listing `planning`. After the navigator's report, at the end of
  the run, `peer-a` invites `kyubi-a` to `hall` and sends there;
  `reporting::ReportEvent` on that row in account 1's timeline must open
  the timeline's report dialog for the event and the homeserver take the
  report; `timeline::OpenMembers` must list `hall`'s members with the
  account once and a moderator at level 50, and `reporting::ReportUser`
  on another member must open the members view's report dialog for that
  member, which the homeserver takes too. Each report's outcome is the
  first `account.report_*` record after it in the log outline. Since
  2026-12-13 (M6 task 8A) the accessibility contract also runs with each
  view open that has selectable elements, each with one selected (the
  thread panel, the thread list, the space browser and its leave
  question, the members view, the pinned-events list and the event
  panel), and a member row pressed through the OS tree on Windows must
  be selected; and `verification::EnterRecoveryKey` opens account 1's
  masked recovery-key field, where typed placeholder text must show in
  neither tree, before `verification::CancelRecoveryKey` closes it
  unsubmitted
  ([ui-and-keyboard.md, Accessibility](ui-and-keyboard.md#accessibility)).
  Since 2026-12-22 it also sends one message to rooms of both accounts
  through the picker and its question
  ([D132](architecture.md#decision-records)), and `peer-a` must read it
  in each room from the right account; the threads module's test sends
  one to a thread and its room at once with `/broadcast --group`. Since
  2026-12-23 a picture goes to rooms of both accounts the same way
  ([D232](architecture.md#decision-records)), from its review dialog. It
  ends with a screenshot in `target/e2e/artifacts/`. Without the runtime
  the tier is `SKIPPED reason=no-homeserver-runtime`, and on Linux
  without a display `SKIPPED reason=no-display`. The real tier excludes
  the GUI tier's tests (`not test(/^gui::/)`, the `gui` module of the
  crate's one test binary), so it never runs the GUI test and still runs
  the ignored T1a tests of every other module.

On 2026-11-30 the run on Windows passed: `RAN tier=mock tests=3` and
`RAN tier=real tests=3`.

### A private Tor network

**Decided by [D44](architecture.md#decision-records); the mechanism is
[D45](architecture.md#decision-records) (proposed).**
*Built, 2026-12-01 (M4).* The `tor` tier logs an account in through the
real `kyubi-tor` helper, started by `kyubi-net`'s supervisor, on
kyubi-matrix's real login path, over a Tor network that exists only on
this machine.

- **The network** is chutney's, inside the `kyubi-harness` distribution
  (natively on Linux): the network script `e2e/chutney/kyubi`, with four
  authorities, six exit relays and one tor client, all on `127.0.0.1`,
  modelled on chutney's `hs-v3` network. `e2e/harness/tor-net.sh` starts
  it with `chutney init` and `chutney bootstrap` under a per-run
  directory; it took about 80 s on 2026-12-01.
- **The helper's network file** is the `arti.toml` chutney writes for
  clients that embed arti (`chutney/arti/config.py`,
  `make_tor_client_config`): the network's four authorities and their
  caches, `path_rules` that let relays on one address share a path, and
  `address_filter.allow_local_addrs`, so the exit may connect to the
  loopback homeserver. `tor-net.sh` converts it to JSON without its
  `storage` section; the helper sets its own directories. The tier
  builds the helper with the `test-network` feature, keeps that build as
  `<target>/e2e/tor/kyubi-tor-test-network.exe`, apart from the plain
  one, and passes `--test-network <file>` through
  `kyubi_net::tor::HelperCommand::harness` (D45).
- **The Windows helper reaches the relays inside WSL2** through WSL's
  localhost forwarding: the distribution runs in WSL's default NAT mode,
  and a TCP listener on `127.0.0.1` inside it answers on `127.0.0.1`
  from Windows. Every relay's ORPort and DirPort answered from Windows
  on 2026-12-01, and the helper bootstrapped on the network in about 2
  s. Neither `.wslconfig` nor mirrored networking is needed.
- **The homeserver is reached two ways.** Through the network's exits:
  chutney's exits accept `127.0.0.1` (`ExitPolicyRejectPrivate 0`), and
  an exit inside WSL reaches tuwunel on its loopback port. And as an
  onion service: `tor-net.sh` starts one more tor, joined to the network
  with the client node's network lines (its `DirAuthority` and testing
  options, without its ports), whose `HiddenServicePort 80` points at
  tuwunel. It waits for the first descriptor upload (tor's info log,
  "Uploaded hidden service descriptor"), which came about 150 s after
  the network bootstrapped on 2026-12-02.
- **The tests** are `crates/kyubi-e2e/tests/tor.rs`, both `#[ignore]`d.
  `tor_account_logs_in_through_the_helper_via_an_exit` logs `kyubi-a` in
  to `http://127.0.0.1:<port>` with that URL as the harness allowlist;
  `tor_account_logs_in_to_an_onion_homeserver` logs it in to
  `http://<name>.onion` with an empty allowlist, the production rule.
  Each takes a lease from the supervisor, calls `login_password` (the
  onboarding client on the throwaway slot, then the account's client on
  its own slot behind its gate), checks `whoami` on the account's client
  and, since 2027-01-02, that the helper then tells the circuit it uses
  (D1351), and checks that the supervisor's log, the helper's stderr
  included, names neither the host nor any slot credential nor the user.
  The log is written to `target/e2e/artifacts/tor-<test>-<run-id>.log`.
- **Results.** The tier prints `RAN tier=tor tests=2`, `SKIPPED` with
  `reason=no-homeserver-runtime` or `reason=no-tor-runtime` when tuwunel
  or tor and chutney are missing, or `FAILED`.
- **Setup.** `just e2e-setup` runs `e2e/harness/install-tor.sh` after
  the tuwunel install: tor pinned per distribution, the Debian 13
  package at `0.4.9.15-0+deb13u1` in the harness's WSL2 distribution
  and, since 2026-12-13, Ubuntu 26.04's own build at
  `0.4.9.11-0ubuntu0.26.04.1` on CI's Linux runners (any other runtime
  installs nothing and the tier is skipped), and chutney at commit
  `d82e6a36ba961543fbf846b3673216ac24aa4b13` in a virtual environment
  under `/opt/chutney`
  ([dependencies.md](dependencies.md#harness-programs)). The package
  would start a tor on the public network as soon as it is installed, so
  the script masks its units and has `policy-rc.d` refuse every start
  first.
- **`tor-live`** (`just e2e --tier tor-live`, never in a default run).
  The plain helper bootstraps on the public Tor network, and a tor
  inside the distribution publishes tuwunel as an onion service there;
  only the onion test runs. D44 allowed one run during M4, for Q14 and
  Q35. It ran on 2026-12-02 and printed
  `RAN tier=tor-live tests=1 passed=tor_account_logs_in_to_an_onion_homeserver`:
  the helper bootstrapped on the public network in about 10 s, the onion
  host's descriptor was uploaded 4 s after its own bootstrap, and the
  login took 21.2 s. arti's state from that run stays under
  `target/e2e/artifacts/`, uncommitted. It is not to be run again
  without the user's go-ahead.

The run of 2026-12-02 on Windows:
`RAN tier=tor tests=2 passed=tor_account_logs_in_through_the_helper_via_an_exit,tor_account_logs_in_to_an_onion_homeserver`.
The logins took 3.8 s through the exit and 4.5 s through the onion
service, once the network was up; the supervisor's logs named no host,
credential or user.

### Scripted peers

**Proposed.** The `kyubi-e2e-peer` library
([Test crates](#a-throwaway-local-homeserver)) drives other Matrix users
with matrix-sdk itself, as matrix-rust-sdk's own integration tests do
with `TestClientBuilder`: random usernames, optional SQLite store,
register or log in, `with_enable_share_history_on_invite`. A peer can
send, react, edit, redact, invite, join, leave, start verification and
answer it, and wait for an event kyubi sent. matrix-commander and bots
are rejected: a second crypto implementation adds a dependency and tests
the wrong thing.

Peers run in the test process on tokio. During a live automation
session, `kyubi-ctl peer` runs them from the shell
([Test-account control](#test-account-control)).

### E2EE scenarios

**Proposed.** Each runs at three levels. In T0 the encryption mocks
check the matrix-sdk calls kyubi makes, on `MockClientBuilder` clients
([the exception](#mock-homeserver-through-kyubis-own-constructor)), so
T0 does not exercise kyubi's constructor. In T1a kyubi's account actors,
built through its own constructor, run against tuwunel (and continuwuity
nightly) with two or three peers, driven through `AccountHandle`
commands without a window. Steps that go through named actions or the
semantic snapshot, such as accepting a verification and comparing emoji,
run in a `TestAppContext` view test against `FakeAccount` and end to end
in T1b.

| Scenario | Steps | Asserted |
|---|---|---|
| Verification | Own device: a peer device of kyubi's user starts SAS verification over to-device messages. Another user: kyubi asks a peer user to verify in the DM room they share, and starts SAS. Kyubi accepts and confirms through named actions and compares emoji through the semantic snapshot | Both sides end trusting each other's device. Between two users, each side's stored view of the other's identity is verified. Shields update ([accounts-and-crypto.md](accounts-and-crypto.md#verification)) |
| Key backup and recovery | Enable recovery, send messages, log in a second kyubi device, restore | Old messages decrypt ([accounts-and-crypto.md](accounts-and-crypto.md#recovery-and-key-backup)) |
| MSC4268 history sharing | One account invites another with history shared on invite; then the share is made to fail (the bundle upload refused) | The invitee decrypts history; withheld keys show as withheld. On failure no invite is sent, the inviting context shows the failure with the retry and invite-without-history actions, nothing happens until one is invoked, and invite-without-history sends one `/invite` with no to-device message ([Q70](open-questions.md#for-the-user), answered). No server feature is needed (inferred from upstream tests against plain Synapse) |
| Local key pool (D46) | Two kyubi accounts A and B in one profile, both joined to a room; a peer sends a message whose key only A receives (B's device excluded, or B joined later without history) | B shows the message decrypted, with the shared-key badge naming A; replying, quoting and reacting as B each ask for confirmation, and a read receipt does not; with `security.key_pool.enabled` off B shows it undecryptable; with A in another profile B shows it undecryptable; the pooled attempt sends no request from A (no backup fetch, no key request) under `security.encryption.backup_download` `once`. Strict trust ([Q10](open-questions.md#settled-by-a-test-or-prototype): B on `cross-signed`, A on `any-device`, a legacy sender) and re-decryption when A receives the key after B's row is shown ([Q34](open-questions.md#settled-by-a-test-or-prototype)) are measured |
| Key rotation | A member leaves or is banned | The next message uses a new session |
| Device names ([D23](architecture.md#decision-records)) | Log in with password; log in with OAuth against tuwunel's built-in server and against MAS (T2); then rename the device to a typed name | No login request carries `initial_device_display_name` ([layer 12](#12-what-kyubi-presents-on-the-wire)); after the password login, `GET /devices` shows the device with no display name. After OAuth, kyubi clears a server-derived name where the server allows it; where it does not, the test records the name the server kept and fails only if kyubi set one ([Q12](open-questions.md#settled-by-a-test-or-prototype) for MAS). The typed name is sent only after the spec's warning was shown |

Complement-Crypto's scenario list (backup, rotation on leave,
offline-server key fetch) is used as a checklist; the suite itself is
not adopted.

*Built, 2026-12-02 (M5), at the T1a level.* Three scenarios run in the
`real` tier, in `crates/kyubi-e2e/tests/e2ee.rs`. Kyubi's accounts log
in through `login_password` and `build_client`, and the tests drive them
through `AccountHandle` commands only. Each test registers its own users
(`<role>-<run-id><random>`), so the fixture's `kyubi-a`, which other
tests log in to at the same time, never races a cross-signing bootstrap.
The test names are:

- `sas_verification_between_a_peer_device_and_kyubi_ends_trusted`. A
  peer logged in as a second device of the kyubi account's user asks to
  verify kyubi's device over to-device messages. Kyubi accepts, accepts
  the SAS the peer starts, shows the same seven emoji and confirms.
  Kyubi reports the peer's device verified, the peer trusts kyubi's
  device, and the server serves kyubi's self-signing signature on the
  peer's device.
- `sas_verification_between_two_users_verifies_both_identities`. Two
  users, the kyubi account and a peer user with its own cross-signing
  identity, share a DM room that the peer opened and kyubi joined. Kyubi
  sends `RequestVerification` for the peer, which goes into that DM. The
  peer accepts, kyubi starts SAS, the peer accepts, both show the same
  seven emoji, and both confirm. Kyubi reports the peer's device
  verified. Kyubi's `IdentityStatus` for the peer and the peer's
  `UserIdentity::is_verified()` for kyubi both turn true, and the peer
  trusts kyubi's device. The actor subscribes to the DM while the flow
  runs. Without that, one of two runs stalled after kyubi confirmed,
  most likely because kyubi missed the peer's MAC *[inferred]*. A
  request from the peer user to kyubi is the next test's. Why the test
  uses an existing DM is [Q124](open-questions.md#waiting-on-upstream).
  Its SAS steps allowed 150 seconds until 2026-12-23, for the wait of
  [Q125](open-questions.md#settled-by-a-test-or-prototype).
  *Built, 2026-12-07 (M6), as a view test:* kyubi's side of the scenario
  runs in `kyubi-ui`'s `TestAppContext` test
  `a_verification_is_accepted_and_its_emoji_confirmed`, against a fake
  actor that records the commands: the verification panel accepts a
  request, starts SAS, shows the seven emoji in its snapshot and
  confirms, each through its named action, and an action the core does
  not allow at the step sends nothing.
  *Built, 2026-12-13 (M6 14C), at T1b (on Linux only until 2026-12-14):*
  the gui-tier test
  `verification_with_a_peer_user_runs_through_the_panels_named_actions`
  seeds its own copy of the `rooms` scenario, and
  `kyubi-ctl peer peer-a verify chat` answers in the background. The
  peer gives itself an identity and waits. Once the members view of
  `chat` shows the peer's identity as `unverified`,
  `members::RequestVerification` asks the selected member, and the panel
  takes the flow through `verification::StartSas` and
  `verification::Confirm`. The seven emoji in the snapshot must be the
  ones the peer printed, and the SAS must end `sas_done` on both sides.
  It passed in CI run 49183117027 (`gui-linux`). On Windows
  `kyubi-ctl peer verify` overflowed its main thread's 1 MiB stack, so
  the test returned at once there until `kyubi-ctl` began running each
  peer call on an 8 MiB thread (2026-12-14, M6 17A); it passed both gui
  jobs of CI run 49207666917.
  *Built, 2026-12-14 (M6 17A), at T1b, the other direction:*
  `with_the_verification_panel_a_peers_request_is_accepted_and_its_emoji_compared`
  has `kyubi-ctl peer peer-b verify cellar kyubi-b` ask in the
  background, after `peer cross-sign` and a message each way in `cellar`
  (Q247). The panel, opened by `verification::Open` before the request
  comes (Q251), takes the request through `verification::Accept`,
  `verification::AcceptSas` and `verification::Confirm`, each sent once
  the flow offers it, the seven emoji equal to the ones the peer
  printed. It passed both gui jobs of CI run 49207666917.
- `a_ready_that_comes_before_its_key_is_read_again` (2026-12-23, D394).
  The same two users; kyubi signs in through the relay, which holds the
  answer of the encryption's sync back, and with it the peer's room key.
  The peer's "ready" does not move the flow; once the key is there, it
  does. After a pause in which that sync falls idle, kyubi's SAS key and
  its signature of the peer's identity each leave within 15 seconds. The
  relay counts the requests for devices: at most five in the flow.
- `a_request_that_comes_before_its_key_is_shown` (2026-12-23, D395). The
  user declines a peer's request; the peer asks again under a new room
  key, which the relay holds back. Kyubi shows a message it cannot
  decrypt and no request. Once the key is there, it shows the second
  request, which still stands eight seconds later, and never the first
  again.
- `a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` (written
  2026-12-07). A peer user asks a kyubi account to verify in the direct
  room they share and starts SAS, through `kyubi_e2e_peer::verify`, the
  code `kyubi-ctl peer <role> verify` runs. Kyubi accepts the request
  and the SAS through the actor, shows the emoji the peer saw and
  confirms. It trusts the peer's device, and each user's identity ends
  verified by the other (2026-12-12). Before the peer asks, the peer
  sets up cross-signing, kyubi opens the room and sends (which fetches
  the peer's keys), the peer syncs until it has kyubi's message, and the
  peer sends a message that kyubi shows decrypted. So the request goes
  out under a room key kyubi holds. The peer's sync comes first because
  its first sync of the room can be `limited`, after which its next send
  reloads the members and starts a new room key. Without that, the test
  timed out waiting for the request in three CI runs (2026-12-07 and
  2026-12-12). A traced run showed the request, the peer's first event
  in the room, reaching kyubi before its room key. matrix-sdk then never
  hands it to the verification machine
  ([Q247](open-questions.md#waiting-on-upstream)). Because kyubi has the
  room open, the flow's room subscription is no longer new when the flow
  starts, so the redelivery of a request that a new subscription causes
  is no longer sure to happen in this test.
- `a_request_to_a_user_who_shares_no_direct_room_invites_them_to_nothing`
  (written 2026-12-13, not yet run). Kyubi asks a peer user with a
  cross-signing identity, with whom it shares no direct room, to verify.
  The actor answers `NoDirectRoom` after the key query, and the peer is
  invited to no room. Kyubi is to make the room and wait for the join
  ([D47](architecture.md#decision-records)), once the core decides when
  the wait ends (TODO.md); this test then gives way to one that verifies
  such a user.
- `a_second_device_recovers_and_reads_old_messages_from_the_backup`. The
  account sends in an encrypted room and sets up recovery. A second
  kyubi device of the same user recovers with the key, becomes
  cross-signed, and shows the old messages decrypted (`OneShot`).
- `a_row_fetches_its_key_from_the_backup_when_the_setting_says_so`. A
  second device recovers through the loopback relay, which refuses the
  download of the whole backup. Its rows decrypt one by one under
  `security.encryption.backup_download = once-and-per-message` (KS-42)
  and stay undecryptable under `once`, until `Command::LookForKey` asks
  for one of them by hand (D773).
- `msc4268_invite_shares_history_with_the_invitee` and
  `msc4268_failed_share_offers_retry_and_invite_without_history`. One
  kyubi account invites another into an encrypted room with `shared`
  history, and the invitee, joining through its own actor, decrypts what
  was sent before the invite. In the failure test the inviter talks to
  tuwunel through a loopback relay (`kyubi_e2e_peer::relay`) that
  answers media uploads with `413 M_TOO_LARGE` while armed. The bundle
  upload fails, so no invite is sent (a peer sees no invite membership).
  A retry while uploads still fail fails again under the same key, a
  retry after they recover shares and invites, and a second failed
  invite sent without history reaches its invitee with no upload and
  leaves the old message unreadable to it.
- `invite_into_an_unknown_room_keeps_nothing`. An invite into a room key
  that names no room the account knows answers `UnknownRoom` before the
  core's pending invites see it. No failure is reported, and a retry or
  an invite without history under the key the invite would have taken,
  or any other, answers `UnknownInvite`.
- `a_password_login_names_no_device_and_a_sent_name_reaches_the_server`
  (2026-12-13). The device-names row's password steps: after the login
  `GET /devices`, read by a second device of the user, lists kyubi's
  device with no display name. An empty name and a name holding the
  localpart that the user has not confirmed are refused by the actor and
  change nothing on the server; a neutral typed name, and then the
  flagged one confirmed, are what `GET /devices` shows, as typed. The
  OAuth steps wait for an OAuth login
  ([Q12](open-questions.md#settled-by-a-test-or-prototype)).
- `sign_out_ends_the_device_on_the_server_and_stop_ends_the_actor`
  (2026-12-13). The first steps of "Remove account" on a running actor:
  `SignOut` answers `true` and the device is gone from `GET /devices`;
  `Stop` is answered, the actor's events end, and it takes no command
  after.

The MSC4268 tests first put the two accounts in a shared encrypted room
where the invitee sends. Without that, the invitee drops the bundle.
With `CrossSignedOrLegacy` the SDK refuses a to-device bundle from a
device whose keys and identity it has not fetched
(`UnverifiedSenderDevice`, matrix-sdk-crypto 0.20.0 `olm/account.rs`),
and the bundle is sent before the invite
([Q123](open-questions.md#waiting-on-upstream)).

`just e2e` on 2026-12-02 printed `RAN tier=real tests=10`, the four
tests above among the passes, with every other tier as before.

The key pool's scenario is built (2026-12-02). In T1a,
`key_pool_decrypts_for_another_account_of_the_profile` has A send before
B is invited and checks that B's row is shown decrypted by A, that an
unconfirmed reply or reaction to it is refused, and that it reverts at
once with `security.key_pool.enabled` off and is shown again with it on;
`key_pool_hides_what_the_requesters_trust_setting_refuses` measures Q10
and checks that an account of another profile is never asked; and
`key_pool_asks_again_when_another_account_receives_the_key` measures
Q34. In T1b the GUI test asserts the badge, the confirmation and the
reverted row in the semantic snapshot
([A throwaway local homeserver](#a-throwaway-local-homeserver), GUI
tier). A full `just e2e` on 2026-12-02 printed `RAN tier=real tests=14`,
the three among the passes, `RAN tier=gui tests=1` with
`two_accounts_send_read_and_pool_keys_in_their_own_panels`, and every
other tier as before, and exited 0. The scenario's quote and the read
receipt are not tested (the quote is the confirmation's same path; no
receipts are sent yet), nor that a pooled attempt sends nothing from A,
which needs a recorder in front of A's homeserver.

Key rotation is built at T0 and written at T1a (2026-12-13, M6 14C). At
T0, `e2ee_mock::a_member_who_leaves_ends_the_rooms_megolm_session` and
`e2ee_mock::a_member_who_is_banned_ends_the_rooms_megolm_session` run
kyubi's actor on its own constructor (Q99) in an encrypted room with two
`MockClientBuilder` members, each with its own cross-signing identity.
Kyubi sends twice, and the server's recorded `/send` bodies share one
`session_id`. The third member's leave or ban then arrives by
`/v3/sync`, and kyubi's next send carries a new `session_id`. No
to-device message after the change is addressed to the member who went.
They passed locally on Windows on 2026-12-13 and in CI run 49177029602
on Linux and Windows. With the member left joined, the leave test fails
at the new-session assertion, so the test is not vacuous. At T1a,
`e2ee::a_member_who_leaves_starts_a_new_session_for_the_next_message`
and
`e2ee::a_member_who_is_banned_starts_a_new_session_for_the_next_message`
do the same against tuwunel; they passed in the same run's Linux `e2e`
job. The member who stays is a peer with an identity, and it reads each
message's session from its decryption. Kyubi sends the third message
only once it shows a message the staying peer sent after the change.

Device names: the password steps are built at T1a and T1b (above, and
the gui tier's account-manager test). The OAuth steps wait for an OAuth
login ([Q12](open-questions.md#settled-by-a-test-or-prototype)).

Not built: the T0 level of the verification, backup, MSC4268 and key
pool scenarios. The key pool's check that a pooled attempt sends nothing
from A is also not built: an ask that A answers with "not held" has no
observable, and the backup fetch it must not make needs an active backup
on A and a recorder in front of its homeserver. The quote and the read
receipt of the key pool's row are untested.

### An agent as another Matrix user

**Proposed, pending
[Q95](open-questions.md#settled-by-a-test-or-prototype).** A Matrix
proxy for coding agents is a local service that holds one account's
session and encryption keys and gives an agent the Client-Server API
through a token. In a live automation session it would let an agent take
part as a second human-like user, replying and reacting while another
agent, or the same one, drives kyubi. Two conditions apply. It may be
pointed only at a throwaway account on the local harness homeserver,
never at a real account. Whether it can target an arbitrary local
homeserver at all is untested
([Q95](open-questions.md#settled-by-a-test-or-prototype)). Its traffic
is the proxy's, not kyubi's, so it is outside D16; scripted peers remain
the default because they run in CI.

## Live automation of the running app

The centrepiece. An agent writing kyubi needs to see the real
application work: start it against the local homeserver, press its keys,
read what it shows, and check the result, as Playwright lets it do with
a web page. Computer use (screenshots and coordinate clicks) is slow,
fragile, and needs the real desktop. Kyubi instead ships a
development-only endpoint inside the app and a development-only shell
command, `kyubi-ctl`, that agents and scripts run to drive it
([D25](architecture.md#decision-records)).

### Why actions are the automation surface

Kyubi can be driven entirely from the keyboard (R2). Every behaviour is
a named GPUI action, `namespace::Name` with optional JSON arguments,
invoked by a binding, the palette or a menu
([glossary](architecture.md#glossary)). GPUI's action registry is
self-describing: `all_action_names()`, `action_documentation()`,
`action_schema_by_name()` (JSON Schema through schemars 1.0) and
`build_action(name, json)`
([research](research/testing-gpui-internals.md#8-a-live-automation-endpoint-what-gpui-provides)).
So the registry already *is* an automation API, like Neovim's
`nvim_get_api_info`. Agents need no coordinates, because no behaviour
needs the mouse.

This holds only if code keeps it true. Rules for agents writing kyubi
(**proposed**):

- every behaviour is an action declared with `actions!` or
  `#[derive(Action)]`, with `JsonSchema` on parameterised actions and a
  doc comment on every action;
- no behaviour is reachable only through a raw key handler, a mouse
  handler, or a closure that bypasses the action system;
- the [registry drift test](#4-gpui-view-tests) enforces both.

### Shape

**Decided** in [D25](architecture.md#decision-records), which keeps
D19's other rules; the details below are proposed. The automation
surface has two halves, and agents reach it from the shell, not through
MCP.

- **The app side** is one crate, `kyubi-automation`, compiled into
  development builds of the `kyubi` binary behind the cargo feature
  `automation`. Started with `--automation`, a development build serves
  a small line-delimited JSON protocol on a per-user local socket, with
  a random token in an owner-only discovery file
  ([Transport](#transport-discovery-and-the-token)).
- **The agent side** is `kyubi-ctl`, a dev-only command. Every
  subcommand finds the running app through the discovery file, connects,
  does one thing, prints JSON and exits ([Subcommands](#subcommands)).
  The agent runs it like any other command, reads its output, and opens
  the files it writes, such as screenshots.
- **The protocol types** live in `kyubi-automation-proto`, a types crate
  with no GPUI dependency, shared by both sides, so `kyubi-ctl` does not
  compile GPUI.
- **No MCP server is built.** The shell was chosen over MCP because a
  shell command needs no configuration in each agent harness, costs no
  context in sessions that do not use it, and runs unchanged from CI
  scripts. If a harness ever needs MCP, a thin adapter over `kyubi-ctl`
  or the protocol can be added later without changing the protocol.

The [crate map](architecture.md#crate-map) lists `kyubi-automation`,
`kyubi-automation-proto`, `kyubi-ctl`, `kyubi-e2e-peer` and `kyubi-e2e`.
The dependencies this section names (interprocess, xa11y, xcap) are
listed in
[dependencies.md](dependencies.md#dev-only-crates-automation-and-end-to-end-tests)
as proposed. With no MCP server, rmcp is not a dependency.

**Prior art.** The split follows Neovim's `--listen` and `--remote`,
kitty's `kitten @` and WezTerm's `wezterm cli`: a running program serves
a local socket and a command-line client drives it, so scripts, tests
and agents call the same commands, and a recorded agent session replays
from a shell. egui separates the in-app part (`egui_inspection`) from
the outside driver (`egui_mcp`) the same way.

```mermaid
flowchart LR
    agent(("coding agent<br/>or CI script"))
    subgraph ctl["kyubi-ctl (dev tool), one process per subcommand"]
        cmds["subcommands<br/>JSON on stdout"]
        peers["scripted peers<br/>kyubi-e2e-peer, matrix-sdk"]
        a11y["a11y driver<br/>xa11y, scoped to kyubi's PID"]
    end
    subgraph app["kyubi dev build, feature automation, --automation"]
        auto["kyubi-automation<br/>socket server, token"]
        reg["GPUI action registry<br/>dispatch, keystrokes"]
        core["kyubi-core<br/>regions, trees, links, focus"]
        vm["view models<br/>semantic snapshot"]
        ak["AccessKit adapter"]
    end
    hs[("local homeserver<br/>hs.test")]
    files[["files the agent opens<br/>screenshots, recordings"]]
    agent -- "shell" --> cmds
    cmds -- "named pipe or Unix socket" --> auto
    cmds --> files
    auto --> reg
    auto --> core
    auto --> vm
    a11y -- "UIA, AT-SPI, AX" --> ak
    peers --> hs
    app -- "through kyubi-net" --> hs
```

**The protocol** (proposed). Each message is one JSON object on one
line. A request carries an `id`, a `method` and `params`; a response
carries the same `id` and either a `result` or an `error` with a stable
`kind`. A connection opens with the token and then `hello`
([Versioning and `hello`](#transport-discovery-and-the-token)).
`PROTOCOL_VERSION` and every request and response type are defined once
in `kyubi-automation-proto`, with schemars schemas, so a type that
changes on one side changes on the other in the same build. Every change
to a request or response type, an added field included, bumps
`PROTOCOL_VERSION` (the owner's rule, 2026-12-06; the schema snapshot
test enforces it). A request line is capped at 1 MiB and a response line
at 64 MiB (sizes proposed); a longer line ends the connection with a
`TooLarge` error instead of being buffered without bound. Screenshots do
not cross the socket at all ([`screenshot`](#subcommands)). The protocol
carries no MCP framing, so MCP's revision negotiation does not apply,
and [Q93](open-questions.md#settled-by-a-test-or-prototype), which asked
which MCP revision clients negotiate, is moot since D25.

**How `kyubi-ctl` finds an instance** (proposed). The app's lifetime is
independent of `kyubi-ctl`'s, because no `kyubi-ctl` process stays up
between calls:

- **Instance roots.** `launch --fixture <name> [--instance <name>]`
  creates the isolated root at
  `<fixture parent>/<worktree>/<fixture>-<instance>/`. The fixture
  parent is a per-user directory under the local data directory
  (`%LOCALAPPDATA%` on Windows), never inside the repository
  ([Discovery file](#transport-discovery-and-the-token)). `<worktree>`
  is a short hash of the workspace root `kyubi-ctl` was built from,
  recorded at build time. The instance name defaults to `default`. The
  fixture name is the scenario's, from `e2e/scenarios/<name>.toml`.
  Keying by worktree keeps two worktrees apart, and keying by instance
  keeps two agents in one worktree apart, so the skill tells every agent
  to pass an `--instance` name of its own whenever other agents may
  share the worktree. Two agents that both leave it out still share the
  `default` instance.
- **Choosing the root.** Every other subcommand accepts the same
  `--fixture` and `--instance`, or `--data-root <dir>` for a root given
  directly, and `--pid` to pick one process within the chosen roots.
  Giving both `--fixture` and `--data-root` is a usage error. A flag
  beats `KYUBI_DATA_ROOT` in a development shell
  ([D26](architecture.md#decision-records)), which beats the bare scan.
  With none of them, `kyubi-ctl` considers only live instances under the
  current worktree's fixture roots, uses the only one, and fails with
  `AmbiguousInstance` naming the candidates if there are several, so an
  agent whose shell calls share no environment can still run bare
  subcommands while one instance is up.
- **Liveness.** `kyubi-ctl` reads `<data root>/automation/<pid>.json`
  and judges whether its instance is alive from kyubi's single-instance
  lock on `<data>` ([D790](architecture.md#decision-records)), not from
  the process ID, which Windows reuses quickly. If a non-blocking
  attempt to take the lock succeeds, no kyubi holds it: `kyubi-ctl`
  releases it at once and removes the file as stale, tolerating another
  `kyubi-ctl` having removed it first. A kyubi starting at that moment
  retries its own lock for a short time, so a probe cannot make it fail.
  Built 2026-12-23. `launch` and `fixture reset` wait for the lock as
  well before they replace an instance that was asked to quit, since it
  holds it until its accounts have ended.
- **`launch`** starts the app detached
  ([How `launch` detaches](#subcommands)), polls for its discovery file
  and a successful `hello`, prints its JSON and exits, leaving the app
  running for the next subcommand.

### Gating: dev builds only

**Decided** in [D19](architecture.md#decision-records) ("dev-only",
"opt-in at run time" and "harness homeservers only", rules D25 keeps,
with the `--automation` flag in place of D19's `KYUBI_AUTOMATION=1`) and
[D26](architecture.md#decision-records) (the data-root override); the
mechanics below are this document's and proposed.

- **Cargo feature.** `kyubi` has an `automation` feature that pulls in
  `kyubi-automation` as an optional dependency and enables GPUI's
  `test-support` (needed for `render_to_image`). Release builds never
  enable it.
- **Compile guard.** `kyubi-automation` contains
  `#[cfg(not(debug_assertions))] compile_error!("kyubi-automation is dev-only");`.
  Automation builds use the `dev` profile, or `automation-opt`, which
  inherits `release` with `debug-assertions = true`.
  `e2e/harness/automation-build.sh` (`just automation-build`) builds
  `kyubi --features automation` and copies the binary at once to
  `target/kyubi-ctl/bin/<profile>/`, where `launch` takes it, so a later
  plain `cargo build` or `cargo run`, which writes `target/debug/kyubi`
  without the feature, never replaces the binary `launch` starts.
  `kyubi-decoder` and `kyubi-player` are built and copied with it, and
  `launch` puts them beside the copy that runs, since kyubi starts them
  from its own directory (D850, D851). A kyubi without the first shows
  no received picture, and without the second plays nothing: a plain
  `cargo build` at the root makes all three, `cargo build -p kyubi` only
  one. Cargo's `--artifact-dir`, which would copy artifacts elsewhere,
  is unstable (`cargo build --help` on the installed toolchain,
  2026-11-29). *Changed 2026-12-02:* the automation builds used a
  dedicated profile, `automation-dev`, which kept the binary apart by
  building every dependency a second time under `target/automation-dev/`
  (7 GB on 2026-12-02); building under `dev` and copying shares them
  with the other dev builds. `automation-opt` keeps its own directory,
  because it is built only on request. No profile is named `automation`,
  because `target/automation/` would then be Cargo's directory;
  `kyubi-ctl`'s own files live in `target/kyubi-ctl/`
  ([Where `kyubi-ctl` writes](#subcommands)).
- **Release artifacts are built with `-p kyubi` only.**
  `kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl`, `kyubi-e2e`
  and `kyubi-e2e-peer` are workspace members, which has two
  consequences. Any `cargo build`, `check` or `clippy` with
  `--release --workspace` stops at the compile guard. And Cargo unifies
  features across all the members one command selects, so a
  `--workspace` build compiles `kyubi` against the `test-support` and
  `testing` variants of the dependencies it shares with the dev crates.
  The reviewer reproduced both in a scratch workspace on Cargo 1.90;
  they have not been re-run on the 1.100.0 toolchain installed under
  [Q3](open-questions.md#for-the-user). So the release job builds with
  `cargo build --release -p kyubi`, and the workspace's
  `default-members` lists only shipping crates, so a bare `cargo build`
  at the root builds the shipping set. `--workspace` ignores
  `default-members`, so recipes that pass it (`just clippy`,
  `just test`) run in debug and never produce an artifact that ships.
- **CI proof that the release binary lacks it.** The release job (a)
  asks Cargo for `kyubi`'s dependency graph and features under the
  release feature set and fails if any dev crate is in it
  (`kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl`,
  `kyubi-e2e`, `kyubi-e2e-peer`) or wiremock, or if any of `gpui-pre`'s
  `test-support`, `gpui-pre-platform`'s `test-support` or matrix-sdk's
  `testing` is enabled. One way is
  `cargo tree -p kyubi -e normal,features`, filtered (an unchecked
  sketch; the exact invocation is settled with the first workspace).
  `cargo tree -i` reports an absent package with the same exit code as
  any other error, so the check parses output rather than trusting the
  exit code. (b) searches the built release binary for a sentinel string
  and fails if it is present. The sentinel is not a `#[used]` static:
  the Rust reference says `#[used]` keeps a static in the object file
  "excluding final binaries" and that "the linker, however, is still
  free to remove it" (`src/abi.md`, read 2026-11-29). Instead the
  endpoint's `hello` response carries the sentinel in its `build_id`, so
  the string is reachable from code that always runs whenever the
  endpoint is compiled in. Both checks run on every platform's release
  artifact. **Positive control:** the same job runs both checks against
  an automation build and fails unless *both find* the crate, the
  features and the sentinel, so a broken check cannot pass vacuously,
  the same rule as the lint canaries. *Built, 2026-12-03:*
  `just release-check` (`scripts/release-check.py`) reads
  `cargo tree -p kyubi -e normal --format '{p}|{f}'`, which lists each
  package once with the features enabled on it; the `-e features` tree
  sketched above omitted `gpui-pre-platform`'s `test-support` node under
  `--features automation` (seen 2026-12-03), so it is not used. It fails
  on any dev crate or wiremock in the graph, on kyubi's `automation` or
  `automation-tcp` feature, and on any package with a `test-support` or
  `testing` feature. Then it builds `cargo build --release -p kyubi` and
  fails if the binary holds the sentinel, which it reads from
  `kyubi-automation-proto`'s source. The controls: the matcher must find
  `kyubi-automation`, `kyubi-automation-proto`, kyubi's `automation` and
  `gpui-pre-platform`'s `test-support` in
  `-p kyubi --features automation`, and `kyubi-ctl`, `kyubi-e2e`,
  `kyubi-e2e-peer`, wiremock and matrix-sdk's `testing` in the dev
  crates' own graph (an automation build of `kyubi` reaches none of
  those), and the automation binary in `<target>/kyubi-ctl/bin/dev/`
  must hold the sentinel; the script runs `just automation-build` when
  that binary is missing. On 2026-12-03 the graph checks and every graph
  control passed locally (`--no-build`); the release build did not
  finish, because the disk filled while other builds ran beside it, so
  the binary scan has not run yet. On 2026-12-14 the graph checks passed
  again, and the build did not finish: it ran out of memory beside two
  other builds, and a slower retry ran out of time
  ([TODO.md](../TODO.md), "The release-artifact check's local run").
- **Runtime opt-in, harness only.** Even in a dev build, the endpoint
  starts only when all of these hold: kyubi was started with
  `--automation` (D25); a data-root override is in effect, so the
  configuration, data and cache directories point at one isolated
  directory; the root carries a harness file
  ([Test-account control](#test-account-control)); and every account
  already stored in the root is on that file's allowlist. These are the
  conditions under which kyubi selects the fixture credential store and
  passes the harness allowlist (below), so the endpoint never runs
  beside the OS keyring or an empty allowlist, and an automation session
  never holds an account on a real homeserver. Without the last two
  conditions, a dev build started with `--automation --data-root <dir>`
  on a portable profile holding real accounts, which D26 makes a
  supported use of `--data-root`, would serve those accounts to the
  endpoint. Whether the endpoint may start is computed from plain data
  (the build kind, the flags, whether the harness file exists, its
  allowlist, and the stored accounts' homeservers), so it is a
  `kyubi-core` decision under [D15](architecture.md#decision-records),
  proved never to start the endpoint with an empty allowlist or with a
  stored account outside it. A homeserver is on the list by its scheme,
  host and port, as the network policy compares them, so
  `http://127.0.0.1:20123/` is on a list that holds
  `http://127.0.0.1:20123` (AG-1). The stored accounts are those the
  root held when kyubi started: a registry in a root with a harness
  file, whose key is not in the fixture store, is neither read as empty
  nor moved, and the start is refused (ST-18). When it refuses, kyubi
  exits with the reason on stderr, which `launch` reports
  ([How `launch` detaches](#subcommands)). It refuses the user's default
  directories by the same rule, since they carry no harness file.
  `kyubi-ctl launch` passes `--automation` and `--data-root`, creates
  roots only under its per-user fixture parent, and writes a harness
  file only into roots it created there, so `kyubi-ctl` never plants one
  in a user's profile.
- **The data-root override** ([D26](architecture.md#decision-records),
  which answers [Q83](open-questions.md#for-the-user)).
  `--data-root <dir>` points the configuration, data and cache
  directories into one directory in every build. Development builds also
  read `KYUBI_DATA_ROOT`, so scripted runs can set it. The flag beats
  the variable. `kyubi-ctl launch` passes the flag and removes
  `KYUBI_DATA_ROOT` from the child's environment, so a value left in an
  agent's shell cannot redirect the app it starts. Release builds accept
  only the flag, never the environment variable, so nothing can redirect
  them quietly, and while an override is in effect they show a visible
  "portable data root" indicator. Choosing the directories is a
  `kyubi-core` decision ([D15](architecture.md#decision-records)) whose
  inputs are the platform defaults, the flag, the environment value
  where allowed and the build kind, so both rules are among the
  properties proved for it rather than tested: in a release build the
  environment value never changes the result, and every result that uses
  an override sets the indicator. A release build given `--data-root`
  gets a portable profile only: none of the test-only behaviours below.
- **The fixture credential store.** Automation runs and leak run 1 keep
  their credentials in a file-backed fixture store inside the isolated
  data root, behind the trait `kyubi-matrix` uses for the keyring. It
  holds the D14 store keys and the fixture accounts' tokens, all for
  synthetic accounts on the harness, never the OS keyring. A store that
  lived only in memory would lose the D14 keys when the process exits,
  so every relaunch in [the agent loop](#the-agent-loop) would need a
  fresh login and a new device and would lose the encrypted history.
  kyubi selects the fixture store under the same conditions as the
  harness allowlist
  ([Harness homeservers](#harness-homeservers-and-the-https-rule)),
  which D26 keeps dev-only: `debug_assertions`, the data-root override
  and a harness file in the root. A release build never selects it, with
  or without `--data-root`. That lets leak run 1 use it without the
  automation feature. The endpoint requires the same conditions and more
  (above), so it never runs beside the OS keyring.
  *Built, 2026-11-30 (M2):* the trait is
  `kyubi_matrix::storage::SecretStore`, and the fixture store is
  `FileStore`, compiled only with `debug_assertions`. It keeps one file
  per entry in a directory the caller names (`acct-<uuid>.store-key`,
  `acct-<uuid>.session`, `app.state-key`), each written atomically.
  Since M2's app wiring (2026-11-30), `kyubi` selects it when
  `kyubi_core::storage::choose_secret_store` answers `FixtureFile`
  (ST-3), and passes the harness file's allowlist to `policy_check`
  exactly then. No test or harness run writes to the OS keyring under
  `kyubi`; the one opt-in real-keyring test uses its own service,
  `kyubi-test-q37`, and deletes its entries.
- **Side effects of `test-support`.** Enabling
  `gpui-pre-platform/test-support` pulls in proptest, postage,
  futures-concurrency and web-time. The executor still picks the
  platform scheduler when the dispatcher is not a test dispatcher, so
  runtime scheduling is expected to be unchanged (checked in source for
  the cfgs, inferred for behaviour;
  [Q96](open-questions.md#settled-by-a-test-or-prototype)).

### Transport, discovery and the token

**Decided** in D19 and kept by D25: a per-user local socket, a token
from an owner-only discovery file, and a peer-credential check. The
mechanics below are proposed.

- **Library:** interprocess 2.4.10 (2026-11-25, 0BSD OR Apache-2.0;
  [crates.io](https://crates.io/api/v1/crates/interprocess)). tokio's
  named-pipe server sets a custom security descriptor only through
  `pub unsafe fn create_with_security_attributes_raw` (tokio 1.54.1,
  `src/net/windows/named_pipe.rs`), which the workspace's `unsafe_code`
  lint refuses ([Lints](#2-lints)). interprocess builds the descriptor
  safely with `SecurityDescriptor::deserialize` from an SDDL string, and
  its pipe listener sets `FILE_FLAG_FIRST_PIPE_INSTANCE` and
  `PIPE_REJECT_REMOTE_CLIENTS` (interprocess 2.4.10,
  `security_descriptor/owned.rs` and `listener/create_instance.rs`, read
  2026-11-29).
- **Windows:** a named pipe `\\.\pipe\kyubi-automation-<pid>-<random>`,
  created through interprocess with an SDDL descriptor that admits only
  the current user's SID, as the first pipe instance, rejecting remote
  clients. The exact SDDL string is settled at implementation time.
- **Linux and macOS:** a Unix socket inside a freshly created directory
  with mode 0700, under `$XDG_RUNTIME_DIR` or a per-user temporary
  directory. The directory, not the socket's own mode, keeps other users
  out. interprocess's listener `mode()` returns `Unsupported` on every
  platform except Linux, Android and FreeBSD, macOS included, because
  `fchmod` before `bind` is not known to work there; a `chmod` after
  `bind` would be racy (`src/os/unix/c_wrappers.rs` and
  `local_socket.rs`, read 2026-11-29).
- **Peer credentials.** The token alone does not stop a process running
  as the same user (below), so the server also checks who connected: on
  Linux `SO_PEERCRED`, on macOS `getpeereid`, on Windows
  `GetNamedPipeClientProcessId` and the client's SID, and it accepts
  only a client running as the same user as the app. It cannot pin the
  client to one process: every `kyubi-ctl` subcommand is a new process,
  so there is no long-lived launcher whose process ID the app could
  accept alone. Whether interprocess exposes these checks without
  `unsafe` is [Q101](open-questions.md#settled-by-a-test-or-prototype).
- **Discovery file:** `<isolated data root>/automation/<pid>.json`,
  holding
  `{pid, started_at, fixture, instance, worktree, endpoint, token, protocol_version, build_id}`
  (the Emacs server-file pattern), where `started_at` is the app's start
  in Unix milliseconds. On Unix it is mode 0600 inside a 0700 directory.
  On Windows the `automation` directory gets the same owner-only,
  non-inheriting ACL that kyubi sets on `<config>`, `<data>` and
  `<cache>`
  ([privacy-and-security.md](privacy-and-security.md#file-permissions)),
  set by the same code before the endpoint starts, so a file created
  inside inherits only that directory's ACL and never one from above it:
  a repository outside `%USERPROFILE%` may carry an ACL that admits
  Authenticated Users (plausible, not checked). That keeps the ACL code,
  and its `unsafe`, with the code that already sets the directories'
  ACL:
  [implementation/rust.md, Unsafe and platform calls](implementation/rust.md#unsafe-and-platform-calls)
  puts it in `kyubi-platform` ([D35](architecture.md#decision-records),
  from [Q28](open-questions.md#for-the-user); built 2026-11-30: both
  `kyubi-automation` and `kyubi-ctl launch` set it through
  `kyubi_platform::set_owner_only`). The default isolated root lives
  under `%LOCALAPPDATA%`, not in the repository. The app writes the file
  under a temporary name in that directory and renames it into place, so
  a reader never sees a partial file. Every `kyubi-ctl` subcommand reads
  the file in the data root it is given
  ([How `kyubi-ctl` finds an instance](#shape)), and `launch` polls for
  it rather than reading the app's output.
- **Token:** 256 random bits, required in the first message even on a
  pipe, compared in constant time. It stops other users and stale
  endpoints. It does not stop a process running as the same user, which
  can read the owner-only discovery file; the research record says so
  ("any process running as the same user can drive the app while the
  endpoint is enabled",
  [research](research/testing-in-app-automation.md#5-risks)). The
  peer-credential check adds a second, independent check that the client
  runs as the same user, but it does not narrow trust below that user.
  The threat model is therefore: the endpoint is safe against other
  users and remote hosts, and trusts the user's own processes while it
  is enabled, which is why it is dev-only and opt-in.
- **Loopback TCP, only if needed** (containers, remote VMs): bind
  `127.0.0.1` only, never `0.0.0.0`, and require the token in the first
  line, as on the socket. TCP gives no peer credentials, so the token is
  the only check there. The protocol is not HTTP: the server closes any
  connection whose first line is not a well-formed token message, an
  HTTP request line included, so a web page in the user's browser that
  reaches the port cannot drive the app without the token. Neovim's
  documentation warns that localhost TCP sockets are less safe than
  named pipes, so TCP is never the default and is compiled out of
  leak-tier builds. It sits behind its own cargo feature,
  `automation-tcp`, which requires `automation` and is off by default,
  and the leak tier's build check fails if that feature is on. This
  non-HTTP protocol replaces D19's loopback HTTP with an `Origin` check,
  a rule that existed for MCP's HTTP transport.
- **Versioning and `hello`.** The first exchange after the token is
  `hello`, whose response carries `PROTOCOL_VERSION`, the `build_id`
  (with the release-check sentinel) and whether the automation session
  is a fixture automation session. The server rejects a client newer
  than itself, as Kitty does, and `kyubi-ctl` reports that as
  `ProtocolMismatch` with the hint to rebuild and relaunch. Every
  subcommand compares the `build_id` with the binary on disk
  ([Stale builds](#subcommands)), so an agent sees on every call that it
  is talking to a stale build.

**Threading.** The socket server runs on kyubi's tokio runtime. Each
request crosses to a GPUI foreground task over a channel and is answered
on a oneshot, so every GPUI call happens on the main thread
([architecture.md](architecture.md#runtimes-and-threads)).

### Subcommands

**Proposed**; D25 names the subcommands marked with it, and the rest are
this document's proposal. About fifteen fixed `kyubi-ctl` subcommands.
Generating one subcommand per GPUI action is possible, but kyubi will
have hundreds of actions and the list would change on every rename.
Actions are discovered lazily instead, through `actions` and `do`, as
Neovim, Dart's MCP server and egui_mcp do.

**The shell contract.** Every subcommand prints exactly one JSON object
on stdout and nothing else there; diagnostics go to stderr. Errors have
the shape `{error: {kind, message, ...}}`, and the exit code says what
the caller should do next:

- **0**: success.
- **1**: the app or the harness refused or failed the request. Kinds
  include `NotFound`, `ActionArgsInvalid` (the JSON arguments did not
  build the action), `NotAvailable`, `Timeout`, `SettleTimeout`, `Busy`,
  `TooLarge` and `NotFixtureSession`.
- **2**: a usage error, so the caller fixes the command. `kyubi-ctl`
  parses its arguments with clap's `try_parse` and prints clap's error
  as `{error: {kind: "Usage", message}}` on stdout, instead of clap's
  default of text on stderr; `--help` prints `{help: "<text>"}`.
- **3**: no usable instance or build, so the caller launches or
  relaunches: `NoInstance`, `AmbiguousInstance` (with the candidates),
  `ProtocolMismatch`, `NotAutomationBuild`, `NoHarness`, `StaleFixture`,
  `CannotDetach` and `AppExited`.
- **Any other code**, such as 101 from a panic, means `kyubi-ctl` itself
  failed, and stdout may be empty or cut short.

Every response from the app carries `{revision, frame}` so the caller
can sequence calls. Every subcommand takes the instance options of
[Shape](#shape) (`--fixture`, `--instance`, `--data-root`, `--pid`). In
the review's run of 2026-11-29, just 1.59.0 passed a recipe's exit code
through unchanged, so the codes survive `just`.

**ASCII-only output.** On the review machine both pwsh 7.6 and Windows
PowerShell 5.1 decoded a native program's stdout with
`[Console]::OutputEncoding`, which was IBM437, so a UTF-8 `…é` captured
into a variable became mojibake, and `ConvertFrom-Json` kept the damage
without an error (2026-11-29). `kyubi-ctl` therefore writes ASCII-only
JSON: a custom `serde_json` formatter escapes every non-ASCII character
as `\uXXXX` (a surrogate pair above U+FFFF), and a test pins it. jq,
Nushell and `ConvertFrom-Json` decode the escapes, so fixture room
names, aliases and the truncation marker arrive intact in every shell.

**Arguments that survive the shell.** In the same run, arguments were
damaged on their way to a native program in three ways. A just recipe
that interpolates its arguments into `sh` re-split and unquoted them:
`'{"a":"b c"}'` arrived as `{a:b c}` and `'ctrl-k j enter'` as three
arguments, from pwsh 7 and from bash. MSYS bash, both Git Bash itself
and the `sh` that just runs recipes in on Windows, rewrote an argument
starting with `/`, such as the slash command `/me waves`, into a path
under the Git installation, even through a `[positional-arguments]`
recipe with `"$@"`. And Windows PowerShell 5.1 stripped the inner quotes
of a JSON argument, which pwsh 7.6 passed intact. So:

- JSON arguments and text can come from a file or stdin as well as argv:
  `do <action> --args-file <path>` (`-` for stdin), `type --file <path>`
  and `type --stdin`, all read as UTF-8. That is the portable form, and
  the skill uses it for anything with quotes, spaces, a leading `/` or
  non-ASCII text. Non-ASCII in JSON may be written as `\u` escapes,
  which no shell or code page can damage.
- The skill runs the built binary at its fixed path, not through `just`
  ([How agents find it](#subcommands)).
- The skill states that Windows PowerShell 5.1 is unsupported for JSON
  on argv, and that Git Bash needs `MSYS_NO_PATHCONV=1` for an argument
  that starts with `/`.

**Timeouts.** Every subcommand that waits takes `--timeout <duration>`,
written with a unit (`500ms`, `30s`, `2m`), the one duration syntax for
every subcommand. The default is 30 s, below the two-minute limit common
in agent harnesses, so a stuck busy counter ends in a JSON `Timeout`
rather than in a killed process with no output. That covers `wait`,
`launch`'s wait for `hello`, `shutdown`, `peer`, and the settle wait of
`do`, `keys` and `type`. A mutating subcommand that dispatched its input
and then ran out of time while settling fails with `SettleTimeout` and
`{dispatched: true, settled: false}`, distinct from a `Timeout` before
dispatch, so a caller never retries a send that already happened.

**Stale builds.** `just automation-build` writes the build ID of each
binary it builds into a sidecar file beside it, and `launch` records in
the root which profile's binary it started. Every subcommand compares
the `build_id` that `hello` reports with that sidecar and adds
`"stale_build": true` to its output when they differ, so an agent that
rebuilt and forgot to relaunch sees it on every call.
*Changed 2026-12-03:* `hello`'s `build_id` is the sentinel and the crate
version, the same for every build, so the comparison is between the
sidecar now and the sidecar `launch` read: the sidecar holds the copied
binary's SHA-256, and `launch` notes it with the profile in
`<root>/launched.json`.

**Where `kyubi-ctl` writes.** Shadow binaries, screenshots and session
recordings go under `<target>/kyubi-ctl/` (`run/`, `screenshots/`,
`sessions/`), where `<target>` is the target directory `kyubi-ctl` was
built into (`CARGO_TARGET_DIR` at build time, or `target/` at the
workspace root), recorded at build time and never resolved from the
current directory, so a shell that has changed into a subdirectory
leaves no stray `target/` there. Every path `kyubi-ctl` prints is
absolute.

| Subcommand | Arguments | Backed by | JSON output and notes |
|---|---|---|---|
| `launch` (D25) | `--fixture <name>`, `--instance <name>`, `--profile dev\|automation-opt` (default `dev`), `--window minimized|background|shown` (default `minimized`), `--reports`, `--timeout` | `kyubi-ctl` | Builds nothing; building is `just automation-build`. Takes `kyubi` from `<target>/<profile>/` and fails with `NotAutomationBuild` unless the binary contains the endpoint's sentinel ([Gating](#gating-dev-builds-only)). Fails with `NoHarness` or `StaleFixture` as [Test-account control](#test-account-control) describes. Shuts down the instance already running on the same root (same worktree, fixture and instance): that is the relaunch, the one case in which `launch` replaces an instance, and the output's `replaced` field names the process it stopped. Copies the binary to a shadow path under `<target>/kyubi-ctl/run/`, writes the harness file into the root, and starts the copy detached (below) with `--automation`, `--data-root <root>` and no `KYUBI_DATA_ROOT`. On Windows a running `kyubi.exe` cannot be overwritten, so the shadow copy keeps `cargo build` free to replace the built binary (plausible, not tested). `--window` passes the same option to `kyubi`, which accepts it only with `--automation`. `minimized` opens the window without focus and minimizes it at once, so a session never comes to the front: it sits on the taskbar, and actions, keystrokes, snapshots and screenshots work as when shown. `background` shows it without activating it, and `shown` is a normal start. GPUI's `WindowOptions` gives `show` and `focus`, and `Window::minimize_window` minimizes (gpui-pre 0.3.14, read 2026-11-30). A window never shown at all is not offered: its screenshot is 1x1, because GPUI sizes the drawing surface on the first normal show ([Q86](open-questions.md#settled-by-a-test-or-prototype)). Prints `{pid, data_root, instance, build_id, started_at, fixture_session, replaced}` |
| `stall` | `<time>` | `Request::Stall`, at most 30 seconds | Blocks the app's main thread, as a defect that freezes the window would, and returns once it goes on. With `launch --reports` kyubi then writes a report of the freeze (D1160); without it `launch` turns reports off (`--set advanced.logs.reports=false`), since a debug build on a busy machine can stop for seconds and the notice would take the status bar. Prints `{stalled_ms}` |
| `shutdown` | | the app | Asks the app to quit and waits for its process to exit. Prints `{pid, exit_code}` |
| `actions` (D25) | `--available`, `--filter <text>`, `[<name>]` | `all_action_names`, `action_documentation`, `action_schema_by_name`, `Window::available_actions`, `highest_precedence_binding_for_action` | Per action: name, doc, argument JSON Schema (or none), current binding, available now. With a name, that action alone. Kyubi's `nvim_get_api_info` |
| `do` (D25) | `<action> [<json args>]`, `--args-file <path>` (`-` for stdin), `--panel <ref>`, `--no-settle`, `--timeout` | `build_action`; `Window::is_action_available` without `--panel`, `Window::is_action_available_in(action, focus_handle)` with it; then `Window::dispatch_action` or the panel's `FocusHandle::dispatch_action` | `Window::dispatch_action` defers and targets the focus in the *rendered* frame, so the app pre-checks availability, and draws a frame first, since a background window may not have drawn since the last edit moved focus and the action would miss the new group (seen 2026-11-30). `is_action_available` checks only the rendered focus path, so with `--panel` the check uses `is_action_available_in` on that panel's `FocusHandle` (gpui-pre 0.3.14 `window.rs`, read 2026-11-29). The reply comes after the next frame and then idle ([Waiting for idle](#waiting-for-idle)) and carries `revision_changed: bool`, so an action that changes nothing still returns. Errors: `NotFound`, `ActionArgsInvalid` (from `build_action`), `NotAvailable{context_stack}`, `SettleTimeout{dispatched, settled}`, and `Refused` or `Failed` with the status line's text when this action itself was refused or did not succeed, read before any task runs, so never an earlier action's text, a success or a later answer (2026-12-15). The text can name an account or a file, so it crosses the socket only under a permit for `StatusText` ([D25](architecture.md#decision-records)); without one the same code comes with a fixed sentence (AG-8) |
| `keys` (D25) | `"ctrl-k j enter"`, `--no-settle`, `--timeout` | `Keystroke::parse_with_os(stroke, os)` and `Window::dispatch_keystroke` per stroke, through the real keymap. `Keystroke::parse` takes `&'static str`, and its doc comment says to use `parse_with_os` for dynamic input (gpui-pre 0.3.14 `platform/keystroke.rs`) | Which strokes matched bindings and whether a multi-stroke sequence is pending |
| `type` | `"<text>"`, `--file <path>`, `--stdin`, `--no-settle`, `--timeout` | one `Keystroke { key, key_char: Some(..) }` per character through `Window::dispatch_keystroke`. No public live API reaches the input handler directly: `dispatch_keystroke` first dispatches `KeyDown` through the keymap and calls the input handler's `dispatch_input` only if the key propagates (gpui-pre 0.3.14 `window.rs`) | For the composer and text fields. A single-key binding fires unless the input's key context consumes it, so a view test asserts that `j` and `k` typed into the composer are inserted, not bound |
| `snapshot` (D25) | `--root <ref>`, `--depth <n>`, `--format aria\|json`, `--only tree\|layout\|focus`, `--panel <ref>`, `--unredacted` | kyubi's view models ([below](#the-semantic-snapshot)); `kyubi-core`'s regions, layout trees and link graph; the core's focused panel, `Window::context_stack`, pending input and modal state | The default view for agents, in three parts. `tree`: the semantic snapshot. `layout`: centre and docks, splits and tab groups, panel views, target and filter links, the focused panel; no well-formedness field, because `wf` is a `pub open spec fn`, erased in a plain build, and `Layout`'s type invariant already makes every value well formed ([D8](architecture.md#decision-records), [verification.md](verification.md)). `focus`: like `nvim_get_mode` with its blocking flag, it tells the agent when a dialog or prompt is waiting, with `native_dialog: true` for a native one the automation build did not replace ([Native dialogs](#native-dialogs)). `--panel` prints one panel's view model as JSON instead: a timeline's loaded rows, selection and scroll anchor, a room list's entries, filter and target, with its context as automation aliases. With `--format aria` the tree is a string field of the JSON object, so the shell contract holds for every format. `--unredacted` only in a fixture automation session |
| `find` | `<text>`, `--role <role>` | the snapshot | Cheap lookup returning refs, like Playwright MCP's `browser_find` |
| `wait` (D25) | `idle`, `text <text>`, `gone <text>`, `focus <ref>`, `layout <pattern>`, `action <name>`, `account <alias> <state>`, `revision <n>`; `--timeout` | the idle engine ([below](#waiting-for-idle)) | `{matched, waited_ms, revision, frame}`; exit 1 with `Timeout` when the condition is not met in time |
| `screenshot` (D25) | `[<file.png>]`, `--window <ref>` | `Window::render_to_image()` ([below](#screenshots-per-os)) | The PNG does not cross the socket, where a 4K window's image would be one line of tens of megabytes: the app writes it into `<data root>/automation/screenshots/`, inside its own owner-only root, and returns the path, and `kyubi-ctl` moves it to the file given, or under `<target>/kyubi-ctl/screenshots/` when none is given, so the app writes no file outside its data root. Prints `{path, width, height, frame}`; the agent opens the file with its own image reader. Fixture automation sessions only |
| `logs` (D25) | `--since <seq>`, `--level`, `--target`, `--event`, `--show <field>...` | the in-memory ring buffer, fed by the logging layer after the redactor ([privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor)) | Follows [D22](architecture.md#decision-records). By default it prints the outline that `kyubi logs` prints: per record its sequence number, time, level, target, event name, and the names and JSON types of its span fields and fields, with no values, not even redacted ones. `--show` adds the stored, redacted values of the named fields only. Every automation session is a fixture automation session ([Gating](#gating-dev-builds-only)), so the values are synthetic, and the core's reveal decision that allows `--unredacted` ([Redaction and the D16 review](#redaction-and-the-d16-review)) also allows `--show`. The session recording keeps every `--show` with its field names, like any other call |
| `fixture` | `load <scenario>`, `login <user>`, `remove <account>`, `reset` | `kyubi-ctl` and the harness | [Test-account control](#test-account-control) |
| `peer` (D25) | `<peer> send\|wait\|wait-file\|react\|invite\|join\|leave\|verify\|cross-sign ...` | `kyubi-e2e-peer` in the `kyubi-ctl` process | [Test-account control](#test-account-control) |
| `a11y` (D25) | `dump`; `find <selector>`, `press <selector>`, `focus <selector>`, `set-value <selector> <text>`, `increment <selector>`, `decrement <selector>` | `dump`: `Window::debug_a11y_tree_json()` through the app. The rest: xa11y in `kyubi-ctl`, scoped to kyubi's process ID | [The OS accessibility channel](#the-os-accessibility-channel). `dump` goes through the snapshot's redaction and returns a clear error while AccessKit is inactive; `kyubi-ctl` first attaches through xa11y, which activates it ([Q87](open-questions.md#settled-by-a-test-or-prototype), answered 2026-12-03). `find`, `press`, `focus`, `set-value`, `increment` and `decrement` read the OS tree, which bypasses that redaction, so they work in fixture automation sessions only. `increment` and `decrement` step a numeric control such as a split divider by its own step (UIA `RangeValue.SetValue` of its value plus or minus its small change, which UIA refuses on a divider until [Q314](open-questions.md#waiting-on-upstream); AT-SPI's `increment` action or its Value interface) |
| `replay` | `<file>.jsonl`, `--stop-on-diff` | `kyubi-ctl` | Runs a recorded session's subcommands in order and prints, per step, whether the response matched the recording. Reliable while the recorded calls refer only to objects the scenario names, whose aliases are the same in every seed ([The semantic snapshot](#the-semantic-snapshot)) |

**How `launch` detaches** (proposed). A detached child that inherits its
parent's stdout keeps a capturing pipe open. In the review's run of
2026-11-29, capturing the output of a parent that spawned a four-second
child with inherited stdio took four seconds in Git Bash and in pwsh,
and no time with the child's stdio ignored. Rust's `Command` inherits
stdio by default, so `launch` would hang `$(kyubi-ctl launch)`, a
PowerShell assignment, an agent harness or a CI step until kyubi exits.
Piping the child's stdout and reading one line instead would close the
pipe when `launch` exits, and a later `println!` in kyubi would then
panic, because `print!` panics when writing to stdout fails. So:

- `launch` starts the app with stdin null and stdout and stderr
  redirected to `<data root>/automation/app.log`, and learns the
  endpoint only from the discovery file.
- On Windows it passes
  `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`
  through `CommandExt::creation_flags`, so a harness that runs commands
  in a job object that kills its processes on close, or that sends
  Ctrl-C to the console's process group, does not take kyubi down with
  the command (inferred, not tested). If the job forbids breakaway,
  process creation fails and `launch` reports `CannotDetach`. On Unix it
  starts the app in a process group of its own
  (`CommandExt::process_group(0)`).
- While it waits, `launch` watches the child. If the child exits before
  `hello` succeeds, for example because the start gate refused the root,
  `launch` fails at once with `AppExited`, the exit code and the path of
  `app.log`, instead of waiting for the timeout.
- A test asserts that `$(kyubi-ctl launch ...)` returns within a few
  seconds of `hello`, from Git Bash and from pwsh.

**Session recording** (proposed). Every subcommand appends its arguments
and its JSON output to a recording named after the app instance it
talked to,
`<target>/kyubi-ctl/sessions/<fixture>-<instance>-<started_at>.jsonl`,
where `started_at` is the discovery file's Unix milliseconds; an ISO
8601 time would contain `:`, which Windows file names cannot. Each
append takes a lock on the file, so a background `peer` call and a
foreground call never interleave lines. Every automation session is a
fixture automation session, so recordings hold only synthetic data. A
relaunch starts a new file. `kyubi-ctl replay` runs the same file from a
shell, which is how a recorded agent session becomes the starting point
for a permanent test
([The agent loop](#the-agent-loop)).
*Built, 2026-12-03:* each line is `{args, exit, output}`, the arguments
without the options that choose the instance, so `replay` runs them
against the instance its own options choose. It compares the exit code
and the output with times, counters, process IDs, build IDs and paths
removed, prints `{matched, steps}`, and on a difference exits 1 with
`ReplayMismatch` and each step's two outputs. Replayed calls are not
recorded again. A root given with `--data-root` names its recording
after the root's directory. The rest of what M6 built of this table
(`find`, `snapshot --format aria` and `--panel`, `fixture load` and
`reset`, peer state and `react`, the settle of `do`, `keys` and `type`)
and what is left are listed in [TODO.md](../TODO.md) under the
automation endpoint. *Built, 2026-12-06 (protocol 7):* every reply the
app sends from its main thread is a `Reply` with `at: {revision, frame}`
beside the response, and `kyubi-ctl` adds `revision` and `frame` to its
output when the output has none of its own; `frame` counts the
workspace's renders, since GPUI exposes no frame counter. `actions`
gives each action its argument schema (`action_schema_by_name`), the
binding that runs it from the focused element
(`highest_precedence_binding_for_action` on an action built without
arguments, so none for one that needs arguments) and `available`
(`Window::available_actions`, read after a frame); `--available`,
`--filter` and a name narrow it in `kyubi-ctl`. `do --panel <ref>` sends
the panel's `PanelId`; the app refuses with `NotAvailable` when the
panel is not drawn (`FocusHandle::is_rendered`) or
`is_action_available_in` says its path lacks the action, and otherwise
dispatches through the panel's `FocusHandle`. `snapshot --root`,
`--depth` and `--only tree|layout|focus` narrow the semantic tree in
`kyubi-ctl`; `focus` lists the dialogs the panels hold open, and
`blocking` while one waits. `wait` takes every condition of the table.
`--pid`, `KYUBI_DATA_ROOT` and the bare scan choose the instance in the
order above; the scan judges an instance live when it holds its data
directory's lock (D790) and its endpoint answers `hello`.
*Specified, 2026-12-07:* where a call's root comes from, which discovery
file of a root it uses, what the scan chooses, the `wait` conditions and
`blocking` are decisions over plain data and so `kyubi-core`'s
([verification.md, kyubi-ctl's decisions](verification.md#35-kyubi-ctls-decisions)),
and `kyubi-ctl` asks the core for each since 2026-12-07. One reading
changed what was built: `blocking`, and the dialogs `focus` lists, count
only a dialog that stands under a panel. `just ctl` and `just dev-run`
exist. Two T1b tests drive these against the harness
(`gui::with_kyubi_ctl_alone_a_room_is_opened_and_a_message_read_back`,
`gui::with_a_reset_instance_a_recorded_session_replays`), and the gui
tier runs its tests one at a time, in name order, without stopping at
the first failure. The `gui-order` tier (2026-12-13, run only when
named; `gui-linux` runs it after the gui tier) starts a server of its
own and runs the kyubi-ctl test, then the key-pool test alone, as two
nextest runs recorded as `gui-order-ctl` and `gui-order-pool`: the other
order than the tier's, for the seeded users that both log in.

Dev-only fault hooks (drop the network, stall the helper, simulate a
token expiry) may be added as ordinary actions in a `dev::` namespace
compiled only with the feature, so they appear in `kyubi-ctl actions`
like any other action.

**How agents find it** (planned). A shell command needs no registration
with an agent harness. A skill tells agents that `kyubi-ctl` exists and
how to use it, once it does (D25). `just automation-build` builds
`kyubi-ctl` under the `dev` profile together with kyubi, and the skill
and the recipes run the binary at its fixed path,
`<target>/debug/kyubi-ctl` (`.exe` on Windows), never through
`cargo run` or `just`. A Cargo freshness check on every call would wait
on the build directory's lock during a concurrent build, and a recipe
that passes arguments through `sh` damages them
([Arguments that survive the shell](#subcommands)). When the binary is
missing, as on a fresh clone, the skill says to run
`just automation-build`. Cargo rewrites `kyubi-ctl` only when its own
sources or dependencies change, but on Windows that rewrite fails while
a background call such as `peer ... verify` still runs the executable,
so an agent waits for its background calls before a rebuild that touches
`kyubi-ctl`. `just ctl <args>` remains a convenience for people: it runs
the existing binary without building, passes the arguments with
`[positional-arguments]` and `"$@"`, sets `MSYS2_ARG_CONV_EXCL='*'` so
MSYS leaves them alone, and fails with "run `just automation-build`"
when the binary is absent.

### The semantic snapshot

**Proposed.** The agent's primary view of the window is text that kyubi
builds from its own state, not from pixels and not, by default, from the
AccessKit tree.

- **Source.** A `Snapshot` trait on each panel's view model returns
  nodes `{ref, role, name, value?, states[], children}`. The workspace
  walks the core's regions and trees and asks each panel. The same code
  runs inside `TestAppContext`, so golden snapshots of views are
  produced headlessly and deterministically
  ([Snapshot tests](#6-snapshot-tests)).

- **Where the hooks live.** Because the same code runs in view tests,
  the `Snapshot` trait, the state revision and the busy counter
  ([Waiting for idle](#waiting-for-idle)) exist in every build, not only
  behind the `automation` feature. Feature crates cannot depend on
  `kyubi-ui` ([architecture.md](architecture.md#crate-map)), so the
  trait lives in `kyubi-feature-api`, the revision in `kyubi-ui`, and
  the busy counter in `kyubi-ui` and `kyubi-matrix`. `kyubi-automation`
  only reads and serves them.

- **Format.** Playwright's ARIA snapshot YAML, `- role "name" [attr]`,
  which agents already read well:

  ```text
  - window "kyubi" [focused-panel=panel:timeline#2]
    - dock "left" [ref=dock:left]
      - panel "Rooms" [ref=panel:rooms#1] [target=group#3]
        - option "room r7" [selected] [unread=3] [account=acct:1]
    - region "centre"
      - panel "Timeline" [ref=panel:timeline#2] [focused] [account=acct:1] [room=room:r7]
        - article "msg e12" [from=user:u2] text="(redacted, 42 chars)"
  ```

- **Refs are stable and semantic** (`panel:timeline#2`, `room:r7`,
  `msg:r7/e12`). Matrix room IDs, user IDs, event IDs and `acct-id`s are
  mapped to automation aliases, so no identifier reaches the agent. In a
  fixture automation session the aliases come from the scenario's own
  names in `e2e/scenarios/<name>.toml` (`room:general`, `user:peer-a`),
  so a recorded session replays (`kyubi-ctl replay`) against a fresh
  seed of the same scenario and the agent can match a ref to a scenario
  room. Objects the scenario does not name, such as a room created
  during the session, get aliases numbered in discovery order that hold
  only for that automation session.

- **Profiles** (built 2026-12-22, protocol 49). `profiles` lists every
  profile there is by its number in this process, with what it is
  called, redacted like any name, its state (`shown`, `background`,
  `stopping`, `inactive`), how many accounts it has, its unread mentions
  while it is active, and whether connecting it would show an address
  that an active profile already uses. `switcher` says what the open
  profile switcher asks for and which profile is selected in it. The
  rest of the snapshot is the workspace shown
  ([D240](architecture.md#decision-records)).

- **Text truncation** at about 100 characters with an explicit marker,
  as egui_mcp does.

- **AccessKit as a second opinion.** When AccessKit is active,
  `kyubi-ctl a11y dump` returns GPUI's JSON dump (role, label, value,
  states and actions per node; element ID, view type and source location
  in debug builds). It goes through the same redaction, because labels
  contain room names and message text. A difference between the two
  views, such as a focused element with no node, is an accessibility
  bug.

### Waiting for idle

**Proposed.** A live app has no `run_until_parked`, so kyubi supplies
its own idle signal:

1. a **state revision** that every view-model and core-state mutation
   bumps (in `kyubi-ui`; see
   [where the hooks live](#the-semantic-snapshot));
2. a **busy counter** that kyubi's async layer raises and lowers around
   work the UI is waiting for: a send, a pagination, a media load, a
   login step, a debounced search. The sliding-sync long poll is *not*
   counted, because it is always in flight and the UI does not wait on
   it; the arrival of its response bumps the revision instead;
3. **frame settled**: an `on_next_frame` callback has fired after the
   last revision bump.

`kyubi-ctl wait idle` returns when the busy counter is zero, the
revision has not changed for 50 ms (configurable), and a frame has
rendered. *Built, 2026-12-03:* the app draws a frame before it answers
each `idle` poll, which stands for the `on_next_frame` callback: a
minimized window may get no frame of its own, and drawing explicitly is
what `do` and `screenshot` already rely on. Whether the polls show a
settled app is `kyubi-core`'s decision since 2026-12-05:
`kyubi_core::settle::Settle` is a synchronous step that `kyubi-ctl`
feeds each answer with the time it came back, and it says the app has
settled only when nothing was busy and both revisions were equal at two
polls at least the quiet period apart
([verification.md §33](verification.md#33-the-idle-settle-rule), IS-1 to
IS-6). Every mutating subcommand (`do`, `keys`, `type`) waits for the
next frame and then for idle by default (`--no-settle` turns that off),
and reports whether the revision changed; it never waits for a revision
bump, because an action that changes nothing would never produce one.
The endpoint forces reduced motion so animations do not keep the frame
busy. Time-based UI (typing timeouts, relative timestamps) reads the
injectable clock, which a dev build can freeze.

<a id="native-dialogs"></a>**Native dialogs.** An OS file picker or
native prompt lies outside the snapshot and outside `keys`, so an action
that opens one could leave every call that waits for a frame and idle
waiting until its timeout (inferred). The
[research record](research/testing-in-app-automation.md#2-prior-art-what-each-system-teaches)
recommends stubbing modal dialogs for this reason. kyubi opens native
prompts and path pickers only through one wrapper in `kyubi-ui`, and in
automation builds the wrapper shows an in-app stand-in that actions
drive like any other view: GPUI's custom prompt builder for prompts, and
an in-app path picker with a `dev::ChoosePath` action for pickers (both
inferred from upstream GPUI, not read in gpui-pre 0.3.14). Anything
still native sets `native_dialog: true` in the `focus` part of
`snapshot`.

### Screenshots per OS

**Proposed.** Screenshots exist for visual checks (theme, contrast,
layout at a glance), never as the only evidence.

| OS | Live window | Status | Fallback |
|---|---|---|---|
| Windows | `Window::render_to_image()` with `test-support`: DirectX renders the scene without presenting, copies to a staging texture, converts BGRA to RGBA. It rasterizes `rendered_frame.scene`, the last frame drawn, so the app calls `Window::draw` first, or the PNG can lag the snapshot by an edit (seen 2026-11-30) | Code read in source; a live, background window tested in M1 (2026-11-30); a minimized window tested 2026-11-30 (full-size, current PNG); a never-shown window gives a 1x1 image; occluded and rescaled windows untested ([Q86](open-questions.md#settled-by-a-test-or-prototype)) | `xcap` 0.9.11 (2026-11-28, checked on crates.io 2026-11-29) window capture (Windows 8.1 and later) through its `wgc` feature (below); whether it captures a hidden or minimized window is unchecked |
| macOS | `render_to_image()` through Metal | Code read in source; live use inferred ([Q86](open-questions.md#settled-by-a-test-or-prototype)) | `xcap` or ScreenCaptureKit, which need Screen Recording permission |
| Linux | no `render_to_image` in the X11 or Wayland window code | Not available | `xcap` on X11; on Wayland xcap marks window capture as not fully supported; in CI, `HeadlessAppContext` with the wgpu headless renderer and Mesa |

On Linux
`KYUBI_PICTURES=<folder> cargo test -p kyubi-ui --lib -- --ignored theme_picture_tests`
draws the whole window to picture files that way, in every bundled theme
or those `KYUBI_THEMES` names, with one room and with two. It shows no
window frame, and nothing of what the system draws behind a window.

`kyubi-ctl screenshot <file.png>` writes the full PNG to the file given,
or under `<target>/kyubi-ctl/screenshots/` when none is given, and
prints its absolute path and size; the agent opens the file with its own
image reader. Where `render_to_image` is unavailable, `kyubi-ctl`
captures the window with xcap by kyubi's process ID (proposed;
dependencies.md leaves xcap's owner open), after the same `hello` check
as the `a11y` driver, so the capture from outside the app keeps the
fixture-only rule. The fixture check covers kyubi's pixels, not another
window's, so the capture must read only kyubi's own window. xcap's
default Windows window capture tries `PrintWindow` and then falls back
to a `BitBlt` from the window's device context, which can copy whatever
covers the window, such as the developer's own chat client; its `wgc`
feature captures through Windows Graphics Capture, which reads the
window's own content (xcap `src/windows/capture.rs` and `gdi.rs` on the
master branch, read 2026-11-29, not at the pinned 0.9.11). So
`kyubi-ctl` enables `wgc` on Windows, and where it cannot capture a
window's own content it refuses unless kyubi's window is in the
foreground and uncovered. Pixels cannot be redacted, so screenshots are
allowed only in a
[fixture automation session](#redaction-and-the-d16-review).

### Test-account control

**Proposed.** `kyubi-ctl` owns the harness side of an automation
session:

- `kyubi-ctl fixture load <scenario>` seeds the running harness (or
  checks that `just e2e-up` did) and writes the fixture file (below).
  *Built:* without a flag it checks that the fixture file names the
  scenario and lists its users and rooms by alias; since 2026-12-13 (M6
  12C) `--seed` seeds `e2e/scenarios/<scenario>.toml` on the homeserver
  the fixture file names, with its registration token, under a new run
  ID, and writes the new fixture over the old one, so an instance
  launched on the old one then finds `StaleFixture`. Which of the two it
  does is the flag's, not a choice `kyubi-ctl` makes from the file, so
  no core decision is involved (D15). A fixture file must exist: the
  harness itself is `just e2e-up`'s, out of `kyubi-ctl`'s reach on
  Windows. The T1a test
  `scenarios::fixture_load_seeds_the_rooms_scenario_beside_the_running_one`
  seeds `rooms` beside `default`;
- `kyubi-ctl fixture login <user>` adds a fixture user as a kyubi
  account through the account-manager actions, so login itself is
  exercised; `kyubi-ctl fixture remove <account>` removes one, through
  the account manager's removal dialog (built 2026-12-07, M6 R6-A,
  tested against a fake endpoint). Since 2026-12-07, for a user the
  fixture holds a recovery key for, it then dispatches
  `account_manager::Recover` with the key and waits for the snapshot's
  account `recovery` to say `recovered` (or fails on `failed`), and its
  answer carries `recovery`. Since 2026-12-07 it records the account's
  `acct-id` for the user in the instance root, and a second
  `fixture login` of the same user, as after a relaunch that restored
  the account, finds it by the snapshot's account `id` (protocol 17) and
  only waits until it syncs;
- `kyubi-ctl peer <peer> send`, `react`, `invite`, `join`, `leave` and
  `verify` act as a scripted peer, by automation alias; built so far,
  with the fixture role and room name as arguments: `send` and `wait`,
  and since M5 (2026-12-02) `invite <room> <other role>`, which shares
  no history, and `join <room>`, after which the peer's device logs out;
  since 2026-12-13 `leave <room>`, which leaves as another client of the
  user would and then logs out the same way; since 2026-12-03
  `react <room> <text> --key <key>`, and each peer keeps its device in a
  peer store between calls (below), where before each call logged in a
  new device; since 2026-12-07 `verify <room> [<other role>]`, the
  peer's whole side of an emoji verification in one call
  ([kyubi-ctl.md](implementation/kyubi-ctl.md)), not yet run against a
  live instance;
- `kyubi-ctl fixture reset` stops this instance's kyubi, deletes its
  isolated data root (never another instance's) and starts it again. The
  peer stores live in that root too, so after a reset the peers log in
  again as new devices; that is intended, because a reset stands for a
  fresh run of the scenario.

**The fixture file and the harness file** (proposed). They are two files
with different readers:

- **The fixture file**, `<target>/e2e/fixture.json`, is written by
  `kyubi-e2e-seed` when `just e2e-up` or `kyubi-ctl fixture load` seeds
  a scenario ([Seeding](#a-throwaway-local-homeserver)). It holds the
  seed's run ID, the homeserver URL, and the synthetic users' IDs and
  passwords and the room IDs. Only `kyubi-ctl` and the tests read it.
- **The harness file**, `<data root>/harness.json`, is written by
  `kyubi-ctl launch` from the fixture file before it starts the app, and
  by the test and leak harnesses for the temporary roots they create
  themselves: T1b, which starts the binary in `KYUBI_E2E_BIN`, and leak
  run 1, whose build has no endpoint for `launch` to accept. kyubi never
  writes it. It holds the run ID and the allowlist (scheme, host and
  port of each harness homeserver) and no credentials. It is the file
  kyubi reads
  ([Harness homeservers](#harness-homeservers-and-the-https-rule)).
- `launch` fails with `NoHarness` when the fixture file is missing,
  which means `just e2e-up` has not run, and with `StaleFixture` when
  the root's harness file names a different run ID: the accounts in the
  root then belong to the users of an earlier seed, and `fixture reset`
  starts the root over.
- The homeserver for live sessions (`just e2e-up`) listens on a fixed
  loopback port per worktree, derived from the worktree hash, rather
  than a random one, so a stack stopped and started again with its state
  kept still has the URL the stored accounts point at, and a relaunch
  reopens them without a new login. `just e2e-up` fails with a clear
  message when that port is taken. Test runs (`just e2e`) keep random
  ports. Whether `just e2e-up` can restart a stack with its state,
  rather than always reseeding, is settled with the recipe; when it
  reseeds, the run-ID check above applies. *Built, 2026-11-30:*
  `kyubi_e2e_peer::live_port` is the one definition of the port, 20000
  to 29999, from an FNV-1a hash of the workspace path. `kyubi-ctl` and
  `kyubi-e2e-seed live-port` both call it. `just e2e-up` always reseeds
  with a new run ID, so the run-ID check applies. It fails if the port
  already answers, including when this worktree's own stack is still up.
  `just e2e-down` stops the stack and deletes the fixture file.

**Peer state between calls.** No `kyubi-ctl` process stays up to keep a
peer's client alive, so each `peer` subcommand opens the peer's session
and its SQLite crypto store from `<data root>/peers/<peer alias>/`,
syncs, acts, waits for its own condition with a timeout, and exits. The
peer therefore keeps one device and its keys across calls, as a fixture
account keeps its own through the fixture credential store. A flow with
several steps on the peer's side, such as SAS verification, runs as one
invocation that plays the peer's whole side
(`kyubi-ctl peer peer-a verify <room> kyubi-a --timeout 300s`, built
2026-12-07 with that shape); the agent starts it in the background,
drives kyubi's side with `do` and `snapshot`, and reads the peer's
result when it exits. `kyubi-ctl peer <peer> cross-sign` (2026-12-14, M6
17A) gives the peer its cross-signing identity beforehand, before kyubi
first fetches the peer's keys, as the T1a test's setup does through the
library. Whether matrix-sdk's in-memory verification state would survive
across separate peer processes is not relied on. The T1a test
`scenarios::the_peer_store_keeps_one_device_between_calls` (2026-12-13,
M6 12C) runs the store: two `peer send` calls and a `peer wait` leave
the user one device, and a call made while the lock is held elsewhere
fails with `Busy` and sends nothing.

Each `peer` invocation holds a lock file in the peer's directory for its
whole run. Without it, a background `verify` and a foreground `send` for
the same peer would open one SQLite crypto store from two processes, and
the peer's Olm state could fork (inferred). A second invocation for a
peer that is busy waits for the lock up to its `--timeout` and then
fails with `Busy`. matrix-sdk's cross-process store lock, which kyubi
leaves at its default
([accounts-and-crypto.md](accounts-and-crypto.md#store-configuration-with-many-accounts)),
is not relied on here: whether two peer processes using the same lock
holder name exclude each other is unchecked.

Every `fixture` and `peer` subcommand refuses a homeserver that is not
the harness named in the fixture file. That refusal covers only these
subcommands: `kyubi-ctl do` and `kyubi-ctl type` can drive the account
manager to log in to any homeserver with typed credentials. The refusal
that matters is therefore inside the app. `launch` writes the harness
file into the isolated data root, and the core's account-start decision,
given the harness allowlist, refuses every homeserver not on it
([Harness homeservers](#harness-homeservers-and-the-https-rule)), so a
login to a real server fails in kyubi itself, not only in `kyubi-ctl`.
Credentials stay in the fixture file, the fixture credential store and
the peer stores. `kyubi-ctl` never prints them; its output names
accounts and peers by alias only.

### Redaction and the D16 review

**Decided** in [D19](architecture.md#decision-records) ("reviewed as
egress", a rule D25 keeps). Everything a subcommand prints leaves
kyubi's process for another local process, and from there usually for
the agent's model provider. The endpoint is therefore an egress-like
path, and it is reviewed under
[D16](architecture.md#decision-records):

- **Inventory row.** It is row 30 of the egress inventory in
  [privacy-and-security.md](privacy-and-security.md#the-inventory),
  which owns the row's wording: the destination is a local process
  (`kyubi-ctl`, run by the agent, whose output the agent reads), which
  may pass what it reads to the agent's model provider; it reveals
  layout, view-model state, aliased identifiers, redacted text and the
  log outline, with screenshots and unredacted synthetic text only in
  fixture automation sessions; it never routes over the network; and it
  exists in dev builds only.
- **Socket exception.** Fail-closed rule 5 says no component other than
  `kyubi-net` opens a socket
  ([privacy-and-security.md](privacy-and-security.md#fail-closed-rules)).
  The endpoint opens a *listening* local socket. It needs a written
  exception in that rule, limited to the `automation` feature, the
  local-socket transport and loopback TCP. Rule 5 is one of the details
  through which privacy-and-security.md carries out
  [D6](architecture.md#decision-records), so D19 states that it amends
  rule 5; D6 itself, which is about requests leaving the machine, is
  unchanged. The one function that binds the socket carries
  `#[expect(clippy::disallowed_methods, reason = "...")]`.
- **Redaction by default.** Message bodies, display names, room names,
  topics, avatars and URLs become length markers or aliases; identifiers
  become automation aliases; free text passes through the log redactor's
  span finder (a `kyubi-core` component to be verified)
  ([verification.md](verification.md#6-log-redactor); categories are
  [D33](architecture.md#decision-records)).
- **Logs by outline** ([D22](architecture.md#decision-records)). The
  `kyubi-ctl logs` subcommand prints event names and field names and
  types, not values, and prints a named field's values only as its
  [row in Subcommands](#subcommands) allows.
- **Fixture automation sessions.** An automation session is one run of
  kyubi with the endpoint active, from `kyubi-ctl launch` to
  `kyubi-ctl shutdown` or the next relaunch. It counts as a *fixture*
  automation session only when every account in it is on the harness
  homeserver named in the harness file. The start gate in
  [Gating](#gating-dev-builds-only) and the harness allowlist make every
  automation session a fixture one, but the reveal decision still checks
  it on every request, so a bug in the gate does not by itself reveal
  anything; `NotFixtureSession` is that check's error. Only then may
  `snapshot --unredacted` print unredacted synthetic text, `logs --show`
  print named values without the user's permission, and `screenshot` and
  the OS-channel `a11y` subcommands (`find`, `press`, `focus`,
  `set-value`) work at all. Whether a field may be revealed in this
  automation session is computed from plain data without I/O, so under
  [D15](architecture.md#decision-records) it is a `kyubi-core` decision
  even though only dev builds call it. D15's exceptions are only what
  Verus cannot reasonably prove, and "faster to write outside the core"
  is not one of them. Built 2026-12-05: `kyubi_core::dirs::may_reveal`
  answers each such request with a `RevealPermit` for the one thing it
  asked to show, or a refusal, and the endpoint's converters take the
  permit
  ([verification.md §19](verification.md#19-data-root-and-the-automation-gate),
  AG-5 to AG-8). The OS-channel subcommands run in `kyubi-ctl`, which
  the permit cannot reach: the endpoint answers them with a flag it
  derives from a permit for the OS tree. Since 2026-12-22 the copies
  that `do`, `keys` and `type` set off ask the same question, since what
  is copied can be read from the clipboard
  ([D156](architecture.md#decision-records)).
- **Never against real accounts.** The endpoint's start gate, the
  isolated data root, the fixture credential store and the harness
  allowlist in the core mean that a dev build under automation does not
  start the endpoint on the user's data root or on any root that holds
  an account outside the harness, and cannot log in to a real
  homeserver. Agents are told the same in [AGENTS.md](../AGENTS.md) once
  the endpoint exists.

### The agent loop

**Proposed.** A typical automation session, all planned, run entirely
from the shell:

1. `just e2e-up --scenario two-rooms` starts and seeds the local
   homeserver.
2. `just automation-build` builds `kyubi` with `--features automation`,
   and `kyubi-ctl`, under the Cargo profile `dev` (or `automation-opt`
   for speed). From here `kyubi-ctl` means the binary at
   `<target>/debug/kyubi-ctl` ([How agents find it](#subcommands)).
3. `kyubi-ctl launch --fixture two-rooms --instance <name>` starts the
   build on the instance's isolated data root, then
   `kyubi-ctl fixture login <user>` for each fixture user.
   `just dev-run two-rooms` does steps 1 to 3 in one command.
4. `kyubi-ctl snapshot`, then `kyubi-ctl actions --available` to see
   what can be done here.
5. Drive: `kyubi-ctl do workspace::SplitRight` or
   `kyubi-ctl keys "ctrl-w l"`; `kyubi-ctl type "..."` into the
   composer, or `type --file` for text with a leading `/` or quotes;
   `kyubi-ctl peer peer-a send room:general "..."` to make a message
   arrive. Each call waits for idle before it prints.
6. Assert: `kyubi-ctl snapshot --only layout`,
   `kyubi-ctl snapshot --panel <ref>`, `kyubi-ctl find`,
   `kyubi-ctl wait text "..."`;
   `kyubi-ctl logs --since <seq> --level warn` for the outline of
   warnings and errors, and `--show` for a field's values only as the
   [`logs` row](#subcommands) allows. The agent reads the JSON directly
   or filters it with `jq` or Nushell.
7. Look: `kyubi-ctl screenshot` when the change is visual, then open the
   file at the absolute path it prints.
8. After a code change, rebuild and run
   `kyubi-ctl launch --fixture two-rooms --instance <name>` again (there
   is no hot reload), with `--background` so the window does not take
   focus. `launch` shuts the old instance down first, and the fixture
   credential store keeps the accounts and their store keys, so the
   relaunched app reopens them without a new login. A forgotten relaunch
   shows as `stale_build: true` in every output.
9. Promote what was learned into a permanent test: a `TestAppContext`
   test if the behaviour is view wiring, an end-to-end test if it needs
   the server. The automation session's recording, which
   `kyubi-ctl replay` runs from a shell, is the starting point. A bug
   fix is not done until such a test exists.

The same commands run from a CI script, so the
[automation smoke job](#ci-matrix) is a short shell script over
`kyubi-ctl`, not a separate client.

### The OS accessibility channel

**Proposed.** A second, black-box channel reaches kyubi through the
operating system's accessibility API. It needs no code in the app beyond
good accessibility, and it tests that accessibility at the same time.

GPUI at the pinned snapshot has a real AccessKit bridge: a UI Automation
provider on Windows (`accesskit_windows` 0.34), AT-SPI on Linux
(`accesskit_unix` 0.22), and AX on macOS (`accesskit_macos` 0.26). The
tree is built lazily, when an assistive-technology client first asks; on
activation GPUI refreshes the window, so the first answer is only the
root node and a driver must wait or poll
([research](research/testing-a11y-automation.md#1-what-gpui-at-f126950-actually-exports-all-verified-from-source-unless-marked)).

**Tools** (versions from the research record, 2026-11-28):

| Tool | Platforms | Use |
|---|---|---|
| xa11y 0.16.2 (MIT, 2026-11-27) | UIA, AT-SPI2, AX; Rust, Python, JS | **Recommended driver.** CSS-like selectors on role, name, value, states and raw platform keys such as the Windows AutomationId; auto-waiting locators; press, focus, toggle, set_value, type_text. `kyubi-ctl a11y` wraps it (built 2026-12-03), scoped to kyubi's process ID. It works against kyubi on Windows ([Q88](open-questions.md#settled-by-a-test-or-prototype), 2026-12-03), with the limits Known gaps lists |
| Accessibility Insights, Inspect.exe | Windows | Manual inspection during the spike |
| pyatspi | Linux | What Zed's own NixOS VM test uses to drive the GPUI a11y example (X11, at-spi2-core, accessibility enabled in dconf, Orca running). The proven Linux template |
| `uiautomation` 0.25.3, `atspi` 0.30.0 | Windows, Linux; Rust | For a custom driver if xa11y falls short |
| terminator | Windows | **Not used**: an MCP server that drives the whole desktop and reads unredacted labels, message text included, from the OS tree with no fixture check. Agents use `kyubi-ctl a11y`, and reach kyubi from the shell, not through MCP (D25) |
| Windows-MCP | Windows | **Avoided**: it clicks by coordinates through real input, controls the whole desktop, and has telemetry on by default |

**In CI.** Linux copies Zed's NixOS VM template first. A cheaper GitHub
Actions variant (Xvfb, `at-spi-bus-launcher`, the a11y bus enabled
through `org.a11y.Status.IsEnabled`, no Orca) is inferred, not tested
([Q89](open-questions.md#settled-by-a-test-or-prototype)).
Windows needs a desktop session. GitHub's hosted Windows runner has one,
and since 2026-12-14 ci.yml's trial `gui-windows` job runs the `a11y`
tier there after the gui tier. macOS drives a signed `.app` bundle, not
`cargo run`, and needs the Accessibility permission for the host
terminal.

*Built, 2026-12-03 (M6).* There are two parts:

- **The `a11y` tier of `just e2e`** (`crates/kyubi-e2e/tests/a11y.rs`)
  holds the contract test and the smoke test. It runs the automation
  build on the `empty` fixture, needs a desktop and no homeserver, and
  passes on Windows 11.
  - **The contract test** opens each view and its overlays. It fails on
    any node of GPUI's tree, read with `kyubi-ctl a11y dump`, whose role
    a reader announces and which has no name, a label or for a `Label`
    its value, as AccessKit's adapters name it
    ([ui-and-keyboard.md, Accessibility](ui-and-keyboard.md#accessibility)).
    On Windows it also fails on any `accessibility_id` in the OS tree
    that is outside the scheme or used twice; the frame's own
    AutomationIds are skipped. Since 2026-12-07 it also reads
    which-key's hints while `space` is pending (a `Status` labelled
    "Pending keys" whose items are "key: action"), and checks that after
    `settings_editor::SelectNext` the dump's `active_descendant_focus`
    is the node of the setting the snapshot reports selected. It fails
    on a node with a selected state and no Click action, and on a
    keyboard shortcut that is an action's name rather than a binding;
    checks that each palette entry has a shortcut exactly when
    `kyubi-ctl actions` reports a binding for it; and on Windows presses
    a setting that is not selected and waits for the editor to select
    it. Since 2026-12-07 (M6 R11-C) it checks that every divider of a
    split the snapshot reports drawn is a labelled `Splitter` in GPUI's
    tree, with the weight before it as its value and Increment,
    Decrement and SetValue; and once the centre is split, that
    `kyubi-ctl a11y increment` on its divider (by AutomationId on
    Windows, by name on Linux) raises the first weight by 500 basis
    points and `decrement` lowers it back, read from the snapshot. It
    passed on Linux (a11y-linux run 49219695859). On Windows UIA refuses
    the increment, because AccessKit reports the divider read-only
    ([Q314](open-questions.md#waiting-on-upstream), CI run 49297622598),
    so there the test expects that refusal, `UIA_E_INVALIDOPERATION` for
    both steps with the weights unchanged, and fails when a step goes
    through, which an upstream fix would bring.
  - **The smoke test** checks a fresh minimized window. Its tree must
    fill, the structural IDs must be found, `SetValue` on the palette
    query must filter the palette, and pressing an entry must run its
    action.
  - **The Invoke test** (2026-12-07, M6 R11-C) answered Q88's open half
    on 2026-12-14 (CI run 49297622598), in a window of its own. It
    checks in GPUI's tree that the start panel's accounts button is
    invocable (Click, no selected, toggled or expanded state), prints
    its node and its `find` output, presses it (UIA Invoke, AT-SPI
    `click`) in the minimized window, and waits for the account manager
    it opens: the button has only an `on_click`, so the press reaches it
    through GPUI's synthesized click.
- **The GUI tier** adds the IDs that need accounts (composer, rows,
  navigator entries), and `SetValue` on the composer. Since 2026-12-07
  it runs the contract test's check over two timeline panels, their
  composers and the navigator with entries, on Linux too: CI's
  `gui-linux` job starts the AT-SPI bus as `a11y-linux.yml` does,
  because `a11y dump` needs an AT-SPI client to activate GPUI's tree. It
  also checks each account's sync `Status` and the rail markers'
  shortcuts (`1`, `2`), and on Windows presses a rail marker and a space
  tab of the unfocused navigator and waits for each to be selected in
  the focused navigator. A timeline row is not pressed: UIA gives an
  `Article` no SelectionItem or Invoke
  ([Q165](open-questions.md#for-the-user)).

`.github/workflows/a11y-linux.yml` runs the GitHub Actions variant
above. Its probe script prints the Q89 answer, then it runs the `a11y`
tier. The test runs on a schedule, by hand, and on a push that touches
the accessibility code, not on NixOS.

`.github/workflows/orca-linux.yml` is the Orca spike (2026-12-14,
[Q131](open-questions.md#settled-by-a-test-or-prototype)): Orca 50.3
under Xvfb with openbox over the automation build on the `rooms`
scenario, judged from Orca's speech log by
`.github/scripts/orca-linux.sh`, whose last line is `Q131-RESULT`. It
runs by hand and on a push to a `ci/*` branch that changes the workflow
or its script. It is not a gate: a run that reaches a result passes.

**Known gaps** at the pinned commit (issue statuses after that commit
were not checked): cached views (`.cached(..)`) drop their nodes on
frames where they are reused (zed #66690); elements clipped out of a
scroll container are still reported visible (#66730); on macOS the
focused element is reported as the window (#66691); in May 2026 testing,
NVDA and Narrator saw controls only after switching windows away and
back. Whether a fresh window exposes a populated UIA tree, and whether
Invoke and `ValuePattern.SetValue` reach kyubi's handlers, is
[Q88](open-questions.md#settled-by-a-test-or-prototype). It was answered
on 2026-12-03: the tree fills in a minimized window, and `SetValue`
reaches the inputs. Its Invoke half was answered on 2026-12-14: Invoke
on a control with only an `on_click` reaches it through GPUI's
synthesized click, in a minimized window too. Four findings shape
`kyubi-ctl a11y`:

- A minimized window updates its OS tree only when it draws, so the
  endpoint draws a frame before every read.
- xa11y's locator actions refuse a minimized window's elements as
  hidden, so `kyubi-ctl` acts on the resolved element.
- AccessKit gives a selectable option SelectionItem, not Invoke, and
  `Select` on the option already selected does nothing.
- AccessKit reports a `Splitter`'s RangeValue read-only, and UIA then
  refuses its `SetValue`, so `increment` and `decrement` fail on a split
  divider on Windows ([Q314](open-questions.md#waiting-on-upstream)).

**Keyboard input through the OS channel.** UIA Invoke exists only where
kyubi registered a Click or another a11y action. Synthesized keys
(`SendInput`) need kyubi in the foreground, steal the developer's focus
and fail on a locked or minimized session. The in-app endpoint is the
channel for driving; the OS channel prefers a11y actions and is mainly
for reading. Live automation sessions that must synthesize keys run in a
separate Windows session, a VM or Windows Sandbox (inferred to work,
untested). Whether they must, and whether such a session is available,
is [Q85](open-questions.md#for-the-user).

**Security.** Once activated, any process at the same integrity level on
the same desktop can read the tree and invoke actions on Windows
(inferred from Microsoft's UIA security overview), as can any client on
the session's a11y bus on Linux; macOS gates clients with TCC.
Assistive-technology users need the tree, so kyubi keeps it on
([ui-and-keyboard.md](ui-and-keyboard.md#accessibility)).

The OS tree bypasses kyubi's in-app redaction: xa11y reads labels
straight from the platform API, and those labels carry message text (the
Timeline's label is "sender, time, text") and room-list entry labels
([ui-and-keyboard.md](ui-and-keyboard.md#accessibility)). `kyubi-ctl`
keeps no fixture state between calls, so it takes it from the app on
every call: each OS-channel `a11y` subcommand (all but `dump`) first
connects, and refuses unless the app reports a fixture automation
session. It asks with the endpoint's `session` request (built
2026-12-03), which also has the app draw a frame, so the OS tree is
current. The start gate and the harness allowlist already make every
automation session one ([Gating](#gating-dev-builds-only)); the check is
a second line of defence against a bug there. Drivers are also scoped to
kyubi's process ID.

### What kyubi's UI must do for automation

**Proposed.** This list summarises rules that
[ui-and-keyboard.md](ui-and-keyboard.md#accessibility) owns and states
in full. Items 1 and 2 are its general accessibility rules, and items 3
to 8 (the `accessibility_id` scheme, an a11y action per user-facing
action, truthful focus and state, the `.cached()` restriction, masked
inputs and the CI gate) are its rules for what the tree must give tests
and automation. Where the two differ, ui-and-keyboard.md wins:

1. **ID and role on every element a driver should see**: every control,
   panel, dock, tab group, list item, dialog and status area. GPUI
   exports only elements with both an ID and a role other than
   `GenericContainer`.
2. **An accessible name (`aria_label`) on everything.** Labels are the
   only portable selector on Linux, and screen readers need them. Tests
   run in a fixed locale.
3. **`accessibility_id` on every structural control**, from a dotted
   scheme treated as a public test contract, unique per window:
   `kyubi.region.centre`, `kyubi.dock.left`, `kyubi.dock.right`,
   `kyubi.dock.bottom`, `kyubi.group.<i>.<g>`, `kyubi.panel.<view>.<p>`
   (for example `kyubi.panel.timeline.<p>`), the composer of a panel as
   `kyubi.panel.<view>.<p>.composer`, and
   `kyubi.palette.item.<action-name>`, with `.<j>` appended for the
   `j`th preset entry of an action that has several. `<i>` and `<g>` are
   a tab group's `NodeId` index and generation, and `<p>` is the raw
   `PanelId`. The composer ID is scoped to its panel because a window
   holds a composer per timeline and thread panel. The ID becomes the
   AutomationId on Windows and `AccessibleId` on Linux. No Matrix
   identifier ever appears in it: room-list entries (`.entry.<k>`) and
   timeline rows (`.row.<k>`) append per-process interned integers.
4. **An a11y action for every user-facing action**: palette and menu
   entries as options or menu items with Click; panels with Focus;
   `aria_keyshortcuts` with the real binding.
5. **Truthful focus and state**: `track_focus` on panels, `Status` nodes
   for mode, sync and send state, selected and expanded flags on
   room-list entries and timeline rows.
6. **No `.cached()` views** for anything a test must see until #66690 is
   fixed; assert visibility from bounds because of #66730.
7. **Masked inputs** for passwords and recovery keys publish no value.
8. **A CI gate**: the in-process
   [accessibility contract test](#4-gpui-view-tests) for each view, and
   an out-of-process smoke test that the expected AutomationIds (or role
   and label pairs on Linux) appear in the live tree.

## Commands, CI and the pre-commit gate

### Planned just recipes

**Proposed.** This list is the plan. Per
[AGENTS.md](../AGENTS.md#committing), a recipe is documented there only
once it runs. These exist: `fmt`, `clippy`, `test`, `verify`, `ci` and
`automation-build` since M0 and M1, `e2e-setup`, `e2e`, `e2e-up` and
`e2e-down` since 2026-11-30, in part
([One command](#a-throwaway-local-homeserver)), and `test-ui`,
`snapshots` and `fuzz` since 2026-12-06. Rust 1.100.0, Verus,
cargo-deny, cargo-nextest, cargo-vet and verusfmt are installed on the
development machine
([Q3](open-questions.md#for-the-user),
[dependencies.md](dependencies.md#installed-on-the-development-machine)).
Nightly, cargo-insta and cargo-fuzz are too since 2026-12-06, with the
owner's go-ahead; elevated leak runs still wait on the user. On Windows
the homeserver runs in a WSL2 distribution dedicated to the harness, not
an existing one ([Q81](open-questions.md#for-the-user)).

| Recipe | Runs | Needs |
|---|---|---|
| `just fmt` | rumdl, `cargo verus fmt` on both workspaces, `cargo fmt` on the lint canary and the fuzz crate, verusfmt on the island crates, skill and agent mirrors | exists; checked against the justfile on 2026-12-29 |
| `just clippy` | clippy on both workspaces with warnings denied, lint canaries, `cargo deny check` | toolchain |
| `just test` | `cargo nextest run --workspace --locked` on both workspaces, snapshot tests through `cargo insta test --check --unreferenced=reject`, then `cargo test --doc` | toolchain, nextest, cargo-insta |
| `just test-ui` | the GPUI view tests alone, passing `SEED` and `ITERATIONS` through | toolchain |
| `just snapshots` | `cargo insta pending-snapshots` | cargo-insta |
| `just verify` | `cargo verus verify` with `--no-cheating` on `kyubi-core`, `kyubi-socks` and, since 2026-12-07, the island crates `kyubi-settings` and `kyubi-media` ([verification.md](verification.md#ci)) | Verus release |
| `just verify-heavy` | the same gate on the island crates `kyubi-matrix` and `kyubi-tor`, whose graphs hold matrix-sdk and arti; CI's `verify` job runs it on Linux (passing on master, run 49137744976, 2026-12-13) and on Windows, where it sets cargo's layout opt-out because the Verus driver misreads the argument file cargo passes for a long command line, passing there since CI run 49147685512 (2026-12-13) ([verus.md](implementation/verus.md#the-rustc-argument-file-on-windows-2026-12-13)); `just check` and `just ci` do not run it ([verification.md](verification.md#verified-islands)) | Verus release |
| `just ci` | `sweep`, `md-check`, `skills-check`, `agents-check`, `reuse`, `upstream-lint`, `own-name-check`, `locks-check`, format check, `clippy`, `deny`, `test`, `verify`, `erasure`: every job of `ci.yml` but `e2e`, here; since 2026-12-06 for reproducing a CI failure, not before each commit | all of the above |
| `just lint` | the checks that build nothing, while iterating (D83): `md-check`, `skills-check`, `agents-check`, `reuse`, `upstream-lint` (D760), `own-name-check` (no text calls an own account "You", D1230), `locks-check` (each workspace's `Cargo.lock`, since 2026-12-27; CI's `fmt` job runs it too), the format check of the Rust files changed since the merge base with `origin/master` (`fmt-check-changed`), `api-check`; exists since 2026-12-12 | toolchain, verusfmt |
| `just check` | the checks `check.yml` and `check-verus.yml` make of a branch, here ([CI while you work](#ci-while-you-work)): `just lint`, then of clippy on both workspaces with warnings denied, `verify` and `erasure` only the stages the changes since the merge base with `origin/master` can affect (`scripts/check-plan.py`, D83, since 2026-12-12; `just check all` runs every stage), all built into the worktree's own `<worktree>/target/check` (`scripts/check-target.sh`; `KYUBI_CHECK_TARGET` names another; one directory per worktree since 2026-12-07), which a new worktree's first run seeds with the main checkout's units of the registry crates (`scripts/check-seed.py`, [Q156](open-questions.md#for-the-user)), swept first once a day; exists since 2026-12-06 | toolchain, Verus |
| `just check-plan-test` | checks which cargo stages and which files' format check `just check` and `just lint` choose for fixed lists of changed paths, and which paths count as changed in a throwaway git repository (`scripts/check-plan-test.py`, D83); CI's verify jobs run it; exists since 2026-12-12 | toolchain, git |
| `just check-target-test` | shows in a throwaway repository with two worktrees that one shared target directory gives a worktree the other's clippy result, and that `just check`'s directory per worktree gives each its own ([One target directory per worktree](#one-target-directory-per-worktree)); CI's verify jobs run it; exists since 2026-12-07 | toolchain, git |
| `just land -F <file>` | checks HEAD on CI as one commit on the latest master, updates local master, then pushes it ([CI as the gate](#ci-as-the-gate)); exists since 2026-12-17, amended 2026-12-18 (D103) | `gh`, logged in, with the right to push |
| `just land-test` | tests landing and installing in throwaway directories; CI's verify jobs run it; exists since 2026-12-17 | git |
| `just upstream [<name>..]`, `just upstream-lint`, `just upstream-test` | [what kyubi waits for in other projects](#what-kyubi-waits-for-in-other-projects): check it, check the list offline, test the check; exist since 2026-12-23 | network for the first |
| `just gh <args>` | `gh` on this clone's `origin` (`scripts/origin_repo.py`); exists since 2026-12-17 | `gh`, logged in |
| `just app-install [--wait, --rollback]` | installs the app CI built from master for this user ([The installed app](#the-installed-app)); exists since 2026-12-17 | `gh`, logged in; Windows or Linux |
| `just ctl-fetch [<commit>]` | downloads CI's automation build of a pushed commit for this system and installs it in `target/kyubi-ctl/bin/dev/` ([CI-built binaries for live sessions](#ci-built-binaries-for-live-sessions)); exists since 2026-12-06 | `gh`, logged in; Windows or Linux |
| `just e2e [--tier ..] [--server ..] [--scenario ..] [--keep]` | the [tiers](#tiers); writes `target/e2e/summary.json` with `SKIPPED` entries | for T1a, T1b and T2: the tuwunel binary on Linux, or the dedicated WSL2 distribution on Windows ([Q81](open-questions.md#for-the-user)); Docker on Linux for the Synapse and MAS tests |
| `just e2e-up`, `just e2e-down` | the local homeserver stack alone; with `--fetched`, using the seeder `just ctl-fetch` installed, so nothing is built | as above |
| `just leak-test [--os]` | the [leak harness](#11-the-network-leak-harness) | sudo or admin for `--os` |
| `just fuzz <target> [seconds]` | `cargo +<pinned nightly> fuzz run` in `fuzz/` | nightly and cargo-fuzz; on Windows, MSVC's AddressSanitizer runtime ([Q94](open-questions.md#settled-by-a-test-or-prototype)) |
| `just kani [<crate>] [<harness>]` | the Kani harnesses ([layer 9](#9-bounded-model-checking-with-kani)); prints `SKIPPED` without Kani; exists since 2026-12-18 | Kani 0.68.0, installed on Linux CI only (D105) |
| `just automation-build [profile]` | `kyubi --features automation` and `kyubi-ctl` under the given profile, `dev` by default or `automation-opt`, with the `kyubi` binary copied to `<target>/kyubi-ctl/bin/<profile>/`, then the build-ID sidecar beside each copy | toolchain |
| `just ctl <args>` | runs the already built `kyubi-ctl` with the arguments given, without building, and fails with "run `just automation-build`" if it is absent; a convenience for people, since the skill and the other recipes run the binary directly; exists since 2026-12-06 | `just automation-build` |
| `just release-check [--no-build]` | the [release-artifact check](#gating-dev-builds-only): the release build (`scripts/release_build.py`), its dependency graph, its binary and the build paths in it (D801), and the automation build as the positive control; exists since 2026-12-03 | toolchain, uv; the automation build, which it makes when missing |
| `just dev-run [scenario]` | `just automation-build`, `just e2e-up --scenario <scenario>`, then `kyubi-ctl launch --fixture <scenario>` and `kyubi-ctl fixture login` for each fixture user; prints `launch`'s JSON. Exists since 2026-12-06, with the instance `dev`; it skips `e2e-up` while a fixture file names the scenario, logs in the `kyubi-*` roles only, and with `empty` only launches | the above, and the harness runtime |

### CI matrix

**Proposed**, extending the jobs in
[verification.md](verification.md#ci) and the runner list in
[research](research/rust-tooling-testing.md#6-ci-matrix-and-pins).

| Job | Windows | Linux | macOS | When |
|---|---|---|---|---|
| fmt, Markdown, skill mirror | | yes | | every PR |
| lint (clippy, canaries, deny) | yes | yes | nightly | every PR |
| test (nextest, doctests) | yes | yes | nightly | every PR |
| test-ui with `ITERATIONS=50` (built 2026-12-13; a job of its own since 2026-12-17, in two parts since 2026-12-23) | yes | yes | | every PR |
| insta `--check --unreferenced=reject` | yes | yes | | every PR |
| verus verify and the jobs in verification.md | yes | yes | | every PR |
| e2e T0 | yes | yes | yes | every PR |
| wire identity ([layer 12](#12-what-kyubi-presents-on-the-wire)): User-Agent, header set, ClientHello, login body | yes | yes | yes | every PR |
| e2e T1a (tuwunel, native binary) | | yes | | every PR |
| e2e T1b (tuwunel, live window; under Xvfb on Linux, in WSL2 on Windows) | trial, every push | yes | | every push |
| e2e T1a (continuwuity), T2 (tuwunel's OAuth server; MAS with Synapse) | | yes | | nightly |
| leak in-process | yes | yes | yes | every PR |
| leak OS-level (built 2026-12-14; trial jobs `leak-os-windows` and `leak-os-linux`, outside `gate`) | trial, every push: Filtering Platform auditing and a block rule | trial, every push: sudo netns, tcpdump, strace | | every push |
| fuzz smoke, then long runs | | yes | | PRs touching a parser; nightly |
| CodeQL code scanning (Actions, Python, Rust; no build) | | yes | | every few hours where master changed, and weekly (D1179) |
| Kani (`kani.yml`, built 2026-12-18) | | yes | | nightly; on demand |
| a11y smoke over AT-SPI | | NixOS VM; built as the GitHub Actions variant in `a11y-linux.yml` (2026-12-03) | | nightly |
| a11y smoke over UIA (the `a11y` tier) | trial, every push: a step of `gui-windows` since 2026-12-14, expecting UIA's refusal at the divider move until [Q314](open-questions.md#waiting-on-upstream); by hand before (2026-12-03) | | | every push |
| automation smoke, a shell script over `kyubi-ctl`: `launch`, `snapshot`, one `do`, `wait idle`, `screenshot`, `shutdown`, then `replay` of the recording | Windows desktop runner (unconfirmed) | Xvfb (possible: [Q100](open-questions.md#settled-by-a-test-or-prototype), answered 2026-12-07) | | nightly |
| the installed app (`app.yml`) | yes | yes | | every push to master but documentation; a version tag |
| the packages (`packages.yml`, built 2026-12-23): installed, started, updated and removed | yes | yes, in containers of seven distributions | | after each build of the installed app |
| release artifact (`-p kyubi`) lacks `kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl`, the dev features and the sentinel | yes | yes | yes | every release build |

*Built, 2026-12-02:* `.github/workflows/ci.yml` runs on every push to
`master` and every pull request, on Linux and Windows: fmt and the
Markdown checks, clippy, test, verify and erasure, and e2e on Linux. A
newer push to the same ref cancels the run still going for an older one.
macOS clippy and test run in `.github/workflows/ci-macos.yml`, nightly
at 03:17 UTC and when started by hand, because GitHub's macOS arm64
runners turned every per-push macOS job away for capacity on 2026-12-02.
A failed nightly run opens an issue labelled `ci-macos`, or comments on
the open one, and since 2026-12-17 the next nightly run that passes
closes it; a run cancelled for want of a runner does neither. The rows
above marked for every PR are the plan; what `ci.yml` runs is the list
in this paragraph. Since 2026-12-06 it also runs on every push to a
`ci/*` branch, a `gui-linux` job tries the gui tier under Xvfb, a
`gui-windows` job builds the Windows automation binaries and tries the
gui tier in WSL2 and, since 2026-12-14, the `a11y` tier on the runner's
desktop, and a `gate` job sums the run up. Its `e2e` job skipped the tor
tier until 2026-12-13: `install-tor.sh` pinned only Debian 13's package,
so the runner had no tor runtime the tier found
(`SKIPPED tier=tor reason=no-tor-runtime` in every run read on
2026-12-06), and Tor changes ran that tier locally
([CI as the gate](#ci-as-the-gate)). Since then the script pins Ubuntu
26.04's own build of tor too, the job caches `tor/`'s target with the
root's, and it fails unless the mock, real, leak and tor tiers each
printed `RAN`; on a failure it uploads the harness's logs. That the tier
runs on the runner is not yet seen in a CI log (M6 12C).

*Built, 2026-12-03:* the release-artifact row is
`.github/workflows/release-check.yml`, which runs `just release-check`
on Linux and Windows on every push and pull request that changes a
manifest, the lockfile, the automation crates, the check or its
workflow, and on macOS too on a version tag and when started by hand.
Since 2027-01-02 a push to master no longer starts it; it looks every
few hours instead (D1179). A release build takes long (thin LTO, one
codegen unit), so it is not a job of `ci.yml`. Its control builds the
automation binary after the release build, and whether both fit a hosted
runner's disk is untested: the workflow had not run when it was
committed.

*Built, 2026-12-07:* CodeQL code scanning moved from GitHub's default
setup to advanced setup, `.github/workflows/codeql.yml`, because default
setup scanned the tests, the end-to-end harness and the fuzz targets
too, and its repository-level settings offer no way to leave paths out.
(GitHub's documentation also lets default setup take a configuration
file through the `github-codeql-config-file` repository property, but
such properties are created by an organization, and this repository
belongs to a user account: read from the documentation's search excerpts
and from `gh api repos/{owner}/{repo}` on 2026-12-07; not tried.) The
workflow runs one job per language (Actions, Python, Rust) on Linux,
each with `build-mode: none`: Rust supports no other mode, and CodeQL
runs rust-analyzer over the sources and build scripts without a build
([CodeQL build options and steps for compiled languages](https://docs.github.com/en/code-security/reference/code-scanning/codeql/codeql-build-options-and-steps-for-compiled-languages#building-rust),
read 2026-12-07). `.github/codeql/codeql-config.yml` leaves out
`crates/*/tests/**`, `tor/*/tests/**`, `crates/kyubi-e2e/**` and
`fuzz/**`; `paths-ignore` applies to interpreted languages and to Rust
analysed without a build
([Workflow configuration options for code scanning](https://docs.github.com/en/code-security/code-scanning/creating-an-advanced-setup-for-code-scanning/customizing-your-advanced-setup-for-code-scanning#specifying-directories-to-scan),
read 2026-12-07). Unit tests inside a crate's `src/` are still scanned,
except, since 2026-12-16, those in files of their own
(`crates/*/src/**/*_tests.rs` and `crates/*/src/**/tests.rs`, each
declared under `#[cfg(test)]`), which the owner had left out after three
false alerts in `contrast_tests.rs`. It runs on every push to master
(also `ci/**` until D93), on Mondays and by hand, and names each
analysis `/language:<language>`, the category default setup used. Its
analyses still form a new configuration beside default setup's: an
analysis carries an `analysis_key` naming its workflow and job, which is
`dynamic/github-code-scanning/codeql:analyze` for default setup's (read
from the code scanning analyses endpoint on 2026-12-07) and, by the same
pattern (inferred, not yet seen), will be
`.github/workflows/codeql.yml:analyze` for these. Default setup's
configuration stops running once it is off, and a configuration that no
longer runs keeps its alerts open indefinitely
([Results are different than expected](https://docs.github.com/en/code-security/reference/code-scanning/troubleshoot-analysis-errors/results-different-than-expected),
read from a search excerpt 2026-12-07), the alerts in the ignored paths
included, until it is deleted from master. The deletion is made in the
Security tab, on an alert's "Affected branches" ("Removing stale
configurations and alerts from a branch" in GitHub's "Resolving code
scanning alerts", read in its Enterprise Server 3.11 copy). Default
setup has to be switched off before the workflow's first run: while it
is on it blocks every other CodeQL upload
([Two CodeQL workflows](https://docs.github.com/en/code-security/code-scanning/troubleshooting-code-scanning/two-codeql-workflows),
read 2026-12-07), and the analyze step would fail. The owner approved
the switch on 2026-12-07; the command is
`gh api -X PATCH repos/{owner}/{repo}/code-scanning/default-setup -f state=not-configured`.
The workflow had not run when it was committed.

*Checked, 2026-12-13 (M6 task 15C), through `gh run` and the code
scanning REST endpoints:* default setup reads `not-configured`, and the
workflow's runs on master pass for all three languages (run 49131938732
on `65d516ae`, among others since 2026-12-07). Their analyses carry the
`analysis_key` `.github/workflows/codeql.yml:analyze`, as inferred
above. The Rust job's log reports "CodeQL scanned 333 out of 333 Rust
files", and `65d516ae` holds 479 `.rs` files, 146 of them under the
ignored paths: 479 − 146 = 333. That is a check by count; the
file-by-file list is on the tool status page, which the REST API does
not serve. The Python and Actions jobs scanned 9 of 9 and 7 of 7 files,
none under the ignored paths. The latest analyses' SARIF from the
analyses endpoint (Rust on `65d516ae`, Python and Actions on `cd9a1df7`)
names only files under `src/`, though SARIF names only the files with
results. Contrary to the expectation above, default setup's alerts in
the ignored paths did not stay open: each (alerts 2, 5 to 9 and 12 to
16) has one instance on master, under the new `analysis_key`, `fixed` at
2026-12-07T12:25:50Z, the time of the workflow's first Rust analysis,
and the owner had also dismissed each as used in tests. Why their
instances carry the new key was not found. Default setup's 45 analyses
(15 per language, the last on 2026-12-07) are still listed on master.
Deleting its configuration would no longer close any alert; whether the
tool status page still lists it was not checked, since that needs the
web interface. Alert 1 (`rust/access-invalid-pointer` in
`kyubi-platform`'s Windows ACL reader) is closed: the owner dismissed it
as a false positive on 2026-12-07, and its instance (last seen on
`b5291169`) was fixed at 11:40:25Z, in the analysis of `52037da6`, after
`52d9e0d3` bounds-checked each ACL entry and moved the read from line
285 to 344. There the same rule opened alert 17, which the owner
dismissed as a false positive too.

*Built, 2026-12-26:* no test code is scanned any more. Of 20 open
alerts, 14 were in tests: a failing `assert!` that prints a variable
named `secret` or `account` counts as logging it, and `http://` test
addresses count as real ones. The workflow turns `cfg(test)` off in the
Rust extractor (`CODEQL_EXTRACTOR_RUST_OPTION_CARGO_CFG_OVERRIDES`),
which leaves out the test modules inside source files. The configuration
also leaves out the directories of test modules
(`crates/*/src/**/*_tests/**`) and the scripts' tests
(`scripts/*-test.py`). So a new test file under `src/` has to be called
`tests.rs` or `*_tests.rs`, or lie in a directory `*_tests/`; under any
other name it is scanned. No rule was switched off. Shipped code marked
`cfg(any(windows, test))`, today the taskbar badge's picture, is now
read as other code for Windows alone is: the scan runs on Linux, so it
leaves out such items and reads such files without type information.
Checked on the branch before landing (run 51961783271): 750 of the 774
Rust files were scanned, and none of the 14 alerts came back.

GitHub's Windows runners allow `auditpol` and firewall changes, and
Filtering Platform event 5156 records loopback connections; a firewall
rule does not filter loopback
([Q90](open-questions.md#settled-by-a-test-or-prototype), answered
2026-12-02 by the `probe-q90` workflow).

### CI while you work

**Decided** ([D93](architecture.md#decision-records), 2026-12-17). A
push to any branch but `master` and `ci/*` gets two runs, on Linux
alone:

- `check.yml`: `just lint`, and clippy on each workspace the branch's
  changes touch. Clippy type-checks everything the compiler would. Its
  first run, on 2026-12-17 (49998423947, both workspaces), took 93 s: 30
  s of clippy, 24 s restoring the dependencies' cache and 19 s
  installing system libraries, which are now installed only when a
  dependency has to be built.
- `check-verus.yml`: Verus and the erasure build on each verified crate
  the changes reach. It takes minutes when `kyubi-core` changed, so it
  is a run of its own.

Neither starts a job when the last commit pushed is a
[cloud thread's](#cloud-threads), by its author `noreply@anthropic.com`,
since such a thread runs `just check` itself
([D1176](architecture.md#decision-records)). GitHub lists such a run as
skipped, and it takes no runner.

`scripts/check-plan.py` chooses the stages as it does for `just check`
([D83](architecture.md#decision-records)), and a change to documentation
alone compiles nothing. Neither run gates anything, and nobody waits for
them. They are there so that an agent hears of broken code while it
works and not from the gate. They leave out Windows-only code, the
tests, the fuzzing itself and the end-to-end tiers. Since 2026-12-22
`check.yml` also builds the documentation of the workspaces that changed
and runs the inventory test of `kyubi-e2e`: both had stopped landings
that no check of the branch had warned of. Since 2026-12-23 it also
type-checks the fuzz targets when a source file they include changed,
since a function that a target does not use is a warning there, which
fails the fuzz job of a landing. Type checking starts from the
dependencies' cache on a fresh machine each time, so kyubi's own crates
are checked whole; with 30 s for all of them, keeping their incremental
state between runs was judged not worth its download.

### Cloud threads

**Decided** ([D1147](architecture.md#decision-records), 2027-01-01). A
Claude cloud session or a thread of a Claude project has a Linux machine
to itself, which keeps its files while the thread is used. It compiles,
checks and tests there, since a build that continues the last one takes
a fraction of what a fresh CI machine needs, and CI is left for what
that machine can't do: Windows, macOS and the landing.

**Once, by the user**, in the cloud environment that the project uses
([Claude's documentation](https://code.claude.com/docs/en/cloud-environments),
read on 2027-01-01): this setup script, with the repository's own
address, network access at *Limited* with package managers or wider, and
the variables `BASH_DEFAULT_TIMEOUT_MS=600000` and
`BASH_MAX_TIMEOUT_MS=3600000`, without which a command ends after two
minutes and no command may ask for more than ten.

```sh
#!/bin/bash
git clone -q --depth 1 <address> /opt/kyubi-seed && bash /opt/kyubi-seed/scripts/cloud.sh setup || true
```

Claude keeps the machine as the script leaves it and starts later
threads from it for about two days, if the script is done within five
minutes. It installs tools and downloads the crates' sources, and
compiles nothing.

**In every thread**, before anything else: `bash scripts/cloud.sh`. It
installs what is missing, so it works without the setup script too, puts
the privacy guard ([D1142](architecture.md#decision-records)) in place
and ends with an error if it can't. A project's threads don't run the
hooks of `.claude/settings.json`, so nothing else would do it before the
first `just lint`. It also stops while the branch has a name that Claude
Code made up: `git branch -m <task>`, then run it again
([D1402](architecture.md#decision-records)). Plain `gh` asks the guard
there too, before it sends anything. Words that the guard should know
and no cloud machine can, such as the user's name on their own computer,
go into `privacy/words` in the project's folder, one a line. Run the
script again after that list changed.

**Then**:

- `cargo check --workspace --all-targets --all-features --locked` after
  an edit, always with these words: another choice of crates or features
  builds its libraries anew. `just check`, for clippy and Verus on what
  the branch changed, once before a landing: no run on CI does it for
  the branch (D1176). Commit as the machine's own git identity, by which
  the workflows know a cloud thread.
- `cargo nextest run -p <crate> --locked -E 'test(<name>)'` for the
  tests of what changed, and the whole crate's before landing. One crate
  at a time: with 16 GB the system ended the interface's tests while
  another crate's ran beside them (check ledger, 2026-12-26).
- A build or test that may take longer than the command may, in the
  background, with its output in a file.
- `just sweep` when the disk, of 30 GB, runs low.
- `git push -u origin HEAD` after every step. The machine pauses when
  nobody uses it for some minutes, and may be deleted later with
  everything that was not pushed. Claude doesn't say when.

**Measured** on 2027-01-01 in a container of Ubuntu 24.04 with 4 cores
and 16 GB on GitHub (runs 53180474422 and 53185799534), not on a machine
of Claude's:

| What | From nothing | After an edit |
|---|---|---|
| `cloud.sh setup` | 15 to 18 s | 1 s |
| `cargo check` of the workspace | 4 min | 14 s in `kyubi-ui`, 20 s in `kyubi-matrix` |
| one test of `kyubi-ui`, built and run | 6 min 30 s | 32 s |
| all 3,086 tests of `kyubi-ui` | | 10 min 30 s |
| one test of `kyubi-matrix`, built and run | 3 min 30 s | 24 s |
| one module of `kyubi-core` under Verus | 3 min 40 s | not measured |

The libraries of the checks take 3.9 GB, those and the build of
`kyubi-ui`'s tests 13 GB, `kyubi-matrix`'s as well 18 GB, and
`just check` 3 GB more, without debug information, which `cloud.sh`
turns off there. With it everything together came to 31 GB, the app's
debug build included.

### Anything else on CI

`on-ci.yml` runs one bash command on a CI machine, against a pushed
branch, for whatever a developer would have run locally. `just gh`
starts it, so it runs in this clone's own repository:

```sh
# one test
just gh workflow run on-ci.yml --ref <branch> -f run='cargo nextest run --workspace --locked -E "test(<name>)"'
# one module under Verus
just gh workflow run on-ci.yml --ref <branch> -f setup=verus -f run='cargo verus focus -p kyubi-core -- --verify-only-module <module> --expand-errors'
# a scripted session in a window under Xvfb, its files in the artifact `out`
just gh workflow run on-ci.yml --ref <branch> -f setup=gui -f run='just e2e-up && bash <a script on the branch>'
# the build `just ctl-fetch` installs, for a machine that runs Windows
just gh workflow run on-ci.yml --ref <branch> -f os=windows -f setup=automation -f run=true
```

`-f os=` is `linux` (the default) or `windows`. `-f setup=` is `build`
(the default: compiler, libraries, cached dependencies), `verus`, `gui`
(Linux only: also a display, the AT-SPI bus, tuwunel and the automation
build) or `automation`. Files the command writes to `out/` are uploaded.
The name of the run, in `just gh run list`, holds the command.
`just gh run watch <id> --exit-status` waits for it, and
`just gh run download <id> -n out` fetches the files. A temporary
workflow on the branch may do what is missing; leave it out of what
lands. GitHub runs at most 20 jobs at once for a free account, and a
full CI run is 16 of them, so do not start many together.

### CI as the gate

**Decided**
([D93, D103, D142, D220, D221, D223](architecture.md#decision-records),
2026-12-17 to 2026-12-22, superseding D76 of 2026-12-12 and D72 of
2026-12-06). Whatever commit `origin/master` is moved to passed `gate`
as that same commit. A commit below it that landed in the same run was
checked together with those above it: another feature of the batch
(D220), or a Verus feature's frozen spec, which lands right under its
proof (D71). Local `master` is updated before `origin/master` is pushed.

Features that wait share a run
([D220, D1175](architecture.md#decision-records)).
`just land -F <message file>` (`scripts/land.py`, which calls
`scripts/land_together.py`) lands HEAD:

1. It checks local `master` before taking the lock: when landing from
   another branch, local `master` must be an ancestor of `origin/master`
   and any checked-out `master` worktree must have no uncommitted
   changes to tracked files. It then merges HEAD into the latest
   `origin/master` with `git merge-tree` and makes one commit of the
   result, in the object database alone: the landing worktree and its
   branch stay as they are. What both sides only added is merged
   ([D221, D223](architecture.md#decision-records)), and so are entries
   that each side took out (D224) and the automation protocol's number
   (D226). Any other conflict, or a dirty or diverged local `master`,
   ends it here. The landing is announced as a request, the branch
   `land/<branch>`: a commit on HEAD with the landing's message and no
   files, so that no workflow runs for it. A request that replaces one
   of its branch that still waits keeps that one's place in the line. A
   script that stops at a conflict with master leaves its request, so
   the refitted feature stands where the first one did (D797).
2. It pushes that commit to `ci/landing`, which the server accepts only
   if the branch does not exist, with a commit on top for each other
   request that waits and merges, the oldest first, twelve at most
   ([D335](architecture.md#decision-records)). A repair of a test, check
   or proof on master that fails the runs of others goes before the
   rest, if its message ends with a trailer `Unblocks-Landings:` and
   what it repairs (D336). The branch is the lock: while a run without
   this feature holds it, the script waits, then starts again at 1 from
   the new master. Meanwhile it already merges what would follow that
   run, since a dozen requests take minutes to merge. When a run holds
   this feature, whoever started it, the script waits for that run. A
   lock left behind is taken over by moving the branch to the new
   landing's commit: at once when the lock's commit is on master already
   or CI failed on it, and otherwise when its CI runs have been over for
   30 minutes, since its threads then died. A run that passed is not
   thrown away: if its last request still stands and nobody has pushed
   it to master for five minutes, a script that waits does so, and then
   takes its own turn. The script that takes it over also ends the CI
   run of the commit it replaced, with GitHub's force-cancel: the push
   cancels that run, but the new one starts only when it is over, and a
   job that ignored the cancellation, or `gate` waiting for a runner,
   kept it open for 5 to 10 minutes (runs 51166855107 and 51162763926,
   2026-12-22). A landing whose script was cut off goes on when the same
   command is run again, as long as HEAD and the message are the same.
3. It waits for `gate`, and for `a11y-linux` and `fuzz` where the change
   started them. The first failure ends the run, with the command that
   prints the failed job's log. If the feature was alone in it, the
   landing has failed. Otherwise the next run takes at most half of the
   features of the one that failed, and so on until the culprit is
   alone; its landing fails, and the others go on.
   `just land --withdraw` takes a feature out, for an agent that sees in
   the log that it is at fault.
4. It re-checks local `master`, updates local `master` to the checked
   commit first (fast-forwarding its checked-out worktree if any, or
   resetting with `--keep` when landing directly from `master`), and
   only then pushes `refs/heads/master:refs/heads/master` to `origin`
   (rolling local `master` back if the push fails). Every script whose
   feature is in the run does this, and the first one's push counts. It
   deletes `ci/landing` and its request, which it also does when its
   feature fails alone.

**Who frees the lock** ([D142](architecture.md#decision-records),
2026-12-21). `just land` deletes `ci/landing` where the machine may
delete branches. A cloud session's git proxy lets it push but not
delete, so `.github/workflows/landing-lock.yml` does the same on GitHub:
on each push to master, and when a workflow run on `ci/landing` ends, it
runs `scripts/land.py --free`, which deletes the branch if its commit is
on master or CI failed on it, and the requests `land/*` that have landed
or were withdrawn. Nobody has to delete a branch by hand. A failure in
`ci` frees it when that whole run has ended; a landing that waits does
not wait for that, and takes the lock over at the first failure. A
commit that passed but never landed keeps the lock until the next
landing takes it over, 30 minutes after its runs ended.

It takes as long as CI's slowest gating job, so it runs in the
background. `just land-test` tests it against a throwaway repository. A
push to any other `ci/<task>` branch still gets a full run without
landing.

**Windows in a landing.** Since 2027-01-02 the job `clippy-windows`
compiles and lints everything on Windows, tests too, and `gate` needs it
([D1178](architecture.md#decision-records)). The tests themselves run
there every few hours (D1179).

**What a full run skips.** `ci.yml` has no path filter, so `gate` always
reports; its `plan` job (`.github/scripts/ci-plan.sh`) decides instead.
Documentation alone runs the `fmt` job only: Markdown, skills, REUSE and
the inventory test of `kyubi-e2e`, the one test that reads documents
(`docs/implementation/rust.md` and `docs/privacy-and-security.md`),
which `rustc` builds alone in seconds. A commit that reaches master
having passed on `ci/landing` runs nothing more there, unless a
lockfile, a workspace's `Cargo.toml` or the toolchain changed or one of
master's caches is missing. Then the jobs that save a cache run, and
since 2026-12-23 only those ([D228](architecture.md#decision-records)):
rust-cache saves caches only on master, since a run restores only its
own branch's caches and the default branch's (GitHub's
[dependency caching reference](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache),
read 2026-12-06).

`gate` needs every other job of the run except the trial jobs
`gui-windows`, `leak-os-windows` and `leak-os-linux`. A job that failed
or was cancelled fails it, and so does one skipped when `plan` asked for
all of them. Since D93 the 50-seed run of the view tests is a job of its
own (`test-ui`); it had held the gate back by seven minutes. Since
2026-12-23 it is two on each system, each with half of the tests
([D227](architecture.md#decision-records)). CodeQL and
`release-check.yml` run on master every few hours when what they read
changed ([D1179](architecture.md#decision-records)): they take 20 and 44
minutes, and did not gate before either.

**In a fork** the same workflows run in the fork, on its own allowance,
once its owner has enabled Actions on the Actions tab
([Workflows in forked repositories](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflows-in-forked-repositories),
read 2026-12-17). A workflow with a schedule (`fuzz`, `a11y-linux`,
`kani`, `ci-macos`, `ci-ui-stress`, `upstream`) has to be enabled there
by itself
([Disabling and enabling a workflow](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/disable-and-enable-workflows),
read 2026-12-17); landing works without them. Every script takes the
repository from this clone's `origin` (`scripts/origin_repo.py`),
because `gh` in a fork's clone may take the parent repository as its
default. `just land` lands on the fork's master, `just app-install`
installs the fork's build, and a pull request offers the work upstream,
where `ci.yml` checks it.

**Enforcement on GitHub.** The gate is the agents' discipline so far.
Since D93 the commit that lands is the one that was checked, so a
ruleset that requires `gate` would admit it, which D76's squash after
the check ruled out. GitHub's documentation says a required-status-check
rule allows a direct push of a commit whose checks passed elsewhere:
"After all required status checks pass, any commits must either be
pushed to another branch and then merged or pushed directly to the
protected branch"
([About protected branches](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches#require-status-checks-before-merging)),
and for rulesets "Choose which status checks must pass before the ref is
updated. When enabled, commits must first be pushed to another ref where
the checks pass"
([REST API endpoints for rules](https://docs.github.com/en/rest/repos/rules#create-a-repository-ruleset);
both read 2026-12-06). A check is matched by its name on the commit,
from any run, and a rule can pin its source to the GitHub Actions app
(`integration_id` 15368, read from a check run's `app.id` on
2026-12-06), so no one can set it by hand. The bypass list cannot tell
agents from the owner, since agents push with the owner's credentials,
so the ruleset would have none: the owner lands through `ci/landing`
like everyone else, and keeps the escape hatch of an administrator, who
can switch the ruleset off.

*Status, 2026-12-06: not turned on.* The probe that should confirm the
documented behaviour for this repository was not run: the agent session
that built the flow had its pushes refused by its own permission
settings, so no `ci/*` run and no test push happened.

*Status, 2026-12-07: the flow runs, and the ruleset is still off.* The
first `ci/*` run, 47721849142 on `ci/ci-gate`, passed every job, and the
same commit (`a3a1ab2`) went to master, whose run 47725510267 passed
too. `ci/s6a` and `ci/prove9` landed the same way, `ci/prove9` after a
failed run (47748643840, a clippy warning in every build job) and a fix
commit. `gh api repos/{owner}/{repo}/rulesets` returns an empty list and
master has no branch protection (both read 2026-12-07). The probe's
pushes to a branch that is not `ci/*` wait on the owner's go-ahead
(AGENTS.md). The probe, on a throwaway branch protected the same way
(create the branch first, then the ruleset, so updates rather than
creation are tested):

1. push a commit with no checks: expected refused;
2. push a commit whose `gate` passed on a `ci/*` branch: expected
   accepted;
3. push a tip whose `gate` passed but whose parent never ran CI: tells
   whether the rule reads only the tip;
4. push a documentation-only commit whose `gate` passed: expected
   accepted.

If it behaves as documented, the ruleset for master is created with
`gh api repos/{owner}/{repo}/rulesets --method POST --input <file>`,
from this body:

```json
{
  "name": "master: CI gate",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/heads/master"], "exclude": [] } },
  "bypass_actors": [],
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": false,
        "required_status_checks": [{ "context": "gate", "integration_id": 15368 }]
      }
    }
  ]
}
```

and switched off, should CI itself break, with
`gh api repos/{owner}/{repo}/rulesets/<id> --method PUT -f enforcement=disabled`
(`gh api repos/{owner}/{repo}/rulesets` lists the ID; the update
endpoint takes `enforcement` alone, as its body parameters are all
optional), or in the repository's Settings under Rules, Rulesets. Until
then the gate is the agents' discipline alone.

### CI-built binaries for live sessions

*Built, 2026-12-06; tested end to end on 2026-12-14.* `gui-windows`
uploads the artifact (the upload step passed on master `d6af243`'s run
47752327392, 2026-12-07). Installing from a local directory
(`scripts/ctl-fetch.sh --from <dir>`) into a throwaway worktree, then
`just e2e-up --fetched` and a launch, was tested on 2026-12-06 with no
cargo on the path, from a build made on the same machine. On 2026-12-14
`just ctl-fetch` downloaded the artifact of run 49199613632, checked it
against its sidecar and installed it, and `just e2e-up --fetched` seeded
the harness, but the fetched `kyubi.exe` exited with "could not open the
window: Creating DirectX renderer": gpui-pre-windows compiles its
shaders at run time from the build machine's cargo registry path when
`debug_assertions` is on, as it is in every automation build. Since
[D86](architecture.md#decision-records) the root `Cargo.toml` built that
one crate without debug assertions, so its build script compiled the
shaders into the binary (since D137, 2026-12-21, `gpui_renderer_d3d11`
does so in every profile and the override is gone). With it, the same
day, `just ctl-fetch` installed the artifact of run 49238794224, and the
fetched app launched against the harness, answered `snapshot` and
rendered its window ([TODO.md](../TODO.md), "`just ctl-fetch` end to
end", under Done). ci.yml's `gui-windows` job builds what
`just automation-build` builds on Windows (`kyubi` with the automation
feature under the dev profile, its build-ID sidecar, and `kyubi-ctl`)
and the seeder `kyubi-e2e-seed`, and uploads them as the artifact
`automation-windows-<sha>`, kept 14 days, before it tries the gui tier.
Since [D93](architecture.md#decision-records) `on-ci.yml` with
`setup=automation` makes the same artifact for any pushed commit, on
Windows or Linux (`automation-linux-<sha>`), without the rest of CI.
`just ctl-fetch [<commit>]` (`scripts/ctl-fetch.sh`) finds the commit's
artifact for the system it runs on (never one of a fork's pull request),
downloads it with `gh run download` as soon as it is uploaded, checks
the binary against its sidecar, and installs the files in
`target/kyubi-ctl/bin/dev/`, with a file `fetched` naming the commit.
`just automation-build` removes that file when it replaces the binary.
Then:

```sh
just ctl-fetch                   # the build of HEAD, once CI has made it
just e2e-up --fetched            # the harness, seeded by the fetched seeder
target/kyubi-ctl/bin/dev/kyubi-ctl.exe --instance <yours> launch --fixture default
```

The binaries find their worktree at run time: `kyubi-ctl` and the seeder
take the nearest directory above their own executable that holds this
workspace (`kyubi_e2e_peer::workspace_root`), and fall back to the one
they were built in only outside any worktree. So a binary built on a CI
runner uses the local worktree's `target/`, harness port and fixture
file. The fetched build is the pushed commit's, so a change visible in
the UI is pushed to its branch first, built by `on-ci.yml`, fetched and
checked live, and landed after.

### What the runs after a landing find

*Built, 2026-12-17* ([D93](architecture.md#decision-records)). Some
checks are too slow or too unreliable to hold a landing: the nightly
macOS, fuzz and accessibility runs, Windows (`ci-windows.yml`), the
end-to-end tiers (`ci-e2e.yml`), CodeQL, `release-check.yml` and the app
build. Master can therefore pass `gate` and still be broken on macOS or
Windows.

Only the app build follows each landing. Since 2027-01-02 the Windows,
end-to-end, CodeQL and release checks run one at a time on the newest
master, each at most every four hours and only if it changed since their
last good run ([D1177, D1179](architecture.md#decision-records)): each
landing's own runs took the runners that the next landing waited for.
`master-checks.yml` starts them after a landing, after one another and
at night; `python3 scripts/start_checks.py --dry-run` says which is due.
To check one commit sooner, start the workflow by hand:
`just gh workflow run ci-windows.yml --ref <branch>`.

`just attention` (`scripts/attention.py`) lists what they found: each
workflow whose newest verdict on master is a failure, the open issues a
workflow filed, and the open code scanning, Dependabot and secret
scanning alerts. A run that was cancelled or never got a runner is not a
verdict. `just land` prints the same list after each landing. It blocks
nothing, since the cause is usually another feature's. An agent fixes
what its own change caused and tells the user of the rest.

Asked to clear the list, take each entry in turn:

- **A failed workflow.** Read the log with the command given. Under it
  stand the landings since the workflow's last good run, oldest first:
  the cause is one of them, unless the test is flaky. A failure already
  in [TODO.md](../TODO.md) or fixed on master since needs no second fix.
  Check a fix where it failed:
  `just gh workflow run ci-macos.yml --ref <branch>` for macOS, and for
  a fuzz crash its input as a seed of the target.
- **A schedule GitHub starts no run on.** A new or changed `cron` line
  may never start, and GitHub doesn't say so. Let the workflow follow
  one that runs (`workflow_run`), as `master-checks.yml` does.
- **The `ci-macos` issue** closes itself at the next nightly run that
  passes.
- **A security alert.** Read the code it names. Fix a real one; its
  alert closes when the next scan on master no longer finds it. Dismiss
  a false one only with the user's go-ahead, with the reason as its
  comment. The repository is public: describe an unfixed vulnerability
  in no issue, commit message or file.

**Before a release**, push the version's tag and wait until every run it
started has passed: `app`, `ci-windows`, `ci-e2e`, `ci-macos`,
`ci-ui-stress` and `release-check` (`just gh run list --branch <tag>`),
and `packages` after `app`. A tag always starts all of their jobs.

### What kyubi waits for in other projects

*Built, 2026-12-23* ([D760](architecture.md#decision-records)).
[docs/upstream.toml](upstream.toml) lists every release, fix or decision
of another project that kyubi waits for: what has to happen there, what
is held up here, what to do then, and a check that a script can run. The
file's head explains the fields.

`just upstream` runs the checks. `upstream.yml` does so each Monday, and
when the list changes on master. What has come, or will not come in the
way expected, stands in one issue of this repository, which
`just attention` lists too. The issue gets a comment only when something
is new, and closes itself when nothing on the list needs a look. The
check reads and never writes elsewhere, and changes no dependency.

For a crate, only a release counts, once it is as old as
`.cargo/config.toml` asks. A fix that is merged but not released is no
reason to look.

**When a wait is over**, take the entry's `then`:

1. Read the change itself first. A check sees that a line of source or a
   version has changed, not that the change does what kyubi needs.
2. If it does, do the work, take the entry out of the list, and take its
   name out of the item, question or comment that waited.
3. If it does not, or only a first step has come, change the check to
   what is awaited now, for example the next release.

**To add a wait**, write an entry, and write "upstream wait" with its
name in backquotes where the work waits: an open item of
[TODO.md](../TODO.md), a question, or a comment in the code.
`just upstream-lint`, part of `just lint`, fails when the two do not
match. It also fails for an open item, a question under "Waiting on
upstream" or an exception in `deny.toml` that waits on another project
without naming an entry or linking to an issue that an entry checks. It
knows the usual phrases and links only, so a wait in other words can
still slip past.

An entry with `report = "not sent"` waits for something that nobody has
told the project. Look for a report there before writing that. The owner
sends reports. What the owner arranges, such as a domain
([Q18](open-questions.md#for-the-user)) or a Mac to test on, is not on
the list.

### The installed app

*Built, 2026-12-17* ([D93](architecture.md#decision-records)). `app.yml`
runs on master after each landing that changed more than documentation.
It builds `kyubi` and `kyubi-tor`, which kyubi starts from its own
directory, under the release profile for Windows and Linux, and uploads
them with the commit and the files' SHA-256 sums as `app-<os>-<commit>`,
kept 30 days.

`just app-install` (`scripts/app-install.py`) installs the newest such
build for the current user, with no administrator: on Windows in
`%LOCALAPPDATA%\Programs\Kyubi` with a Start menu entry, on Linux in
`$XDG_DATA_HOME/kyubi-app` with a link in `~/.local/bin`, a menu entry
and its icon. `--wait` waits for the build of `origin/master` as it
stands. An older build never replaces a newer one. The version replaced
is kept, and `--rollback` returns to it. A running kyubi keeps running
the old version until it is started again. The installed app uses the
platform's ordinary data directories, never a harness's
([D26](architecture.md#decision-records)), so it holds the user's real
accounts: an agent installs it and does not start, drive or stop it.

### The packages

*Built, 2026-12-23* ([D800](architecture.md#decision-records)).
`packages.yml` takes the programs of the finished `app.yml` run, makes
`Kyubi-<version>-x86_64-setup.exe` and
`Kyubi-<version>-x86_64.AppImage`, and keeps them with their SHA-256
sums as `packages-<commit>` for 30 days. It publishes nothing. Then it
tries both, each as an update of a package made the same way under the
version before:

- `packaging/windows/try.ps1` on a Windows runner: a silent install, the
  Start menu entry and its identity, a notification under kyubi's name,
  the Tor helper's answer, a start with a window, an update refused
  while kyubi runs and made once it is closed, the user's files
  unchanged, and a removal that leaves only them.
- `packaging/linux/try.sh` as a new user in a new container of each
  distribution that `packaging/linux/try.py` is given: the same over
  Xvfb, a session bus and a keyring, with the menu entry and icon
  checked, an update while kyubi runs, and a start without installing.

What they cannot show: how Windows warns about an unsigned installer (a
runner's download carries no mark of the web), a Wayland session, a real
graphics driver, and a kyubi that runs from a mounted AppImage: a
container unpacks it instead, and the mount is tried by itself.

### The player's FFmpeg

`kyubi-player` ([D851](architecture.md#decision-records)) plays with
FFmpeg's libraries, which `scripts/ffmpeg.py DIR` builds from pinned
source, with dav1d and zlib, in about three minutes on four cores. A
build of kyubi links them when `KYUBI_FFMPEG` names that directory:

```sh
python3 scripts/ffmpeg.py /tmp/ffmpeg
KYUBI_FFMPEG=/tmp/ffmpeg cargo nextest run -p kyubi-player
```

Without the variable everything still builds, and the program then says
of every file that it can't be played, and refuses every HEIC and AVIF
picture. So type checks, lints and the tests of other crates need no C
library. `kyubi-player`'s tests with real files (`tests/it/files.rs` and
`stills.rs`) are then not built, and its tests of a process that lies
still are.

CI builds it through the action `.github/actions/ffmpeg`, which takes it
from a cache where one holds what the script makes now. `app.yml` saves
that cache on master, for the packages' programs. In `ci.yml` the job
`player` runs `kyubi-player`'s tests with FFmpeg in it on Linux and
Windows, and `on-ci.yml` links it into the automation build that
`just ctl-fetch` installs. `scripts/release_build.py` refuses to build
`kyubi-player` without it, so no package can hold a player that plays
nothing.

The package links the C runtime in on Windows (D801), so FFmpeg is built
for that one. A development build takes the system's, and
`crates/kyubi-player/build.rs` then leaves the other out.

On Linux and macOS the script needs a C compiler, make, nasm, meson and
ninja. On Windows it runs in a shell of MSYS2, for its `make` and
`diffutils`, started from one with the compiler's environment
(`vcvars64.bat`), so that both find each other; MSYS2's own `link.exe`
hides the linker of the same name, so it has to be moved away first.

### What an agent runs before committing

**Decided** with [D93](architecture.md#decision-records), consistent
with [AGENTS.md](../AGENTS.md#committing): `just fmt`, then `just lint`,
which build nothing, and commit when they pass. Code is compiled, tested
and verified on CI, during the work as feedback
([CI while you work](#ci-while-you-work)) and once as the gate
([CI as the gate](#ci-as-the-gate)). `just lint` checks Markdown, the
skill mirror, REUSE, the format of the Rust files changed since the
merge base with `origin/master`, and runs the Verus API scan.

The recipes that compile still work locally, for a person who prefers
them or asks an agent to use them. `just check` adds to `just lint` the
cargo stages the changes can affect: clippy on each workspace whose
crates or build configuration changed, with warnings denied,
`cargo verus verify` on each verified crate whose sources or path
dependencies changed, and the erasure build of `kyubi-core` or
`kyubi-socks` when it changed. A change to the justfile, the toolchain
pin, `.cargo/` or the `check-*` scripts runs every stage, as
`just check all` does. `scripts/check-plan.py` decides;
[development.md](development.md#just-recipes) lists its rules, and
`just check-plan-test` checks them. `just ci` is CI's clippy, test and
verify jobs. A cold `just check` took 25 min 27 s and 3.2 GB in a new
worktree (2026-12-06, a laptop-class Windows machine shared with other
builds), and a cold `just ci` needs about 10 GB a worktree.

In addition:

- a change to `kyubi-net`, `kyubi-matrix`, the Tor helper or any egress
  path has the in-process leak tier and the trial OS-level one read in
  its landing's CI run;
- a change to a parser is fuzzed by fuzz.yml, which runs every target
  for 60 seconds on a landing that touches a fuzzed parser;
- a change visible in the UI is checked once in a live automation
  session with `kyubi-ctl` before it reaches `origin/master`: scripted
  on CI ([Anything else on CI](#anything-else-on-ci)) or on this machine
  from a build CI made
  ([CI-built binaries](#ci-built-binaries-for-live-sessions)), with the
  subcommands of [the agent loop](#the-agent-loop), and the commit
  message or the report says which subcommands were driven and against
  which scenario;
- a change that verifies a component or a verified island, or tries to
  and fails, adds its entry to
  [verification-ledger.md](verification-ledger.md) in the same commit
  ([D18](architecture.md#decision-records)), and a commit message calls
  code verified only when that entry says so, never because its tests
  pass;
- a change that adds, renames or removes a log event updates the pinned
  list ([Log event names](#7-log-event-names)) and says why in the
  commit message;
- a skipped layer is reported in the commit message as skipped, never as
  passed.

**Exit codes.** Each layer's recipe exits 0 when it passed and non-zero
when it failed. A skipped layer exits 0 only if it printed
`SKIPPED tier=<layer> reason=<reason>` and recorded the same entry in
`target/check/summary.json`, and only for a reason on a fixed list: a
tool not installed under [Q3](open-questions.md#for-the-user) (nightly,
cargo-insta, cargo-fuzz), no homeserver runtime, a test that runs only
in Linux CI (the Synapse and MAS tests on Windows), no elevation.

### One target directory per worktree

**Answered by the owner** on 2026-12-07
([Q156](open-questions.md#for-the-user)): `just check` builds into the
worktree's own `target/check`, which `scripts/check-target.sh` names
(`KYUBI_CHECK_TARGET` overrides), and a new worktree's directory is
seeded from the main checkout's. Until then every git worktree of a
checkout built into the main checkout's `target/check`, and that gave
wrong answers. On 2026-12-07 a worktree's `just check` passed a commit
clippy refuses, its Verus gate exited 0 without verifying, and clippy
failed on a field that existed only in another worktree's source
(TODO.md, Done, "`just quick` in the shared `target/quick`").

The cause, inferred at the time, is shown by `just check-target-test`.
Cargo hashes a workspace member by its path relative to the workspace,
so two worktrees' copies of a crate are one unit in one target
directory. It takes the unit as fresh when the last build, whichever
worktree made it, is newer than this worktree's sources, then replays
that build's diagnostics and checks dependent crates against its code.

**Seeding.** When the directory does not exist yet, `just check` runs
`scripts/check-seed.py`, which copies the main checkout's units of every
crate that is not a workspace member, keeping their files' times, while
it holds cargo's locks on the source's profiles. It copies none of the
members' units (both workspaces' members, from
`cargo metadata --no-deps`): a copied member unit is exactly the
replayed build above, since the copy is newer than the worktree's
sources. Dependency units are keyed by their registry path, which every
worktree shares, so cargo takes the copies as fresh. If a build holds a
lock on the source, or the source is missing, the directory starts empty
and the first run builds everything. The copy is a plain one (Python's
`shutil.copy2`); hard links were not used, since a rebuild that writes a
file in place would then change the main checkout's copy too (not
tested).

**The test.** `just check-target-test` builds a toy crate, which uses a
crate outside the workspace standing in for a registry dependency, in a
throwaway repository with three worktrees, one of which adds a clippy
warning and one another. In one shared directory a worktree's run
reports the other's warning (the control). In each worktree's own
directory each run reports only its own. In a directory seeded from the
shared one, the dependency is not checked again, a worktree without a
warning is clean, and the one with its own warning fails, with warnings
denied, on that warning alone. It fails against the old resolver and
against a seed that also copies the members' units (both tried on
2026-12-07). CI's verify jobs run it on Linux and Windows.

*Measured 2026-12-07*, on the Windows development machine with other
agents' builds sharing it, at master `d6af243`:

| First run in a new worktree | Wall time | Directory |
|---|---|---|
| unseeded (clippy, Verus and erasure run directly) | about 51 min: clippy 25 min 6 s and 10 min 33 s, Verus 8 min 28 s and 4 min 11 s, erasure 2 min 31 s | 3.2 GB, 14,024 files |
| seeded, `just check` whole | 11 min 16 s: the Markdown, REUSE and format checks about 5 min, the seed 87 s (2.5 GB copied, the units of 23 members left out), clippy 1 min 27 s and 25 s, Verus 2 min 43 s and 23 s, erasure 28 s | 3.3 GB, 14,031 files |

In the seeded run cargo checked only kyubi's own crates and the vendored
`gpui_tokio`; every registry crate was fresh, and both Verus runs
verified (3,097 and 124). A second seeded first run, with an unused
function added to `kyubi-platform` in that worktree alone, failed at
clippy on that function's `dead_code` warning, as it must (the seed took
55 s that time). Seeding saves time, not space: each worktree's
directory is as large as an unseeded one.

`just check` sweeps its own directory at most once a day (a `.swept`
stamp inside it, which the seed writes too, since the copies keep their
old times), as the sweep reads every file: a dry run over six worktrees'
directories took about two and a half minutes on 2026-12-07.
`just sweep` with no arguments visits the `target/check` of every
worktree `git worktree list` names, so a finished worktree's directory
goes once nothing has built in it for 72 hours. A worktree removed with
`git worktree remove` takes its directory with it (tried 2026-12-07).

## Open items

Every question this document depends on is numbered in
[open-questions.md](open-questions.md) and linked where it arises. Q74
and Q75 were raised by the matrix-sdk and gpui skills; the rest were
raised here.

- Answered by the user on 2026-11-29:
  [Q3](open-questions.md#for-the-user) (the stable toolchain, Verus,
  cargo-deny, cargo-nextest, cargo-vet and verusfmt are installed;
  nightly, cargo-insta and cargo-fuzz are not),
  [Q81](open-questions.md#for-the-user) (tuwunel by default,
  continuwuity second, in a dedicated WSL2 distribution on Windows and
  natively in Linux CI), [Q82](open-questions.md#for-the-user) (no MCP:
  agents drive kyubi from the shell with `kyubi-ctl`; D25),
  [Q83](open-questions.md#for-the-user) (`--data-root` in every build,
  `KYUBI_DATA_ROOT` in development builds only, a visible indicator in
  release builds; D26) and [Q105](open-questions.md#for-the-user) (no
  post-quantum or cipher changes; D23, answered anew in D720). Changing
  the audit policy on a development machine for the OS-level leak tier
  still needs the user's go-ahead, and no question records it.
- Answered by the user on 2026-12-07:
  [Q156](open-questions.md#for-the-user) (each worktree's `just check`
  builds in a `target/check` of its own, seeded from the main
  checkout's).
- Answered by the user on 2026-12-18:
  [Q84](open-questions.md#for-the-user) (Kani as a Linux CI job, D105).
- For the user: [Q85](open-questions.md#for-the-user) (a separate
  Windows session for synthesized keys).
- Settled by a test or prototype:
  [Q74](open-questions.md#settled-by-a-test-or-prototype) (loopback
  homeservers; answered 2026-11-30 by the harness allowlist, which D26
  keeps dev-only),
  [Q75](open-questions.md#settled-by-a-test-or-prototype) (gpui-base
  test support; answered 2026-12-22, not needed),
  [Q86](open-questions.md#settled-by-a-test-or-prototype)
  (`render_to_image` on live windows),
  [Q87](open-questions.md#settled-by-a-test-or-prototype) (activating
  AccessKit; answered 2026-12-03 by an external client),
  [Q88](open-questions.md#settled-by-a-test-or-prototype) (the UIA tree
  on Windows 11; answered 2026-12-03, its Invoke half 2026-12-14),
  [Q89](open-questions.md#settled-by-a-test-or-prototype) (AT-SPI under
  Xvfb), [Q90](open-questions.md#settled-by-a-test-or-prototype)
  (`auditpol` on GitHub runners),
  [Q91](open-questions.md#settled-by-a-test-or-prototype)
  (registration-token UIAA),
  [Q92](open-questions.md#settled-by-a-test-or-prototype) (Synapse
  v1.166.0 as the default; Q81 made tuwunel the default, so only the
  Synapse version for the tests that need Synapse is left),
  [Q12](open-questions.md#settled-by-a-test-or-prototype) (clearing a
  device name after OAuth),
  [Q94](open-questions.md#settled-by-a-test-or-prototype) (cargo-fuzz on
  Windows; answered 2026-12-06: it runs with MSVC's AddressSanitizer
  runtime), [Q95](open-questions.md#settled-by-a-test-or-prototype) (the
  Matrix proxy for agents against the harness),
  [Q96](open-questions.md#settled-by-a-test-or-prototype)
  (`test-support` at run time),
  [Q97](open-questions.md#settled-by-a-test-or-prototype) (driving MAS's
  login page), [Q98](open-questions.md#settled-by-a-test-or-prototype)
  (real IME composition),
  [Q99](open-questions.md#settled-by-a-test-or-prototype) (E2EE mocks
  through kyubi's constructor; answered yes, 2026-11-30),
  [Q100](open-questions.md#settled-by-a-test-or-prototype) (a live
  window under Xvfb; answered yes 2026-12-07 by `gui-linux`),
  [Q101](open-questions.md#settled-by-a-test-or-prototype) (peer
  credentials through interprocess).
- Moot since D25 (2026-11-29):
  [Q93](open-questions.md#settled-by-a-test-or-prototype) (which MCP
  revision clients negotiate with an rmcp server), because kyubi builds
  no MCP server.

## Decision records

This document holds no decision record of its own. The records it
carries out are in [architecture.md](architecture.md#decision-records):

- **D19** (superseded by D25 on how agents reach the endpoint): the
  automation endpoint, its gating, the harness allowlist, and redaction
  under D16. Its text was drafted in this document and now lives only in
  architecture.md. Its rules other than MCP (dev-only, compiled out of
  release builds, opt-in at run time, harness homeservers only, a local
  authenticated socket with a token and a discovery file,
  peer-credential checks, actions as the interface, redaction by
  default, review as egress) are kept by D25 and carried out in
  [Live automation of the running app](#live-automation-of-the-running-app).
- **D25** (accepted): agents drive kyubi from the shell through
  `kyubi-ctl` over the local socket protocol, and no MCP server is built
  ([Shape](#shape), [Subcommands](#subcommands),
  [The agent loop](#the-agent-loop)), with the crate-map rows for
  `kyubi-automation`, `kyubi-automation-proto`, `kyubi-ctl`,
  `kyubi-e2e-peer` and `kyubi-e2e`.
- **D26** (accepted): the data-root override, `--data-root` in every
  build and `KYUBI_DATA_ROOT` in development builds only, with the
  fixture credential store and the harness homeservers kept dev-only
  ([Gating](#gating-dev-builds-only),
  [Harness homeservers](#harness-homeservers-and-the-https-rule)).
- **D18** (accepted): what is verified versus tested, verified islands,
  sans-IO shells and the [verification ledger](verification-ledger.md).
- **D20** (accepted): the hostile-environment leak tests, the
  `system-proxy` ban and the client-recipe differential test.
- **D22** (proposed): [Log event names](#7-log-event-names) and
  `kyubi-ctl logs`.
- **D23** (accepted): nothing on the wire names kyubi.
  [What kyubi presents on the wire](#12-what-kyubi-presents-on-the-wire)
  holds its tests: the User-Agent against the pinned SDK, the header set
  and ClientHello goldens, and no device display name at login.
- D6, D15 and D16 throughout.
