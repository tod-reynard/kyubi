# Code review and audits

Two tasks: reviewing a diff, and auditing a crate or the workspace. Both
run the machines first and read second. The commands are planned; none
runs until the workspace exists.

## Contents

- [Review procedure](#review-procedure)
- [How to report findings](#how-to-report-findings)
- [The review checklist](#the-review-checklist)
- [Defects agent-written Rust shows here](#defects-agent-written-rust-shows-here)
- [Auditing a crate](#auditing-a-crate)

## Review procedure

Track these as tasks on any review past one file, and mark one done only
when it ran:

- [ ] **Read the intent.** What does the change claim to do, and which
      design document and D-record does it implement? A diff cannot be
      judged against a goal it never states. Check the commit names the
      agent behaviour it changes when it touches a skill or AGENTS.md.
- [ ] **Run the machines,** in each workspace touched: `cargo fmt --all
      --check` (or `cargo verus fmt --check`), `cargo clippy --workspace
      --all-targets -- -D warnings`, `cargo nextest run --workspace`,
      `cargo test --doc --workspace`, `cargo deny check`; for verified crates,
      the `verus` skill's checks. A finding a machine could have caught is a
      configuration gap: report the gap.
- [ ] **Read for correctness,** where review time is best spent: error
      paths, cancellation, the executor each future runs on, state
      shared between accounts.
- [ ] **Run the security pass** in [security.md](security.md) for any
      diff in `kyubi-net`, `kyubi-matrix`, `kyubi-tor`, keyring, logging
      or `unsafe`.
- [ ] **Then tests, readability, design,** in that order.
- [ ] **Verify before asserting.** Every blocking claim is checked
      against the code, the locked source or a run. "This looks wrong"
      without that is a question.

## How to report findings

Each finding has a severity, the symptom, the cause, the consequence and
a fix:

> [blocking] `AccountActor::start` builds its client with
> `matrix_sdk::Client::builder()` and no `.http_client(..)`
> (`actor.rs:88`). matrix-sdk then builds its own reqwest client, which
> ignores the account's network policy, so a `tor` account connects
> directly and leaks its IP address to the homeserver. Build it through
> `kyubi_matrix::account::build_client`, and remove the
> `#[expect(clippy::disallowed_methods)]` that hid the lint.

| Severity | Meaning |
|---|---|
| blocking | Correctness, data loss, a privacy or security guarantee broken (D6, D7, D14, the network boundary), a GPL copy (D3), a decision record contradicted. Must change before commit |
| suggestion | A better shape, with its reason |
| nit | Style the machines did not catch. Say it once |

No finding without a consequence, and no consequence without a fix.

## The review checklist

### Boundaries (blocking when broken)

- One network constructor: no `reqwest::Client` outside `kyubi-net`, no
  `matrix_sdk::Client` outside `build_client`, no new
  `#[expect(clippy::disallowed_methods)]`.
- `kyubi-core` gained no dependency, no I/O, no async, no derive inside
  `verus!`; its tests are in shell crates.
- No new decision in a shell crate (D15). A function that could be
  written over plain data once its inputs are converted (a focus target,
  a gate, a permission, a resolved value) belongs in the core, proved.
  Moving logic out of `verus!` or into a shell crate to escape a hard
  proof is blocking.
- No GPUI `img()` with a URL string, no
  `with_http_client`/`set_http_client`.
- No identifier, token or body in a log line, span field added by
  `#[instrument]` without `skip_all`, panic message, error message, file
  name, keyring name, element ID, key-context value or fixture (D7).
- Feature modules depend only on `kyubi-feature-api` and `kyubi-matrix`,
  never on each other or on `kyubi-ui` internals (architecture, crate
  map).
- No code copied from a GPL or AGPL source (D3). Code that mirrors Zed's
  `workspace` or `settings` line for line is a finding even when it
  compiles.

### Correctness

- Every future runs on the executor it needs
  ([async-and-gpui.md](async-and-gpui.md)).
- Every GPUI `Task` is stored or deliberately detached; none is assigned
  to `_`.
- `match` on `VectorDiff`, on kyubi's own error enums and on network
  policies is exhaustive, with no `_ =>` arm hiding a case.
- Error paths: typed errors, no `unwrap` outside tests and invariants,
  no stringly-typed matching on error messages.
- Fail closed: a refused security check or an unreachable bridge
  produces an error, not a default and not a retry over another route.
- Timing (D11): no `join_all` over accounts for a user action.

### Tests

- New behaviour has a test; a fix has a regression test that fails
  without it.
- View tests use the fake `AccountHandle`, not a real client.
- Snapshot updates are reviewed line by line.
- Fixtures are synthetic.

### Dependencies

- Each new crate passes
  [dependencies.md](dependencies.md#before-adding-a-crate), with the
  lockfile and docs/dependencies.md in the same commit.
- No new feature enables network or file access by default.

## Defects agent-written Rust shows here

Check these first. Each is a pattern a model writes confidently because
it is idiomatic somewhere else.

1. **Invented or stale APIs.** A GPUI method from a 2025 blog post, a
   matrix-sdk call removed two releases ago, the documented-but-absent
   `#[gpui::action]`. Verify every unfamiliar call in the locked source
   ([documentation.md](documentation.md#verifying-an-api-exists)).
2. **A second HTTP path.** `reqwest::Client::new()` in a helper "just to
   fetch a thumbnail", `img("https://...")` in a view,
   `matrix_sdk::Client::new` in a test helper that later moves into
   production code.
3. **`#[instrument]` without `skip_all`.** Every argument logged with
   `Debug`, including `&Room` and session types.
4. **Identifiers in messages.** `format!("failed to join {room_id}")` in
   an error, a log line or a panic.
5. **tokio futures awaited in `cx.spawn`.** It compiles; it panics at
   runtime with "there is no reactor running".
6. **Dropped tasks.** `let _ = cx.spawn(...)` or a `Task` held in a
   local that goes out of scope, cancelling the work at once.
7. **Blanket error conversions.** `#[from] matrix_sdk::Error` on one
   variant, or `anyhow` in a library crate, erasing the cases callers
   must tell apart.
8. **Fallback on failure.** A Tor request that fails and is retried
   "temporarily" without the proxy; a decryption failure rendered as an
   empty message rather than an unable-to-decrypt item.
9. **`#[allow]` instead of `#[expect(.., reason)]`,** or a suppression
   at crate level for a lint that fires on one line.
10. **Lockstep fan-out.**
    `futures::future::join_all(accounts.iter().map(..))` for a user
    action (D11).
11. **The core's boundary crossed in either direction.** A
    `#[derive(Debug, Serialize)]` on a core type "for convenience", or a
    decision helper written in `kyubi-ui` or `kyubi-matrix` because it
    was quicker than proving it (D15).
12. **Over-structure.** A trait with one implementation and no test
    double, a builder for a struct with three fields, comments restating
    the next line. The exceptions are deliberate: `AccountHandle` exists
    for the fake.
13. **Windows-blind scripts.** A patch script that rewrites a tracked
    file with CRLF, or a shell recipe that only works in Git Bash
    ([windows.md](windows.md)).

## Auditing a crate

Form the opinion from evidence; record each step's output:

- [ ] Tooling baseline: clippy with `-W clippy::pedantic` for the ranked
      list of what fires, the test suite, `cargo deny check`.
- [ ] Boundary greps: `reqwest::`, `Client::builder`, `img(`,
      `instrument(`, `set_var`, `unsafe`, `println!`, `format!(` inside
      `panic!`/`expect(`.
- [ ] Dependency surface: `cargo tree -e features` for the crate;
      anything enabling network or filesystem access.
- [ ] Observability: does every cache, fallback, retry and subprocess
      report what it did ([logging.md](logging.md#when-to-add-logging))?
- [ ] Tests as documentation: do they describe behaviour or mirror the
      implementation? Has each been seen failing?

An audit reports what the crate is, what the tooling enforces, the top
risks ordered by consequence, and the smallest set of changes that buys
the most confidence.
