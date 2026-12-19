---
name: rust
description: >-
  Write, review and configure Rust in any project. Use when editing
  a .rs file, Cargo.toml, Cargo.lock, rust-toolchain.toml,
  rustfmt.toml, clippy.toml, deny.toml or rust-analyzer.toml; for
  formatting, naming, lint levels, [workspace.lints] and #[expect];
  choosing, adding or upgrading a crate, or checking a version, feature
  or API against the lockfile; modern idioms and edition 2024 changes;
  error types, panics and API design; tokio tasks, actors, channels,
  locks and cancellation; unit, property, snapshot, mock-server and fuzz
  tests and Kani bounded model checking (#[kani::proof] harnesses, and
  when to pick Kani, proptest, a fuzzer or a proof);
  tracing, log levels and redaction; unsafe, secrets, build
  scripts and supply chain; Windows builds (MSVC, link.exe, CRLF); and
  reviewing or auditing Rust code. Holds an opinionated
  default stack, house style and lint set that a project may override,
  and the gotchas stale training knowledge gets wrong (Rust 1.100,
  rand 0.10, jiff 1.0, reqwest 0.13). Not for Verus specs and
  proofs (the verus skill), GPUI views (the gpui skill), or matrix-sdk
  behaviour (the matrix-sdk skill).
---

# Rust

This skill is a router. You know Rust. What it prevents is code written
from a memory of the ecosystem that is a year or more out of date, code
that is correct Rust and wrong for the project it lands in, and the
defects agents write confidently because they silence a compiler error.
The depth is in `references/`; load only what the task needs.

## First move: read the project's own conventions

Before applying anything here, read whatever exists, in this order:

1. The project's agent and contributor instructions (`AGENTS.md`,
   `CLAUDE.md`, `CONTRIBUTING.md`) and the design documents they point
   to: architecture, decision records, glossary. Use the glossary's
   terms in names.
2. The root `Cargo.toml` (`[workspace.package]`, `[workspace.lints]`,
   `[workspace.dependencies]`), `Cargo.lock`, `rust-toolchain.toml`,
   `rustfmt.toml`, `clippy.toml`, `deny.toml`, `.cargo/config.toml` and
   the justfile or Makefile. Find every workspace: any other
   `Cargo.toml` with a `[workspace]` table or its own `Cargo.lock` is a
   separate one.
3. The project's dependency record, if it keeps one, and the design
   document for the area you touch, with any open questions or TODO
   items about it.

**Project conventions win over every default in this skill**: tooling,
lint levels, layout, crate choices, style. Match the surrounding code
unless the task is to modernize it. Where the project has no opinion,
the defaults here are the proposal; say that you are introducing them.
Where its configuration and its documents disagree, say so and fix
whichever is wrong in the same change.

That rule does not license code you know to be wrong. Deprecated APIs,
hallucinated methods and removed crate forms are defects wherever they
appear, so new and edited code uses the current form even in a file
whose surroundings do not. Leave the rest of the file alone and say what
you found.

Facts in this skill carry labels: *checked* (read in a primary source),
*inferred* (reasoned from sources rather than read in one), *untested*
(never run). Version facts were checked on 2026-11-28 against the
crates.io API and the Rust 1.100.0 documentation and source. They are a
starting point: before relying on one, re-check it against the project's
`Cargo.lock` (`cargo metadata`, `cargo tree -i <crate>`) or the
crates.io API
([dependencies.md](references/dependencies.md#looking-things-up)).

## The default stack

Versions from the crates.io API on 2026-11-28. Never pin from this
table: pin from what Cargo resolves.

| Job | Default | Retired or rejected |
|---|---|---|
| Toolchain | An exact release in `rust-toolchain.toml` (`channel = "1.100.0"`) with rustfmt and clippy | an unpinned `stable`; whatever the machine has |
| Formatting | rustfmt with a three-line stable `rustfmt.toml`; `cargo verus fmt` (verusfmt 0.7.4) for Verus crates; Tombi 1.11.3 for TOML | nightly rustfmt options, `version = "Two"`, a second Rust formatter (genemichaels, prettier-plugin-rust), Taplo, cargo-sort |
| Lints | `[workspace.lints]` with pedantic plus cherry-picked restriction lints at `warn`, gated by `CARGO_BUILD_WARNINGS=deny` | `-D warnings`, `RUSTFLAGS=-Dwarnings`, per-crate `#![deny]` piles |
| Suppression | `#[expect(lint, reason = "...")]` | `#[allow]` |
| Errors | thiserror 2 in libraries; anyhow 1.0.105 in binaries and where a framework's API returns `anyhow::Result` | `Box<dyn Error>`, `String` errors, eyre, failure; miette outside a CLI's diagnostics |
| Async | tokio 1.54.1, one runtime per process; tokio-util `CancellationToken` and `TaskTracker`; futures-util | async-std, a second runtime |
| Locks and globals | `std::sync::Mutex`, `LazyLock`, `OnceLock` | parking_lot by reflex, lazy_static, once_cell |
| Time | jiff 1.0.3 (`ZonedDateTime`, `Timestamp`) | chrono (unmaintained), humantime, `jiff::Zoned` |
| Random | rand 0.10.4 (`RngExt`, `SysRng`) | `thread_rng`, `gen`, `OsRng` |
| Logging | tracing 0.1.44 with written-out event names; tracing-subscriber 0.3.23 in the binary only | log, env_logger, `println!` for diagnostics |
| Tests | cargo-nextest 0.9.152 plus `cargo test --doc`; proptest 1.12.0; insta 1.49.0; rstest 0.29.0; hand-written fakes behind project-owned traits | mocks by default, golden files by hand, the `assert_matches` crate |
| Supply chain | cargo-deny 0.22.2; cargo-vet 0.10.3 before a release; `cargo::unused_dependencies` | cargo-audit (duplicate), cargo-udeps, cargo-machete |
| Watch | bacon 3.26.0 (AGPL-3.0, a separately installed tool) | cargo-watch (archived) |

## Route by task

| Read | When the task is |
|---|---|
| [references/style.md](references/style.md) | Formatting, `rustfmt.toml`, verusfmt, imports, naming, module layout, comments, doc comments, `Cargo.toml` layout, Tombi, editor setup |
| [references/lints.md](references/lints.md) | `[workspace.lints]`, `clippy.toml`, `disallowed-methods`, `#[expect]`, a lint that fires or should, running clippy |
| [references/modern-rust.md](references/modern-rust.md) | Choosing an idiom, edition 2024 semantics, whether an API is stable on a given release, replacing a crate std now covers |
| [references/libraries.md](references/libraries.md) | Choosing a crate for a domain, advisory floors, crates to avoid, licences the defaults need |
| [references/dependencies.md](references/dependencies.md) | Adding, upgrading or removing a crate; features; pins; `deny.toml`; reading locked source; checking an API exists; recalled API forms that changed |
| [references/errors-and-api.md](references/errors-and-api.md) | Error types, `?`, panics, `expect` messages, signatures, generics, newtypes, conversions, ownership, visibility |
| [references/async.md](references/async.md) | tokio tasks, actors and sans-IO step functions, channels, `select!`, intervals, locks across `.await`, blocking work, subprocesses, cancellation, a second executor, async tests |
| [references/testing.md](references/testing.md) | Writing or running tests of any kind, fixtures, snapshots, mock HTTP servers, fuzzing, Kani bounded model checking and when to choose it, Miri, coverage, privacy tests |
| [references/tooling.md](references/tooling.md) | Cargo features of 1.82 to 1.100, the publish-age cooldown, `[profile.*]`, a `just` pipeline, CI, tool installs, build speed, rust-analyzer |
| [references/security.md](references/security.md) | `unsafe`, secrets, a network boundary, proxies, untrusted input, build scripts, supply chain |
| [references/logging.md](references/logging.md) | `tracing` spans and events, event names, structured records, redaction, `#[instrument]`, levels, the subscriber, panic messages |
| [references/code-review.md](references/code-review.md) | Reviewing a diff or auditing a crate; reporting findings |
| [references/windows.md](references/windows.md) | Building or scripting on Windows: MSVC, the linker, NASM, line endings, shells, paths, console, platform calls |

Cross-cutting tasks load several:

- Reviewing: `code-review.md`, then `security.md`, then the topic file
  for what the diff touches.
- A first workspace commit: `style.md`, `lints.md`, `dependencies.md`,
  `tooling.md`, `testing.md`, in that order.
- Network, sync or account code: `async.md`, `security.md`,
  `logging.md`, and the matrix-sdk skill if it uses matrix-sdk.
- Code crossing between GPUI and tokio: `async.md`, and the gpui skill.

## Gotchas that apply on every task

1. **The environment is the referee, never recall.** Versions, features,
   lint names, config keys and API shapes come from the pinned
   toolchain's docs, `Cargo.lock` and the locked source, or from the
   crates.io API before code exists
   ([dependencies.md](references/dependencies.md#looking-things-up)).
   Training data is a year or more stale: on 2026-11-28 rand is 0.10
   (`RngExt`), jiff is 1.0 (`ZonedDateTime`), syn is 3, toml is 1.2,
   reqwest is 0.13 (feature `rustls`, not `rustls-tls`), and chrono and
   bincode are out. A deprecated API still compiles, so a green build
   does not prove it current.
2. **Pin the patch release.** `channel = "1.100"` in
   `rust-toolchain.toml` resolves to the newest 1.100.x (1.100.1 since
   2026-11-27); write `channel = "1.100.0"` when a tool such as Verus
   names an exact toolchain. `rust-version = "1.100"` in `Cargo.toml` is
   a minimum, not a pin. rustup auto-installs the pinned toolchain on
   the first `cargo` command, a download to clear with the user first
   where installs need consent (`RUSTUP_AUTO_INSTALL=0` opts out).
   Return-type notation, `try` blocks, default field values,
   `profile.trim-paths` and `Error::sources` are not stable on 1.100.0
   ([modern-rust.md](references/modern-rust.md#not-stable-on-11000)).
3. **If the project keeps a pure or verified core, decision logic goes
   there.** Before writing a function in a shell crate, apply the
   placement test: could it be written over plain data (integers,
   strings, `Vec`, enums, structs) once its inputs were converted? If
   so, it belongs in the core, and the shell only converts inputs, calls
   the core and carries out the answer. Convenience is never the
   exception. In a Verus core, a trivially true or weakened `ensures`,
   or logic moved out of `verus!` to dodge a proof, is a defect: leave
   the hard proof as an open, failing item and say so (the verus skill).
4. **Async code is a shell around synchronous steps.** Keep every
   `.await`, task and timeout in the async code, and write the logic
   between two awaits as a synchronous step function (state and input
   in, next state and actions out), as `rustls` and `quinn-proto` do. It
   is then testable without a runtime and can move into a core. A
   decision buried inside an `async fn` is a review finding
   ([async.md](references/async.md#actors-and-sans-io-steps)).
5. **Every workspace is separate.** A nested workspace (one with its own
   `[workspace]` and `Cargo.lock`, often split off because two crates
   share a `links` value) needs its own cargo invocation
   (`-m sub/Cargo.toml`), lockfile, lint block and `clippy.toml`. Clippy
   uses the first `clippy.toml` it finds walking up and never merges
   files. A root `cargo fmt` or `cargo tree` does not reach it.
6. **If the project routes all HTTP through one constructor, never build
   a client anywhere else.** `reqwest::Client::new()`,
   `Client::builder()` and `Default::default()` each build a client the
   project's proxy and TLS policy never sees; `Default` is a trait impl,
   which `disallowed-methods` cannot catch, so disallow the types too.
   `matrix_sdk::Client::builder()` without `.http_client(..)` builds its
   own reqwest client. reqwest reads `HTTP_PROXY`, `HTTPS_PROXY` and
   `ALL_PROXY` unless `.proxy(..)` or `.no_proxy()` is called, and its
   `system-proxy` feature reads the OS settings; a project that must not
   leak through an ambient proxy gives every client exactly one explicit
   route ([security.md](references/security.md#a-network-boundary)).
7. **No sensitive identifiers or secrets in text that leaves the call
   site.** User IDs, room or document IDs, hostnames tied to a user,
   tokens and message bodies stay out of log lines, panic and error
   messages, and file or keyring names. `#[tracing::instrument]` records
   every argument unless told otherwise: always `skip_all`, then add
   fields by hand. A foreign error's `Display` can print URLs and
   identifiers. Fixtures use synthetic identifiers on reserved domains
   (`example.org`), never ones from a real account
   ([logging.md](references/logging.md#what-a-field-may-hold)).
8. **Default clippy is silent on most agent defects.** `unwrap()`,
   `let _ = result`, `todo!()` and `print!` are restriction lints. The
   proposed workspace block turns the useful ones on at `warn`, and CI
   fails on warnings through `CARGO_BUILD_WARNINGS=deny` (Cargo 1.97).
   Never `-D warnings`: it invalidates the build cache
   ([lints.md](references/lints.md)).
9. **Suppress with `#[expect(lint, reason = "...")]`,** on the smallest
   item, with a reason that states a fact. `#[expect(clippy::x)]` is
   checked only under clippy, never by `cargo check`.
10. **Workspace lints cannot be overridden in a member manifest,** and
    `forbid` cannot be lowered. So `unsafe_code = "deny"` goes in the
    workspace block and `#![forbid(unsafe_code)]` at the root of every
    crate that can never need unsafe. Whether a crate using
    `inventory::submit!` compiles under `forbid` on 1.100.0 is untested
    ([security.md](references/security.md#the-unsafe-policy)).
    `std::env::set_var` is `unsafe` in edition 2024: pass configuration
    explicitly.
11. **Cargo features unify across the graph.** One crate enabling
    reqwest's `system-proxy`, `native-tls` or `cookies`, or jsonschema's
    resolvers, turns it on for every crate in the workspace. Run
    `cargo tree -e features -i <crate>` before touching features.
12. **rustfmt ignores nightly options on stable with only a warning**
    (`imports_granularity`, `group_imports`, `wrap_comments`) and still
    exits 0, so import grouping is a hand-kept rule. rustfmt does not
    format inside brace macros such as `verus!`; verusfmt does, and its
    `--edition` defaults to 2021 ([style.md](references/style.md)).
13. **Never await a tokio future on another executor.** A future that
    uses tokio's I/O or timers (reqwest, `tokio::time`, matrix-sdk),
    awaited on GPUI's executor or `futures::executor`, compiles and
    panics with "there is no reactor running". Spawn it on the runtime
    and send the result back
    ([async.md](references/async.md#a-second-executor)).
14. **Never hold a lock guard, `RefCell` borrow or entered span across
    `.await`,** and do not lock inside a `match` scrutinee, whose
    temporaries live for every arm. The std `Mutex` is the default in
    async code; the guard's scope is the bug
    ([async.md](references/async.md#locks)).
15. **Tests are evidence, not obstacles.** Never edit an assertion,
    delete a test, add `#[ignore]` or run `cargo insta accept` to get
    green; that is a separate finding needing a stated reason. nextest
    does not run doctests, so the pipeline runs `cargo test --doc` too
    ([testing.md](references/testing.md)).
16. **Shell scripts on Windows lie about tools and bytes.** Git Bash's
    `/usr/bin/link` shadows MSVC's `link.exe`, PowerShell's
    `Set-Content` writes CRLF into an LF tree, and
    `CARGO_BUILD_WARNINGS=deny cargo ...` is POSIX syntax
    ([windows.md](references/windows.md)).
17. **Adapted code keeps its notices.** Code copied or adapted from
    another project keeps its copyright and licence notices, gets a
    comment at its top recording its origin (crate, commit, path), and
    is under a licence compatible with the project's. GPL-2.0-only code
    cannot enter a GPL-3.0 or Apache-2.0 project.
18. **Inside `verus!`, the Verus subset rules,** not this skill's
    idioms. Whether Verus accepts let chains, if-let guards, `!` in type
    position or `use<..>` was untested on 2026-11-28, and so was how
    clippy treats `verus!` code. `vstd` is edition 2021; check which
    edition the verified crates use before passing `--edition`.

## Writing versus reviewing

Writing: apply gotcha 3 before each new function if the project has a
core, route by the table, load the topic files, match the workspace
configuration, and leave the toolchain green in every workspace touched
before calling the work done: the formatter check, clippy and rustdoc
with `CARGO_BUILD_WARNINGS=deny`, nextest plus `cargo test --doc`, and
`cargo deny check`, through the project's check recipe where one exists.
Code with a network call, a cache, a fallback or a subprocess gets a
diagnostic channel
([logging.md](references/logging.md#when-to-add-logging)), or a sentence
saying why not.

Reviewing: run the machines first, then walk the agent-defect checklist
in [code-review.md](references/code-review.md), which leads with
misplaced decisions and weakened tests, then spend attention on
correctness, silent failures, identifier leaks and the network boundary.
Report each finding as severity, symptom, cause, consequence, fix and
detector.
