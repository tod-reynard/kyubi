# Errors and API design

House rules for error types, panics, function signatures, ownership and
visibility. **Proposed** unless a D-record is named; code sketches are
unchecked, because no workspace exists yet. Sources: std's `Error` and
`Result::expect` docs at 1.100.1, the Rust API Guidelines (whose naming,
conversion and error rules still hold; their advice to use `error-chain`
is dated), the Reference, and Sabrina Jewson's "Modular Errors in Rust"
(2023), all read 2026-11-28. The research record is
[rust-practice.md](../../../../docs/research/rust-practice.md) (sections
1 to 3).

## Contents

- [Which error type where](#which-error-type-where)
- [Designing an error type](#designing-an-error-type)
- [Error text is a leak path](#error-text-is-a-leak-path)
- [Reporting](#reporting)
- [Panics, unwrap and expect](#panics-unwrap-and-expect)
- [Errors from kyubi-core](#errors-from-kyubi-core)
- [Fail closed](#fail-closed)
- [Types and signatures](#types-and-signatures)
- [Ownership](#ownership)
- [Visibility and traits](#visibility-and-traits)

## Which error type where

| Crate | Error type | Why |
|---|---|---|
| `kyubi-core`, `kyubi-socks` (verified) | Plain enums of reasons inside `verus!`; no derives until Q13 | The verified subset excludes `Debug`, `Display` and serde ([verification.md](../../../../docs/verification.md#rust-subset-inside-verus)) |
| Library crates (`kyubi-net`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui`, `kyubi-feature-*`) | `thiserror` 2 enums, one per unit of fallibility | Callers branch on the variant: retry, show "server unsupported", fail closed |
| `kyubi` and `kyubi-tor` binaries | `anyhow::Result` in `main` and startup wiring | Nobody matches on a startup failure; it is reported and the process exits |
| The GPUI boundary in `kyubi-ui` | `anyhow::Error` where a GPUI API returns or expects `anyhow::Result` (task results, `gpui_tokio::Tokio::spawn_result`) | That is GPUI's signature. Convert kyubi's typed error at the call, never earlier |

Never `Box<dyn Error>`, `anyhow::Error` or `String` in a library crate's
public signatures: callers cannot match on them. Every error type
implements `Error + Send + Sync + 'static`, so it crosses the
tokio-to-GPUI boundary. Never `()` as an error; use a unit struct.

## Designing an error type

```rust
// Unchecked sketch, in kyubi-matrix's account module.
#[derive(Debug, thiserror::Error)]
pub enum SyncStartError {
    #[error("the homeserver does not offer simplified sliding sync")]
    SlidingSyncUnsupported,
    #[error("the Tor bridge is not reachable")]
    BridgeDown(#[source] kyubi_net::BridgeError),
    #[error("matrix-sdk refused to build the client")]
    Build(#[source] matrix_sdk::ClientBuildError),
}
```

1. **One type per unit of fallibility, in the module that fails.** A
   unit is one operation, or a few with the same failure modes and
   messages. Jewson's test: if two operations fail in different ways or
   should show different messages, they get different types. No
   crate-wide `Error`, no `errors.rs` drawer.
2. **Named for the operation:** `LoginError`, `SendError`,
   `LoadScopeFileError`, never plain `Error` (`clippy::error_impl_error`
   is on). This is the one exception to "do not repeat the module name"
   ([style.md](style.md#naming)).
3. **Variants name what the caller does differently,** not where the
   failure came from. Two causes the caller treats alike are one
   variant.
4. **Display is lowercase, concise, with no trailing punctuation:**
   `"invalid scope file"` (std `Error` docs, C-GOOD-ERR). No lint checks
   this; review does. Doc prose ends with a period; error messages do
   not.
5. **The cause goes in `source()` or in `Display`, never both** (std
   docs). With thiserror, a `#[source]` or `#[from]` field stays out of
   the `#[error("...")]` string, or every report prints it twice.
   `#[error(transparent)]` only for a pure wrapper.
6. **`#[from]` only when the variant means "any error of that type,
   here".** A blanket `#[from] matrix_sdk::Error` relabels every SDK
   failure as one case and hides the ones D6 and D13 must tell apart.
   Write `.map_err(|source| LoadError::ReadFile { source })` instead.
7. **No `#[non_exhaustive]` on types matched only inside the
   workspace.** The attribute binds only outside the defining crate (the
   Reference), so across kyubi's crates it forces `_ =>` arms and hides
   the compile error a new variant should cause. No type is matched
   outside the workspace today.
8. **Box large payloads.** `clippy::result_large_err` (perf, warn) fires
   above 128 bytes; every `Result` on the happy path pays for the
   largest `Err`. Box the big variant, typically a wrapped
   `matrix_sdk::Error`.
9. **thiserror 2 rejects `{r#type}`** in format strings (write
   `{type}`), and every crate using the derive needs its own direct
   `thiserror` dependency.

## Error text is a leak path

The identifier rule in AGENTS.md forbids identifiers in log lines and
panic messages, and error messages end up in both.

- matrix-sdk, ruma, reqwest and url errors can print URLs, homeserver
  names, user IDs and room IDs in their `Display`. Treat every foreign
  error's `Display` as untrusted text: it reaches a log or crash report
  only through the redactor ([logging.md](logging.md)).
- Kyubi's own messages carry no identifiers at all. Context goes in
  structured fields (`acct`, a static step name, a status code), never
  `format!("failed to join {room_id}")`.
- The UI may show identifiers: the user sees their own rooms. Build the
  UI message from the typed variant and the context the view already
  holds, never from `to_string()` on the chain.
- Static context only: `.context("opening the account registry")`
  describes the step, never the data.

## Reporting

- Give each abstraction boundary its own context: a variant with fields
  in library code, `anyhow::Context` in binaries.
- **Report the whole chain once, at the edge.** `{:#}` prints an
  `anyhow::Error` chain. For std errors, `Error::sources` and
  `std::error::Report` are still nightly on 1.100, so write a
  `std::fmt::from_fn` (1.93) adapter over
  `std::iter::successors(Some(e), |e| e.source())`.
- **Log an error or return it, never both.** Otherwise one failure is
  reported once per stack frame.
- **Never swallow one.** `let _ = fallible();` and `.ok();` used as a
  discard are flagged (`let_underscore_must_use`, `unused_result_ok`).
  Handle it, or match it with a comment saying why it is ignorable:
  `if tx.send(msg).is_err() { /* the panel closed; nothing to update */ }`.
- `main` returns `std::process::ExitCode` and calls
  `fn run() -> anyhow::Result<()>`; it logs the chain through the
  redactor and writes the startup or crash report itself. A release
  build with `#![windows_subsystem = "windows"]` has no console, so
  `main() -> Result` printing `Debug` to stderr would be invisible
  (inferred). `kyubi-tor`, a console program whose stdout is its
  protocol, may return `anyhow::Result<()>` from `main` and report on
  stderr.

## Panics, unwrap and expect

- **A panic means a bug:** a broken invariant the types could not
  express. Never panic on network, disk, user, server or config input.
  `kyubi-core` never panics on any input; totality is a proved property
  (verification.md).
- **`expect` messages state the expectation with "should"** (std's
  recommended style):
  `.expect("layout should have a focused panel after init")`. Static
  text only. `format!` in a panic message is how an MXID reaches a crash
  report.
- `unwrap` is flagged outside tests (`unwrap_used`); `lock().unwrap()`
  is allowed (`allow-unwrap-types = ["std::sync::LockResult"]`), because
  a poisoned lock means another thread already panicked.
- No `todo!()`, `unimplemented!()` or `panic!` as a placeholder in
  committed code. Unfinished work is an open TODO.md item, and the code
  that is there returns a real error.
- A panic inside a tokio task kills only that task and surfaces as a
  `JoinError`. Inside an account actor it stops that account silently
  unless the supervisor holds the `JoinHandle` and logs its exit
  ([async.md](async.md)).
- GPUI's `KeyBinding::new` and duplicate action registration panic; the
  gpui skill covers both.

## Errors from kyubi-core

The core returns decisions, not errors to propagate blindly.

- The shell maps each core value into its own type with an exhaustive
  `match`, and formats that. The orphan rule stops a shell crate from
  writing `impl Display for kyubi_core::...`. That is the default until
  [Q26](../../../../docs/open-questions.md#for-the-user) decides whether
  `kyubi-core` may hold a small formatting module outside `verus!`;
  write no formatting inside `kyubi-core` before then.
- An `Err` from the core is authoritative. Do not retry with other
  arguments to get an `Ok`, and do not take a path that skips the check.
- Permissions come as capability tokens only the core can construct
  (`ShareGrant`, `Authorized`): private fields, no public constructor,
  no `Clone`. The effectful shell function takes the token as a
  parameter, so its code path cannot skip the check (D15).

## Fail closed

For an account with network policy `tor` or `tor-external`, an
unreachable bridge is an error the user sees. Nothing retries over
another route, and no error path builds a different client (D6). The
same holds for every security check: a `match` arm that turns a refusal
into a default value is a defect, however reasonable the default looks.

## Types and signatures

1. **Newtype every identifier and unit.** `AcctId`, never `String`;
   ruma's `OwnedRoomId`, `OwnedUserId` and `OwnedEventId` for Matrix
   IDs; `Duration`, never `u64` milliseconds.
2. **Parse, don't validate.** Private fields, and the only constructors
   are `parse`, `TryFrom`, `FromStr` or `new(..) -> Result`. Every
   holder of the type then holds a valid value. The core's identifier
   parsers are the model (`parse(&str) -> Result<Self, IdError>`).
3. **Conversions.** `From` only for lossless, infallible, unsurprising
   conversions; `TryFrom` for checked ones; `FromStr` for text.
   Implement `From`, never `Into` (`from_over_into`).
4. **Constructors.** `new` or a struct literal for up to about three
   required parameters; `Default` plus struct-update syntax for options;
   a `bon` builder for more. A no-argument `new()` implies `Default`.
5. **Parameters.** `&str`, `&[T]`, `&Path` for read-only input;
   `impl Into<String>` only when the function stores the value;
   `impl AsRef<Path>` only on public entry points. Enums or newtypes
   instead of `bool` flags and `Option` flags. Generic parameters
   (proposed): `impl Trait` in argument position unless the type is
   named twice, a caller needs turbofish, or the function is a public
   trait method; then `<T: Trait>`, moving to a `where` clause at two or
   more bounds (`impl_trait_in_params` is restriction and stays off).
6. **Iteration** (proposed). Iterator chains when the result is a value
   (`map`, `filter`, `collect::<Result<Vec<_>, _>>()?`); `for` loops for
   side effects, `?`, `.await` or an early `return`. `needless_for_each`
   (pedantic, on) enforces the second half.
7. **Returns.** `impl Iterator<Item = T>` when callers usually stream;
   `Option<&T>`, not a cloned `Option<T>`; `Cow<'_, str>` only when
   borrowing is the common case.
8. **`#[must_use]`** on guard types, on builder methods returning `Self`
   (`return_self_not_must_use`, on through pedantic), and on pure
   functions whose only effect is the return value. Not by blanket
   (`must_use_candidate` is off).
9. **`Debug`.** Derive it on plain data. A type holding a secret or an
   identifier implements `Debug` by hand and redacts, or wraps the value
   in `secrecy::SecretString` ([security.md](security.md#secrets)).
   `Display` is for end-user text.
10. **Exhaustive matches** on kyubi's own enums, `VectorDiff` and
    network policies: no `_ =>` arm, so a new variant breaks the build
    where it must be handled.
11. **Typestate** only where misuse is a real bug and there are two or
    three states (an account not yet logged in). Actor and connection
    state machines are runtime enums.

## Ownership

- Borrow first. Clone only to cross a task, thread or ownership
  boundary. "Clone to satisfy the borrow checker" is the characteristic
  agent defect; `implicit_clone` and `needless_pass_by_value` (pedantic)
  and `unnecessary_to_owned` (perf) catch part of it, and
  `redundant_clone` (nursery) is run during review
  ([lints.md](lints.md#running-the-lints)).
- `Arc` only for ownership shared across tasks or threads. Write
  `Arc::clone(&x)` (`clone_on_ref_ptr`).
- No `Rc<RefCell<..>>` or `Arc<Mutex<..>>` webs. UI state lives in GPUI
  entities; account state lives in its actor and is reached through
  messages (architecture, runtimes and threads).
- `Cell` for `Copy` flags; `RefCell` only with borrows that never span a
  re-entrant call or an `.await`.
- A `'static` bound on a spawned future means "owns its data": move
  owned values or `Arc`s in. Never `Box::leak` or a global to satisfy
  it.
- Elide lifetimes, but write `Foo<'_>` in paths
  (`elided_lifetimes_in_paths`, through `rust_2018_idioms`).
- `core::mem::DropGuard` for cleanup on scope exit.

## Visibility and traits

- Private by default, then `pub(crate)`; `pub` only for the crate's API
  (`unreachable_pub`). Do not enable `redundant_pub_crate`, which
  contradicts it.
- Never widen visibility, or add `#[cfg(test)] pub` hooks, for a test.
- Seal a trait only where an outside implementation would break an
  invariant. `FeatureModule` is meant to be implemented, so it is not
  sealed.
- Native `async fn` in traits (1.75) is not dyn-compatible. A
  `dyn FeatureModule` that needs async methods returns
  `Pin<Box<dyn Future<Output = T> + Send + '_>>` or uses `async-trait`
  0.1.92, which matrix-sdk already pulls in. Return-type notation is not
  stable, so a `Send` bound on a trait's future is written by desugaring
  to `-> impl Future<Output = T> + Send`.
