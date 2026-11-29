# Code review and audits

Two tasks: reviewing a diff (anyone's, your own included), and auditing
a crate or workspace. Both run the machines first and read second. The
agent-defect checklist comes from corrections seen in practice and from
published studies: RustEvo2 on stale Rust APIs
(<https://arxiv.org/abs/2503.16922>) and ImpossibleBench on agents
editing tests to pass (<https://arxiv.org/abs/2510.20270>,
<https://arxiv.org/abs/2511.21654>), both read only as search snippets
on 2026-11-28.

## Contents

- [Review procedure](#review-procedure)
- [How to report findings](#how-to-report-findings)
- [The agent-defect checklist](#the-agent-defect-checklist)
- [The general checklist](#the-general-checklist)
- [Auditing a crate](#auditing-a-crate)

## Review procedure

Track these as tasks on any review past one file, and mark one done only
when it ran:

- [ ] **Read the intent.** What does the change claim to do, and which
      design document or decision record does it implement? A diff
      cannot be judged against a goal it never states. A change to a
      skill or to agent instructions names the agent behaviour it
      changes.
- [ ] **Run the machines** in each workspace touched: the formatter
      check, clippy and rustdoc with `CARGO_BUILD_WARNINGS=deny`,
      nextest plus `cargo test --doc`, `cargo deny check`, and for Verus
      crates the verus skill's checks
      ([tooling.md](tooling.md#the-local-pipeline)). Then run the
      nursery pass in [lints.md](lints.md#running-the-lints) and read
      what fires. A finding a machine could have caught is a
      configuration gap: report the gap.
- [ ] **Diff the tests separately.** Read the `tests/` and
      `#[cfg(test)]` hunks on their own, before the implementation.
- [ ] **Walk the agent-defect checklist** below. Default clippy is
      silent on most of it.
- [ ] **Run the security pass** in [security.md](security.md) for a diff
      in network, credential, keyring, logging, subprocess or
      build-script code, or any `unsafe`.
- [ ] **Then correctness in depth, tests, readability, design,** in that
      order.
- [ ] **Check before asserting.** Every blocking claim is checked
      against the code, the locked source or a run. "This looks wrong"
      without that is a question.

## How to report findings

One block per finding:

```text
[blocking | suggestion | nit] crates/net/src/client.rs:88
Symptom: what the code does.
Cause: the bias or mistake that produced it.
Consequence: the concrete failure (panic input, deadlock, leak, wrong version).
Fix: the specific change.
Detector: the lint, grep or test that would catch a recurrence.
```

Example:

> [blocking] `crates/sync/src/session.rs:88`. `start` builds its client
> with `matrix_sdk::Client::builder()` and no `.http_client(..)`. Cause:
> the SDK's README pattern, and an `#[expect]` added to silence
> `disallowed_methods`. Consequence: matrix-sdk builds its own reqwest
> client, which ignores the project's proxy configuration, so a session
> meant to go through Tor connects directly and reveals the user's IP
> address to the server. Fix: build through the project's one client
> constructor and remove the `#[expect]`. Detector: the clippy canary
> test.

| Severity | Meaning |
|---|---|
| blocking | Correctness, data loss, a privacy or security guarantee broken, a decision outside the project's core, reused code without its notices or origin record or under an incompatible licence, a recorded design decision contradicted, a weakened test. Must change before commit |
| suggestion | A better shape, with its reason |
| nit | Style the machines did not catch. Say it once |

No finding without a consequence, and no consequence without a fix.

## The agent-defect checklist

Each item is a pattern a model writes confidently because it removes a
compiler error or a test failure, or because it is idiomatic somewhere
else. Default severity, then the detector. Items marked
*(if the project has it)* apply only where the project keeps that
boundary.

1. **Logic outside the core**
   *(if the project has a pure or verified core)*. *Blocking.* A
   function in a shell crate that could be written over plain data once
   its inputs were converted: a permission, a gate, a resolved setting,
   a sort order, a delay, a notification decision. Or, in a Verus core,
   logic moved out of `verus!` with `#[verifier::external]` or
   `external_body`, a trivially true or weakened `ensures`, or a new
   trusted entry without review. Convenience is never the reason. The
   same holds for a decision written inside an `async fn` instead of a
   synchronous step function. Detector: the project's placement test
   applied to every new function; a trust-audit grep for `external_body`
   and `assume`.
2. **Tests weakened.** *Blocking.* An assertion or expected value
   changed, a test deleted, `#[ignore]` added, a snapshot accepted
   wholesale, in the same change as the implementation, without a stated
   reason. Detector: the separate test-hunk read above.
3. **Hallucinated or stale API or version.** *Blocking.* A method,
   feature or version that does not exist at the locked version, or a
   recalled old form (`thread_rng`, `rustls-tls`, `jiff::Zoned`,
   `base64::encode`). Detector: `cargo check`, the locked source, the
   churn table in [dependencies.md](dependencies.md#api-churn).
4. **A second network path** *(if the project has one constructor)*.
   *Blocking.* `reqwest::Client::new()` or `Default::default()` outside
   the sanctioned module, an image element given a remote URL in a view,
   `matrix_sdk::Client::builder()` in a helper, a new
   `#[expect(clippy::disallowed_methods)]`. Detector: `disallowed-*`.
5. **Egress without review** *(if the project reviews egress)*.
   *Blocking.* A new host, new outgoing content or metadata, or a socket
   with no entry in the project's egress record; a route chosen ad hoc
   instead of by the project's policy; a proxy, resolver or route read
   from the environment or the OS. Detector: the egress record's diff
   beside any new request, URL or `open_url`; grep `env::var` near
   network code.
6. **Identifiers in text.** *Blocking.*
   `format!("failed to join {room_id}")` in an error, log or panic;
   `#[instrument]` without `skip_all`; a derived `Debug` on a type
   holding a token. Detector: grep `instrument(` and `format!` inside
   `expect(`, `panic!`, `error!`; the sentinel test.
7. **A lock or `RefCell` borrow held across `.await`.** *Blocking.*
   Clippy's default lints miss guards in nested scopes. Detector: review
   every `.lock()` and `.borrow_mut()` in an `async fn`.
8. **Blocking in async code.** *Blocking.* `std::fs`, `thread::sleep`, a
   blocking keyring call or CPU-heavy work on a tokio worker or a UI
   main thread. Detector: `disallowed-methods`; grep `std::fs::` inside
   `async`.
9. **A tokio future awaited on another executor.** *Blocking.* It
   compiles and panics at runtime with "there is no reactor running".
   Detector: the gpui skill's review list, for GPUI.
10. **Fake completion.** *Blocking.* `todo!()`, `unimplemented!()`, a
    `// TODO: implement` stub, or a function returning
    `Default::default()` so that it compiles. Detector: `todo`,
    `unimplemented`; grep `TODO|FIXME|XXX`.
11. **Fallback on failure.** *Blocking.* A proxied request retried
    "temporarily" without the proxy; a refused policy check turned into
    a default; a decryption failure shown as an empty message.
12. **Swallowed results.**
    *Blocking on a security or data path, suggestion elsewhere.*
    `let _ = fallible();`, `.ok();`, `map_err(|_| ..)`. Detector:
    `let_underscore_must_use`, `unused_result_ok`, `map_err_ignore`.
13. **Panics on input.** *Blocking in parsers and network code.*
    `unwrap()`, `expect()`, indexing or `&s[..n]` on server, file or
    user data. Detector: `unwrap_used`, `string_slice`, the per-crate
    `expect_used` and `indexing_slicing`.
14. **Suppression instead of a fix.**
    *Suggestion, blocking if it hides a real defect.* A new `#[allow]`,
    an `#[expect]` without a factual reason, a crate-level suppression
    for one line. Also a parameter renamed to `_x` in the diff to
    silence `unused_variables`, or a `let _ = token;` added for the same
    reason, while the value it was meant to drive (a
    `CancellationToken`, an ID for a span) goes unused: use it, or
    remove the parameter and say why. A named `_guard` binding that
    holds a guard is correct. Detector: `allow_attributes`,
    `allow_attributes_without_reason`; grep the diff for
    `^\+.*\b_[a-z][a-z_]*:` and `let _ =`.
15. **Unsafe to escape the borrow checker.** *Blocking.* Aliased
    `&mut *ptr`, lifetime `transmute`, `static mut`, any `unsafe`
    without `// SAFETY:` or outside the project's exception list.
    Detector: `undocumented_unsafe_blocks`,
    `multiple_unsafe_ops_per_block`, Miri.
16. **Ownership by clone.** *Suggestion.* `.clone()` to satisfy a
    signature, `String` or `Vec<T>` parameters that are only read,
    `Option<T>` returned by clone instead of `Option<&T>`. Detector:
    `needless_pass_by_value`, `implicit_clone`, `unnecessary_to_owned`,
    the nursery `redundant_clone` pass.
17. **Shared-state webs.** *Suggestion.* `Arc<Mutex<T>>` or
    `Rc<RefCell<T>>` with no second owner or thread. State crosses
    owners through actors and channels. Detector: grep `Arc<Mutex`,
    `Rc<RefCell`.
18. **Unbounded queues and detached tasks.**
    *Suggestion, blocking on a network or sync path.*
    `unbounded_channel`, a growing `Vec` buffer, a bare `tokio::spawn`
    with no `JoinSet` or `TaskTracker`. Detector: grep `unbounded`,
    `tokio::spawn(`.
19. **Library error types.** *Suggestion.* `Box<dyn Error>` or
    `anyhow::Error` in a library's public API; a blanket
    `#[from] SomeLibrary::Error`; a plain `Error` name.
20. **Unnecessary dependency.**
    *Suggestion, blocking for an avoided crate.* A crate for what std or
    the graph provides, one from the avoid list, a second major of a
    crate already in the graph. Detector: `cargo deny check` (with
    `[bans.std-replacements]`,
    [dependencies.md](dependencies.md#denytoml)), `cargo tree -d`,
    [libraries.md](libraries.md#crates-to-avoid).
21. **Stringly-typed identifiers.** *Suggestion.* `String` for user IDs,
    room IDs or the project's own IDs. Fix with the domain library's
    owned ID types (ruma's for Matrix) or newtypes.
22. **Lockstep fan-out**
    *(in a multi-identity privacy-sensitive application)*. *Blocking.*
    `join_all` over every identity for a user action
    ([async.md](async.md#timing-and-fan-out)).
23. **Over-structure.** *Nit or suggestion.* A trait with one
    implementation and no test double, a builder for three fields,
    comments restating the next line, generic parameters with one
    instantiation. A trait that exists so tests can use a fake is
    deliberate.
24. **Outdated manifest syntax.** *Suggestion.* `dev_dependencies`, a
    missing `rust-version`, `[profile]` in a member, a version where
    `workspace = true` belongs, a missing `[lints]` table.
25. **Windows-blind scripts.** *Suggestion.* A patch script that writes
    CRLF, or a recipe that works only in Git Bash
    ([windows.md](windows.md)).

## The general checklist

### Boundaries

- A pure or verified core gained no dependency, no I/O, no async and,
  inside `verus!`, no derive; its tests live where the project puts
  them.
- Crates depend only along the project's crate map. Plugin or feature
  crates do not depend on each other or on another crate's internals.
- Every new egress path has its record entry where the project keeps
  one.
- Code adapted from another project keeps its copyright and licence
  notices and has a comment at its top naming its origin (crate, commit,
  path), under a licence compatible with the project's. Code that
  mirrors an upstream file line for line with no origin comment is a
  finding even when it compiles.

### Correctness

- Every future runs on the executor it needs ([async.md](async.md)).
- Matches on the project's own enums, a library's diff types and policy
  enums are exhaustive.
- Errors are typed, report the chain once, and keep the cause in
  `source()` or `Display`, not both
  ([errors-and-api.md](errors-and-api.md)).
- Integer arithmetic on untrusted values is checked; no `as` between
  integers.

### Tests

- New behaviour has a test; a fix has a regression test that fails
  without it.
- UI tests use a fake behind the project's handle trait; fixtures are
  synthetic.
- Snapshot updates are reviewed line by line.

### Dependencies

- Each new crate passes
  [dependencies.md](dependencies.md#before-adding-a-crate), with the
  lockfile and the project's dependency record in the same commit.
- No new feature enables network or file access by default.

## Auditing a crate

Form the opinion from evidence; record each step's output:

- [ ] Tooling baseline: clippy with the workspace lints and the nursery
      pass, ranked by what fires; the test suite; `cargo deny check`.
- [ ] Placement: list the functions that decide something and check each
      against the project's core boundary, if it has one.
- [ ] Boundary greps: `reqwest::`, `Client::builder`, `img(`,
      `instrument(`, `set_var`, `unsafe`, `println!`, `format!` inside
      `panic!` or `expect(`, `unbounded`, `tokio::spawn(`.
- [ ] Dependency surface: `cargo tree -e features` for the crate.
- [ ] Observability: does every cache, fallback, retry and subprocess
      report what it did ([logging.md](logging.md#when-to-add-logging))?
- [ ] Tests as documentation: do they describe behaviour or mirror the
      implementation? Has each been seen failing?

An audit reports what the crate is, what the tooling enforces, the top
risks ordered by consequence, and the smallest set of changes that buys
the most confidence.
