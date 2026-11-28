# Testing

The test boundary is fixed by the architecture: GPUI's deterministic
test dispatcher does not run tokio tasks, so views talk to accounts only
through the `AccountHandle` trait, view tests use a fake, and
`kyubi-matrix` is tested under `#[tokio::test]` against a mock
homeserver
([architecture.md](../../../../docs/architecture.md#runtimes-and-threads),
**decided**). Tool choices below are **proposed**. Versions are from the
crates.io API on 2026-11-28. Code sketches are unchecked.

## Contents

- [Where tests live](#where-tests-live)
- [Running tests](#running-tests)
- [Unit tests](#unit-tests)
- [Property tests with proptest](#property-tests-with-proptest)
- [Snapshot tests with insta](#snapshot-tests-with-insta)
- [GPUI view tests](#gpui-view-tests)
- [Mock homeserver tests for kyubi-matrix](#mock-homeserver-tests-for-kyubi-matrix)
- [Fuzzing parsers with cargo-fuzz](#fuzzing-parsers-with-cargo-fuzz)
- [Privacy tests](#privacy-tests)
- [Fixtures and identifiers](#fixtures-and-identifiers)
- [Keeping tests honest](#keeping-tests-honest)

## Where tests live

| Code | Tests live in | Harness |
|---|---|---|
| `kyubi-core` (verified) | The consuming shell crate, never `kyubi-core` itself ([verification.md, property tests](../../../../docs/verification.md#property-tests-in-the-shell)) | `#[test]`, proptest |
| `kyubi-socks` (verified) | `kyubi-tor` | `#[test]`, proptest, a fuzz target on `feed` |
| `kyubi-settings` | In-crate unit tests, `tests/` for file round trips | `#[test]`, proptest, insta, fuzz |
| `kyubi-net`, `kyubi-matrix` | In-crate, `tests/` for mock-homeserver flows | `#[tokio::test]` |
| `kyubi-ui`, feature module views | In-crate | `#[gpui::test]` with a fake `AccountHandle` |
| Feature modules | Per [features-and-mscs.md](../../../../docs/features-and-mscs.md) step 11 | all of the above |

Keeping `kyubi-core`'s tests outside it keeps `vstd` its only
dependency, dev-dependencies included.

## Running tests

Planned commands, for each workspace (root and `tor/`):

```sh
cargo nextest run --workspace   # cargo-nextest 0.9.152
cargo test --doc --workspace    # nextest does not run doctests
```

- nextest runs every test in its own process. Process-global state (a
  global tracing subscriber, a `LazyLock` cache, a temporary directory
  chosen once) is fresh per test under nextest and shared under
  `cargo test`. A test that passes under one and fails under the other
  depends on that state; fix the test.
- nextest does not run doctests "because of limitations in stable Rust"
  ([nexte.st](https://nexte.st/docs/running/)). Without the second
  command, doc examples rot.
- nextest 0.9.152 declares MSRV 1.91; install it with the pinned
  toolchain or as a prebuilt binary, after the user agrees (Q3).

## Unit tests

- In a `#[cfg(test)] mod tests` beside the code. Name each test for the
  behaviour: `close_last_panel_in_split_promotes_sibling`.
- A bug fix starts with a failing regression test. Watch it fail before
  the fix lands.
- To show a test catches its regression, remove the fix with a scripted
  edit and restore it the same way. Never `git checkout -- <file>`: it
  discards other agents' uncommitted work in the file (AGENTS.md,
  committing).
- Table-driven tests for decision functions: a `const` slice of
  `(input, expected)` and one loop that reports the failing row by name.
- `unwrap` and `expect` are allowed in tests (`allow-unwrap-in-tests`,
  [code-style.md](code-style.md#clippytoml)).

## Property tests with proptest

proptest 1.12.0. Use it where the input space is too wide for examples:
parsers, round trips, the layout tree's edit sequences, the settings
resolver against a naive reference, `VectorDiff` application.

```rust
// Unchecked sketch, in kyubi-ui.
proptest! {
    #[test]
    fn edits_conserve_panels(ops in vec(layout_op(), 0..64)) {
        let mut tree = LayoutTree::single(PanelId::new(0));
        let mut expected = BTreeSet::from([PanelId::new(0)]);
        for op in ops {
            apply_to_reference(&mut expected, &op);
            let _ = tree.apply(op);
        }
        prop_assert_eq!(tree.panel_set(), expected);
    }
}
```

- Assert properties, not values: "parse(format(x)) == x", "the panel set
  is conserved", "no input panics".
- A property test of a verified function checks the *spec*, not the
  code: write the reference model from the design document's prose, not
  from the spec (verification.md). Name the property IDs the test
  exercises.
- proptest writes failing seeds under `proptest-regressions/`; commit
  those files so every run replays them
  ([proptest book](https://proptest-rs.github.io/proptest/proptest/failure-persistence.html)).
  Add each found case as a fixed `#[test]` too: a seed file depends on
  the strategy staying the same.

## Snapshot tests with insta

insta 1.49.0, reviewed with cargo-insta 1.49.0. Use it for output too
large to write by hand: generated JSON Schemas per scope, the keymap
schema, rendered diagnostics, the sanitizer's output for
`formatted_body` samples.

- `insta::assert_snapshot!` for text, `assert_json_snapshot!` (feature
  `json`) for structures. Snapshot files live under `snapshots/` beside
  the test and are committed.
- Review updates with `cargo insta review` and read each diff. A
  snapshot diff is the test result.
- Use insta's redactions (feature `redactions`) for values that change
  per run, such as generated `acct-id`s and keyed-hash tags, rather than
  post-processing strings.
- A snapshot is a fixture: no real identifiers in it (see below).

## GPUI view tests

The tools exist in `gpui-pre` 0.3.14
([research/gpui.md, testing](../../../../docs/research/gpui.md#10-testing-v);
[ui-and-keyboard.md, testing](../../../../docs/ui-and-keyboard.md#testing)).
The GPUI skill covers views; the test mechanics are:

- `#[gpui::test]` gives a deterministic `TestDispatcher` and a
  `TestAppContext`. Open a view with `add_window_view`, drive it through
  `VisualTestContext`: `simulate_keystrokes(window, "ctrl-w v")`,
  `dispatch_action`, `simulate_input`, then `run_until_parked`.
- Timers: `BackgroundExecutor::advance_clock`, for example past the 1 s
  multi-stroke timeout. No real sleeps.
- `FakeAccount` implements `AccountHandle` with scripted room-list and
  timeline diff batches, send results and status values, and records
  every command the view sends. Assert on the recorded commands: with
  two fake accounts, only the focused panel's account receives typing
  and receipt commands (D11).
- Anything that crosses `gpui_tokio::Tokio::spawn` escapes the
  dispatcher and `run_until_parked` will not wait for it. If a view test
  hangs or flakes, look for a real tokio call that the fake should have
  replaced.
- Appearance: the test window's `simulate_appearance_change`.

## Mock homeserver tests for kyubi-matrix

**Use matrix-sdk's own mock server.** Checked on 2026-11-28 against the
`matrix-sdk-0.20.0` tag: `matrix_sdk::test_utils` is compiled under
`cfg(any(test, feature = "testing"))` (`src/lib.rs`), and its
`mocks::MatrixMockServer` is "a new `wiremock` server specialized for
Matrix usage" (`src/test_utils/mocks/mod.rs`). The `testing` feature
turns on `wiremock` (0.6.5) and `matrix-sdk-test` (0.20.0), which
supplies `SyncResponseBuilder`, `JoinedRoomBuilder`, the `EventFactory`
and `async_test`.
[features-and-mscs.md](../../../../docs/features-and-mscs.md) already
uses it for server-tier tests. Plain wiremock stays available through
the re-export `matrix_sdk::test_utils::wiremock` for endpoints the mock
server lacks.

```toml
# Unchecked sketch, kyubi-matrix/Cargo.toml.
[dev-dependencies]
matrix-sdk = { workspace = true, features = ["testing"] }
tokio = { workspace = true, features = ["macros", "rt-multi-thread"] }
```

```rust
// Unchecked sketch.
#[tokio::test]
async fn discovers_simplified_sliding_sync() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().with_simplified_sliding_sync().ok().mount().await;
    let client = build_client_for_test(&server.uri()).await; // through kyubi's own path
    // ... assert the account reaches the "synced" state, not "unsupported" (D13)
}
```

- Keep `testing` in `[dev-dependencies]`. In `[dependencies]` it would
  compile wiremock and the test helpers into the shipped binary.
- `MockClientBuilder` (`server.client_builder()`) builds its client with
  `Client::builder()` and no `.http_client(..)`, in memory, with retries
  off. Used as it comes, a test through it exercises matrix-sdk, not
  kyubi's network path. `MockClientBuilder::on_builder(|b| ..)` lets a
  test pass the builder through kyubi's own settings, including a
  `direct` client from `kyubi-net` (the `matrix-sdk` skill's
  client-and-sync reference). Tests of
  `kyubi_matrix::account::build_client` and the account actor build the
  client through kyubi's own constructor pointed at `server.uri()`, with
  a `direct` client from `kyubi-net`.
- `MatrixMockServer` binds a plain-HTTP loopback port. It cannot stand
  in for the SOCKS bridge; Tor paths are tested against `kyubi-tor`'s
  fixtures and a live spike (TODO.md, Q14).
- Each tier or capability gets its own server: one advertising the spec
  version, one only the stable flag, one only the unstable flag, one
  nothing (features-and-mscs.md).

## Fuzzing parsers with cargo-fuzz

cargo-fuzz 0.13.2 with libfuzzer-sys 0.4.13. Targets: `kyubi-socks`'s
`feed`, the settings readers on arbitrary bytes, the `formatted_body`
sanitizer, the keymap parser
([configuration.md](../../../../docs/configuration.md),
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#testing)).

- cargo-fuzz "requires the nightly compiler since it uses the `-Z`
  compiler flag"
  ([rust-fuzz book](https://rust-fuzz.github.io/book/cargo-fuzz/setup.html)).
  The workspace pins 1.100.0, so run `cargo +nightly fuzz run <target>`;
  the `+nightly` shorthand beats `rust-toolchain.toml`. Installing
  nightly waits on the user.
- `cargo fuzz init` creates a `fuzz/` crate with its own `[workspace]`.
  Give it the same `[lints]` and keep it out of the main workspace's
  members.
- libfuzzer-sys is licensed `(MIT OR Apache-2.0) AND NCSA`; add NCSA to
  `deny.toml`'s allowlist for the fuzz crate only
  ([dependencies.md](dependencies.md)).
- Run fuzzing on Linux in CI. libFuzzer works on Windows through MSVC's
  AddressSanitizer according to the book, but nobody has tried it here.
- Every crash becomes a fixed regression test in the crate's ordinary
  suite.

## Privacy tests

These guard D7 and are part of the suite, not optional:

- **Sentinel body.** Send a message whose body is a unique sentinel
  through every timeline path at `trace` level, capture all log output,
  and assert the sentinel appears nowhere
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#logs-and-the-verified-redactor)).
- **Redactor corpus.** Realistic log lines with seeded identifiers and
  tokens; nothing seeded survives (verification.md, in the `kyubi`
  binary's log setup).
- **Network canary.** Clippy rejects a deliberate
  `reqwest::Client::new()` outside `kyubi-net`
  ([code-style.md](code-style.md#clippytoml)).
- **No-proxy-leak.** A `direct` client built while `HTTP_PROXY` points
  at a listener the test controls never contacts that listener. Set the
  variable for a child process through `Command::env`, not
  `std::env::set_var` (unsafe in edition 2024).

## Fixtures and identifiers

- Fixture identifiers are synthetic, on reserved domains:
  `@alice:example.org`, `!room:example.org`. matrix-sdk-test's defaults
  use `localhost`. Nothing drawn from a real account, ever: not in a
  fixture, a snapshot, a test name or a recorded HTTP exchange (D7,
  AGENTS.md).
- Recorded traffic (the SOCKS5 handshake bytes for `kyubi-socks`) is
  recorded against a local listener with generated credentials.
- Build SDK objects through the SDK's own builders or parsers
  (`EventFactory`, `SyncResponseBuilder`, `serde_json` into ruma types),
  not by filling structs by hand. A hand-built object encodes the
  assumption under test and passes when the real parser would disagree.

## Keeping tests honest

- A test that walks files or iterates a registry asserts it found
  something. A walk that matches nothing passes while covering nothing.
- A test that enumerates a set (every setting, every action, every
  feature module) reads the set from the registry, so a new entry is
  covered without anyone updating the test.
- Mutation-check wiring: point a call site at a constant and watch a
  test fail. A setting resolved correctly and then never passed looks,
  from outside, like the setting still off.
- Never retry a flaky test into green. Under nextest a flake that
  appears only in parallel runs usually means shared on-disk state:
  every test gets its own temporary directory, and every account its own
  store directory.
