# Testing

Where tests live, how they run, and the tools for each kind. A project's
existing test layout wins. Versions are from the crates.io API on
2026-11-28; code sketches are unchecked. Tool documentation: nextest
<https://nexte.st/docs/>, insta <https://github.com/mitsuhiko/insta>,
proptest <https://github.com/proptest-rs/proptest>, cargo-fuzz
<https://github.com/rust-fuzz/cargo-fuzz> and the Rust Fuzz Book
<https://rust-fuzz.github.io/book/>, Miri
<https://github.com/rust-lang/miri>, cargo-llvm-cov
<https://github.com/taiki-e/cargo-llvm-cov>.

## Contents

- [Where tests live](#where-tests-live)
- [Running tests](#running-tests)
- [Unit and table tests](#unit-and-table-tests)
- [Fixtures with rstest](#fixtures-with-rstest)
- [Property tests with proptest](#property-tests-with-proptest)
- [Snapshot tests with insta](#snapshot-tests-with-insta)
- [Fakes over mocks](#fakes-over-mocks)
- [Mock HTTP servers](#mock-http-servers)
- [Fuzzing](#fuzzing)
- [Bounded model checking with Kani](#bounded-model-checking-with-kani)
- [Miri, sanitizers, coverage, benchmarks](#miri-sanitizers-coverage-benchmarks)
- [Privacy tests](#privacy-tests)
- [Fixtures and identifiers](#fixtures-and-identifiers)
- [Keeping tests honest](#keeping-tests-honest)

## Where tests live

| Code | Tests live in | Harness |
|---|---|---|
| A Verus-verified crate | A consuming shell crate, so `vstd` stays its only dependency, dev-dependencies included | `#[test]`, proptest |
| Parsers and config readers | In-crate units; `tests/it/` for file round trips | `#[test]`, proptest, insta, fuzz |
| Network and sync crates | In-crate; `tests/it/` for mock-server flows | `#[tokio::test]` |
| GPUI views | In-crate | `#[gpui::test]` with a fake behind the project's handle trait (the gpui skill) |

- Unit tests go in `#[cfg(test)] mod tests { use super::*; ... }` at the
  bottom of the file. They may test that module's private functions.
- Integration tests are **one binary per crate**: `tests/it/main.rs`
  with submodules. Each file directly under `tests/` links its own
  executable, which is slow, especially on MSVC.
- `#[cfg(test)]` items are invisible to other crates. Share helpers
  through a `publish = false` test-support crate used only as a
  dev-dependency, or behind a `testing` feature gating
  `#[cfg(any(test, feature = "testing"))] pub mod test_utils;`, which is
  matrix-sdk's own pattern.

## Running tests

For each workspace:

```sh
cargo nextest run --workspace --locked          # cargo-nextest 0.9.152
cargo test --doc --workspace --locked           # nextest does not run doctests
```

- nextest's docs: "run doctests in a separate step with
  `cargo test --doc`". Without the second command, doc examples rot.
- Keep `cargo test` sufficient, and let nothing depend on nextest's
  behaviour. nextest runs each test in its own process, so
  process-global state (a tracing subscriber, a `LazyLock` cache) is
  fresh per test under nextest and shared under `cargo test`. A test
  that passes under one and fails under the other depends on that state:
  fix the test.
- `.config/nextest.toml`:

```toml
nextest-version = { required = "0.9.152" }

[profile.default]
slow-timeout = { period = "60s", terminate-after = 3 }

[profile.ci]
fail-fast = false

[profile.ci.junit]
path = "junit.xml"
```

No `retries`: a flaky test is a bug, not something to retry into green.
Profile names may not start with `default-`.

## Unit and table tests

- Name each test for the behaviour:
  `close_last_panel_in_split_promotes_sibling`.
- A bug fix starts with a failing regression test. Watch it fail first.
- To show a test catches its regression, remove the fix with a scripted
  edit and restore it the same way. Never `git checkout -- <file>`: it
  discards any other uncommitted work in that file, including another
  agent's.
- `assert_matches!` from std (1.96), after `use std::assert_matches;`.
  Not the `assert_matches` crate.
- `unwrap`, `expect`, `panic!` and `println!` are allowed in tests
  (`clippy.toml`); `dbg!` is not.

## Fixtures with rstest

rstest 0.29.0 (MSRV 1.85; frequent breaking 0.x releases, so pin the
minor) for fixtures and parameter tables:

```rust
// Unchecked sketch.
#[rstest]
#[case::empty("", Err(ScopeParseError::Empty))]
#[case::room("room", Ok(Scope::Room))]
fn parses_scope_names(#[case] input: &str, #[case] expected: Result<Scope, ScopeParseError>) {
    assert_eq!(input.parse::<Scope>(), expected);
}
```

A `const` slice of `(name, input, expected)` and one loop that reports
the failing row by name is fine too, and needs no dependency.

## Property tests with proptest

proptest 1.12.0 (proptest-derive 0.9.0, proptest-state-machine 0.9.0).
Use it where the input space is too wide for examples: parsers, round
trips, edit sequences on a tree, a resolver against a naive reference,
lossless edits of a config format, differential tests of a parser
against a reference library, applying diff batches.

```rust
// Unchecked sketch.
proptest! {
    #[test]
    fn edits_conserve_panels(ops in vec(layout_op(), 0..64)) {
        let mut tree = Layout::single(PanelId::first());
        let mut expected = BTreeSet::from([PanelId::first()]);
        for op in ops {
            if tree.apply(op.clone()).is_ok() {
                apply_to_reference(&mut expected, &op);
            }
        }
        prop_assert_eq!(tree.panel_set(), expected);
    }
}
```

- Assert properties without mirroring the implementation:
  `parse(format(x)) == x`, "the set is conserved", "no input panics".
  For parsers and encoders, generate structured expected values and
  format them rather than generating raw strings and reimplementing the
  parser in the test.
- A property test of a verified function checks the *spec*: write the
  reference model from the design's prose, not from the Verus spec, and
  name the property it exercises. Avoid reference models that merely
  restate a flat predicate line for line; prefer a simpler independent
  formulation or behavioural invariants.
- Add every counterexample a property test finds as a fixed `#[test]`
  regression case: `proptest-regressions/` files store RNG seeds that
  silently stop reproducing the original bug once the strategy changes.
  Commit `proptest-regressions/` only if the project uses seed
  persistence; otherwise gitignore them.
- `quickcheck` 1.1.0 and `bolero` 0.13.7 exist; bolero only if fuzz and
  property targets should share one harness.

## Snapshot tests with insta

insta 1.49.0 with cargo-insta 1.49.0, for output too large to write by
hand: generated JSON Schemas, keymap schemas, rendered diagnostics, a
sanitizer's output on HTML samples.

- Features are opt-in: `json`, `yaml`, `redactions`. Use redactions for
  values that change per run (random IDs, keyed-hash tags, ports,
  timestamps), not string post-processing.
- Snapshots live under `snapshots/` beside the test, are committed, and
  are LF ([windows.md](windows.md)).
- CI: `cargo insta test --check --unreferenced=reject`
  (`--test-runner nextest` is supported). `INSTA_UPDATE` defaults to
  `no` on CI.
- **Never run `cargo insta accept`, or set `INSTA_UPDATE=always`, to
  make a test pass.** Review with `cargo insta review` or
  `cargo insta pending-snapshots`, and justify each changed snapshot in
  the commit body. A snapshot diff is the test result.

## Fakes over mocks

- Put a boundary behind a trait the project owns and write a
  hand-written fake. A fake for a service handle holds scripted streams,
  results and status values, and records every command the caller sent;
  assert on the recorded commands.
- mockall 0.15.0 only for a wide trait where the call expectations are
  themselves the assertion.
- Build library objects through the library's own builders or parsers
  (matrix-sdk-test's `EventFactory` and `SyncResponseBuilder`,
  `serde_json` into the library's types), never by filling structs by
  hand. A hand-built object encodes the assumption under test and passes
  where the real parser disagrees.

## Mock HTTP servers

wiremock 0.6.5 is the general choice; it binds plain-HTTP loopback, so
it cannot stand in for a SOCKS proxy or Tor.

**matrix-sdk** has its own. Checked at the `matrix-sdk-0.20.0` tag:
`matrix_sdk::test_utils` is compiled under
`cfg(any(test, feature = "testing"))`, and
`test_utils::mocks::MatrixMockServer` wraps a wiremock `MockServer` with
more than 100 `mock_*` endpoint builders. The `testing` feature turns on
`wiremock` 0.6.5 and `matrix-sdk-test`. **Neither is on docs.rs**, which
builds without `testing`: read the source at the tag.

```toml
[dev-dependencies]
matrix-sdk = { workspace = true, features = ["testing"] }
matrix-sdk-test = { workspace = true }   # =0.20.0, the same release as matrix-sdk; MSRV 1.96
tokio = { workspace = true, features = ["macros", "rt-multi-thread", "test-util"] }
```

```rust
// Unchecked sketch.
#[tokio::test]
async fn discovers_simplified_sliding_sync() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().with_simplified_sliding_sync().ok().mount().await;
    let client = build_client_for_test(&server.uri()).await; // the project's own constructor
    // ... assert the session reaches "synced", not "unsupported"
}
```

- Keep `testing` in `[dev-dependencies]`. In `[dependencies]` it
  compiles wiremock and the helpers into the shipped binary.
- `server.client_builder()` builds with `Client::builder()` and no
  `.http_client(..)`, so a test through it exercises matrix-sdk, not the
  project's network path. Tests of the project's own client constructor
  point it at `server.uri()` with a direct (unproxied) client.
- `matrix-sdk-test` provides `async_test`, `event_factory`,
  `SyncResponseBuilder`, `JoinedRoomBuilder`, `InvitedRoomBuilder`,
  `LeftRoomBuilder`, `test_json` and `ruma_response_from_json`.
- Give each server capability its own mock server (one advertising the
  spec version, one only a stable flag, one only an unstable flag, one
  nothing), so every discovery branch is tested.
- wiremock had no release from 2025-08 to 2026-11-28 but has no
  advisory, and matrix-sdk depends on it. Take its version from
  matrix-sdk.

## Fuzzing

cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13. Good targets: protocol
state machines fed byte by byte, config readers on arbitrary bytes, HTML
sanitizers, keymap or query parsers.

- cargo-fuzz needs **nightly**. Use a pinned, dated nightly in CI
  (`cargo +nightly-YYYY-MM-DD fuzz run <target>`); `+toolchain` beats
  `rust-toolchain.toml`.
- cargo-fuzz's README says it works "only on Unix-like operating systems
  (not Windows)", while the Rust Fuzz Book has a Windows chapter using
  MSVC's AddressSanitizer
  (<https://rust-fuzz.github.io/book/cargo-fuzz/windows.html>). The
  sources conflict, so fuzz on Linux CI.
- `fuzz/` is its own workspace. Give it the same lints, keep it out of
  the main members, and allow libfuzzer-sys's `NCSA` licence for that
  crate alone in `deny.toml`.
- Seed corpora from recorded fixtures. Every crash becomes a fixed
  regression test in the ordinary suite.
- afl.rs 0.19.0 runs on Linux and macOS only.

## Bounded model checking with Kani

Kani (kani-verifier 0.68.0, 2026-09-16, MIT OR Apache-2.0) checks a
harness for every input up to a bound: panics, arithmetic overflow,
division by zero, out-of-bounds access, invalid shifts, float-to-int
conversions, pointer validity, memory leaks and failed `assert!`s, with
CBMC underneath (6.11.0 with the CaDiCaL 3.0.0 solver in a CI run of
0.68.0 on 2026-12-18). Facts here were *checked* on 2026-12-18 against
the `kani-0.68.0` tag of <https://github.com/model-checking/kani> (its
`docs/src/`, rendered at <https://model-checking.github.io/kani/>) and
the Kani blog <https://model-checking.github.io/kani-verifier-blog/>,
unless marked.

**Which tool.** Kani's own comparison (`docs/src/tool-comparison.md`)
and published experience support this split (*inferred* as a rule):

| Use | When |
|---|---|
| A deductive proof (Verus) | The property must hold for every input size, and the logic can live in a verified core. Kani's termination measures are integers on loops only (loop-contracts page). |
| Kani | Exhaustive checks, up to a bound, of code no proof covers: arithmetic, indexing and slicing, small hand-written parsers, numeric conversions, `unsafe`. Little annotation. |
| A property test (proptest) | Inputs too large for a bound, code over heavy std collections, async or I/O, and fast `cargo test` feedback. It samples and never proves. |
| A fuzzer | Long runs over untrusted bytes at sizes Kani cannot reach, assuming nothing about the input's validity. |

They stack: s2n-quic runs the same Bolero harness under fuzzers and
Kani, and Kani found a counterexample in about 20 s that libFuzzer had
missed in 16 million inputs (blog, 2023-05-30); Firecracker's harnesses
found five rate-limiter bugs and a guest-triggerable panic (blog,
2023-08-31). A harness never stands in for moving a decision into a
verified core.

**Harness shape.** Put harnesses beside the code under `#[cfg(kani)]`,
which `cargo kani` sets for the crate and its dependencies
(`cfg(kani_host)` for build scripts and proc macros), and declare the
cfg in `[lints.rust] unexpected_cfgs`'s `check-cfg` or every
`#[cfg(kani)]` warns. The `kani` crate ships with Kani, not crates.io;
derive with `#[cfg_attr(kani, derive(kani::Arbitrary))]`.

```rust
// Unchecked sketch.
#[cfg(kani)]
mod model_check {
    /// No panic on any input of exactly N bytes; parts tile the input.
    fn parse_lists_every_byte<const N: usize>() {
        let bytes: [u8; N] = kani::any();
        if let Some(parts) = super::parse(&bytes) {
            assert!(parts.last().is_some_and(|p| p.end == N));
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn parse_of_8_bytes_lists_every_byte() {
        parse_lists_every_byte::<8>();
    }
}
```

- `kani::any::<T>()` gives every valid value of `T`; `any_where` and
  `kani::assume` narrow it. A fixed array plus a symbolic length gives
  every slice up to a bound (`kani::slice::any_slice_of_array` does the
  same); `kani::vec::any_vec::<T, MAX>()` and
  `kani::bounded_any::<T, N>()` give bounded collections. A symbolic
  length costs far more than a fixed one when the code pushes to a `Vec`
  in a loop: prefer a fixed-length array and one harness per length
  (below).
- `#[kani::unwind(N)]` unrolls every loop N times, where N is the most
  iterations plus one (a `break` can need two or three more). Too small
  a bound fails with "unwinding assertion", never a silent pass; without
  the attribute Kani may unwind forever. `--default-unwind N` sets one
  for harnesses without it.
- State a property, not only "no panic": a parse covers its input in
  order, a conversion reads back, a clamp stays in range. Integers and
  floats of any value are cheap to check exhaustively; byte arrays of a
  few dozen are practical.
- An over-constrained harness passes vacuously: an `assume(false)` path
  reports its checks UNREACHABLE, which counts as passing. Add
  `kani::cover!(cond)` for the corner cases the proof must include; it
  reports SATISFIED, UNSATISFIABLE or UNREACHABLE. The verdict ignores
  covers (`verification_outcome_from_properties` in
  `kani-driver/src/call_cbmc.rs` fails only on FAILURE or ERROR), so a
  CI job that relies on covers checks their lines in the output itself.

**Unstable in 0.68.0.** Each needs `-Z <feature>` on the command line
(the `UnstableFeature` enum in `kani_metadata/src/unstable.rs`):

- function contracts (`#[kani::requires]`, `#[kani::ensures]`,
  `#[kani::modifies]`, `#[kani::proof_for_contract(f)]`):
  `-Z function-contracts`;
- `#[kani::stub(original, replacement)]`, `stub_set!` and
  `#[kani::use_stub_set]`: `-Z stubbing`; `#[kani::stub_verified(f)]`,
  which replaces `f` by its proved contract: both flags, as Kani's own
  tests pass them;
- loop contracts (`#[kani::loop_invariant]`, `loop_modifies`,
  `loop_decreases`): `-Z loop-contracts`, and the crate needs
  `#![feature(stmt_expr_attributes, proc_macro_hygiene)]`, which a
  stable-pinned crate can gate with `cfg_attr(kani, ...)` (*inferred*);
- concrete playback: `-Z concrete-playback --concrete-playback=print`
  (or `inplace`) writes a `#[test]` that replays a counterexample under
  `cargo kani playback`. That test needs the `kani` crate, so keep the
  regression as an ordinary unit test with the printed values written
  out (*inferred*);
- `--coverage` (`-Z source-coverage`), autoharness, and the options
  behind `-Z unstable-options` (`--prove-safety-only`,
  `--harness-timeout`, `--cbmc-args`).

Stable: `any`, `any_where`, `assume`, `cover!`, `bounded_any`,
`#[kani::unwind]`, `#[kani::solver]`, `#[kani::should_panic]`, and the
flags `--harness`, `--exact`, `--unwind`, `--default-unwind`,
`--solver`, `-j` (with `--output-format terse`), `--fail-fast` and
`--sarif`.

**What Kani handles poorly.** Unsupported constructs matter only where a
harness reaches them (`docs/src/rust-feature-support.md`,
`docs/src/soundness.md`, `docs/src/debugging-slow-proofs.md`):

- `async`/`.await` is unsupported; threads compile as sequential code
  and data races are not found (use loom or shuttle);
- inline assembly and FFI (C linking needs `-Z c-ffi`), I/O, clocks,
  randomness (`getrandom`) and environment reads: stub them or keep them
  out of reach;
- `HashMap::new()` with `RandomState` fails (issues
  [#723](https://github.com/model-checking/kani/issues/723) and
  [#5101](https://github.com/model-checking/kani/issues/5101), open on
  2026-12-18): use `BTreeMap`, an array or a deterministic hasher;
- strings, UTF-8 validation, formatting, large collections and wide
  multiplication or division are expensive; `sin`, `cos`, `sqrt`, `exp`,
  `log`, `pow` and `fma` are over-approximated (spurious failures),
  while `floor`, `ceil`, `round` and `trunc` are exact;
- panic unwinding is not modelled.

**What a first suite taught** (*tested*: one CI job per harness, 30
minutes each, on 2026-12-18 and 19; trials of a client's media, settings
and network code):

- Symbolic lengths with `Vec` pushes in nested loops never finished; the
  same parsers on fixed `[u8; N]` arrays finished, most in under a
  minute of solving. Cost grows steeply with N: a format sniffer took 1
  second at 3 bytes, 17 at 12 and 12 minutes at 20.
- Drop glue and `Clone` of a recursive enum (`serde_json::Value`, a tree
  of chunks) are unrolled to the unwind bound whatever variant the value
  holds, so a value of a fixed, leaf variant still costs the whole tree.
  Call the code under test on plain slices, refactoring it into a slice
  function if needed, or hold the value in `ManuallyDrop`. Kani checks
  for leaks by default, so drop by hand whatever in it owns heap memory,
  and leave only fields that own none.
- A function that turns a value into a recursive enum and its inverse is
  cheaper checked one direction at a time, each from a value of a fixed
  variant, than as a round trip.
- `bytes::Bytes` reference counting and heap `String`s are heavy; check
  the plain-slice code beneath them.
- Set the unwind to what the input allows, not a round number above it:
  the bound applies to every loop, so nested loops multiply it. A
  17-byte walk with 4 bytes after its header lost its runner at 19 and
  passed in under two minutes at 7. Copying symbolic spans into a `Vec`
  likewise lost a runner on a 4-byte input.
- A harness that runs a hosted runner out of memory shows only "The
  operation was canceled" or "The runner has received a shutdown
  signal", with a solver runtime as Kani's last line.
- A 64-bit product of a symbolic quotient did not finish with CaDiCaL or
  Kissat; bounding the inputs to 255 did.
- Name-set conversions over strings (sorting, string comparison) were
  cheaper as an exhaustive unit test of all 128 sets.

**Cost.** Bound every loop, shrink the input, split the input range over
several harnesses, stub expensive callees, and try another solver per
harness with `#[kani::solver(kissat)]` (CaDiCaL is the default):
choosing per harness cut s2n-quic's total from 2 h 20 min to 15 min
(blog, 2023-08-03). `--harness` selects harnesses and `-j` runs them in
parallel. Firecracker's 27 harnesses took about 15 minutes in CI;
schedule a slow suite nightly rather than on every push. Time each new
harness alone first (`--harness <path> --exact`, one CI job each, with a
timeout): one harness that never finishes holds the whole crate's run.

**CI.** Kani's prebuilt bundles cover x86_64 and aarch64 Linux and
macOS, not Windows (the `kani-0.68.0` release's assets). Install with
`cargo install --locked kani-verifier --version <v>` then
`cargo kani setup`, which downloads the bundle to `~/.kani/` and
installs the nightly Kani pins (`nightly-2026-08-21` for 0.68.0). The
official action `model-checking/kani-github-action` runs the same two
commands; its newest tag `v1.1` (2024-01-10) predates a fix for reading
0.68.0's version string on its `v1` branch (2026-09-20), so pin a SHA or
install by hand. The `cargo-kani` launcher sets `RUSTUP_TOOLCHAIN` to
its own nightly (`set_kani_rust_toolchain` in `src/lib.rs`), which
rustup puts above `rust-toolchain.toml`: every crate in the build,
dependencies included, compiles with Kani's nightly through
`kani-compiler`, so code under a harness must build on that nightly too.
`[workspace.metadata.kani.flags]` holds default flags.

## Miri, sanitizers, coverage, benchmarks

Versions and dates here are from the crates.io API; the platform and
support claims (Miri on Windows, `-Zmiri-many-seeds`, the sanitizer
list, cargo-llvm-cov's targets and nightly-only modes, the gungraun
rename) are *inferred*, not read in each tool's README. Check them there
before relying on one.

- **Miri** is nightly-only (`rustup +nightly component add miri`), has
  no networking or FFI, and supports Windows "less well": on a Windows
  host use `--target x86_64-unknown-linux-gnu`. Run it in Linux CI only
  for crates that contain `unsafe`; `cargo miri nextest run` works, and
  `-Zmiri-many-seeds` explores more executions.
- **Sanitizers** are still `-Zsanitizer` on nightly with `-Zbuild-std`;
  the unstable book does not list windows-msvc for AddressSanitizer.
- **Coverage:** cargo-llvm-cov 0.9.2 needs the `llvm-tools-preview`
  component and works on `x86_64-pc-windows-msvc` (not by default on
  `aarch64-pc-windows-msvc`). `cargo llvm-cov nextest` works; branch and
  doctest coverage need nightly.
- **Benchmarks:** criterion 0.8.2 (now the `criterion-rs` organisation;
  `std::hint::black_box`, not `criterion::black_box`). gungraun 0.20.1
  (renamed from iai-callgrind) counts instructions under Valgrind, Linux
  only. divan 0.1.21 has had no release since 2025-04.
- **Mutation testing:** cargo-mutants 27.1.0, optional, for parser
  tests.

## Privacy tests

For a project that must keep identifiers and content out of logs and off
the wire:

- **Sentinel body.** Push a message or document whose body is a unique
  sentinel through every path at `trace` level, capture all log output,
  and assert the sentinel appears nowhere.
- **Redactor corpus.** Realistic log lines with seeded identifiers and
  tokens; nothing seeded survives.
- **Network canary.** Clippy rejects a deliberate
  `reqwest::Client::new()` outside the sanctioned module
  ([lints.md](lints.md#where-an-entry-is-allowed)).
- **No proxy leak.** A direct client built while `HTTP_PROXY` points at
  a listener the test controls never contacts it. Set the variable for a
  child process through `Command::env`, never `std::env::set_var`.
- **No fingerprint drift.** Where a client must look like a library's
  other users, a test compares the configured user agent with the
  literal in the locked library source (for matrix-sdk 0.20.0,
  `http_client/native.rs`), so it fails when a bump changes the default;
  golden values for request headers and the TLS ClientHello catch other
  drift. A mock-server test asserts that no request header or body
  contains the project's own name, if it must not.

## Fixtures and identifiers

- Identifiers are synthetic, on reserved domains: `@alice:example.org`,
  `!room:example.org`. Nothing from a real account, ever: not in a
  fixture, a snapshot, a test name or a recorded exchange.
- Recorded traffic is recorded against a local listener with generated
  credentials.

## Keeping tests honest

- **Never weaken a test to make it pass.** Changing an assertion or an
  expected value, deleting a test, or adding `#[ignore]` in the same
  change as the implementation is a separate finding that needs a stated
  reason in the commit body ([code-review.md](code-review.md)).
- A test that walks files or a registry asserts it found something. A
  walk that matches nothing passes while covering nothing.
- A test that enumerates a set (every setting, action or plugin) reads
  it from the registry, so new entries are covered.
- Mutation-check wiring: point a call site at a constant and watch a
  test fail.
- Every test gets its own temporary directory, and every simulated user
  its own store directory. Parallel-only flakes usually mean shared disk
  state.
- **Deterministic order.** std's `RandomState` gives `HashMap` and
  `HashSet` a different iteration order per process. Anything
  serialized, snapshotted, displayed in order or written to disk
  iterates a `BTreeMap`, `IndexMap` or sorted `Vec`, never a `HashMap`
  or `HashSet`. Crates that generate schemas and registries enable
  `#![warn(clippy::iter_over_hash_type)]` (restriction) at their roots
  ([lints.md](lints.md#per-crate-differences-go-in-source)).
- Clock-driven tests use paused time, never sleeps
  ([async.md](async.md#testing-async-code)).
