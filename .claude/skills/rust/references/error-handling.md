# Error handling

**Proposed**, except where a D-record is named. Code sketches are
unchecked.

## Contents

- [Which error type where](#which-error-type-where)
- [Library errors with thiserror](#library-errors-with-thiserror)
- [Binaries and anyhow](#binaries-and-anyhow)
- [Errors from kyubi-core](#errors-from-kyubi-core)
- [Error text is a leak path](#error-text-is-a-leak-path)
- [Panics, unwrap and expect](#panics-unwrap-and-expect)
- [Errors across the GPUI boundary](#errors-across-the-gpui-boundary)
- [Fail closed](#fail-closed)

## Which error type where

| Crate kind | Error type | Why |
|---|---|---|
| `kyubi-core`, `kyubi-socks` (verified) | Plain enums and decision enums inside `verus!{}`; no derives (Q13) | The verified subset excludes `Debug`, `Display` and serde ([verification.md](../../../../docs/verification.md)) |
| Library crates: `kyubi-net`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui`, `kyubi-feature-*` | One `thiserror` enum per module boundary that callers match on | Callers branch on the variant: retry, show "server unsupported", fail closed |
| Binaries: `kyubi`, `kyubi-tor` | `anyhow::Result` in `main` and startup wiring only | Nobody matches on a startup failure; it is reported and the process exits |

thiserror 2.0.21 and anyhow 1.0.105 were current on 2026-11-28
(crates.io API). anyhow is in the graph anyway: GPUI and the vendored
`gpui_tokio` (`Tokio::spawn_result` returns `Task<anyhow::Result<R>>`)
depend on it. That is not a licence to use it in libraries.

## Library errors with thiserror

```rust
// Unchecked sketch.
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

- Variants name what the caller does differently, not where the error
  came from. Two causes the caller treats the same are one variant.
- Wrap the cause with `#[source]`; do not interpolate it into the
  message with `{0}`. The message then stays free of whatever the
  cause's `Display` prints (see the leak section), and a report walks
  `source()` when it wants the chain.
- `#[from]` only where the conversion is the one obvious meaning. A
  blanket `#[from] matrix_sdk::Error` turns every SDK failure into one
  variant and hides the cases D13 and D6 need to tell apart.
- Never `Box<dyn std::error::Error>` or `String` as a library error
  type.
- `Result<T, E>` with `E: std::error::Error + Send + Sync + 'static`, so
  the error crosses the tokio-to-GPUI boundary.

## Binaries and anyhow

- `fn main() -> anyhow::Result<()>` is fine for `kyubi-tor`, whose
  stdout is parsed by the GUI: report the error on stderr in the
  redacted form, then exit non-zero.
- `.context("opening the account registry")` describes the step, never
  the data. Context strings are static text.
- Below startup, `kyubi`'s own modules use typed errors like a library.

## Errors from kyubi-core

`kyubi-core` returns decisions (`Result` or an enum such as the
key-share policy's verdict), not errors to propagate blindly.

- verification.md says the shell crates own all formatting and
  serialization of core types. The orphan rule means a shell crate
  cannot write `impl Display for kyubi_core::layout::EditError`, so the
  rule is: **the shell maps each core value into its own type with an
  exhaustive `match`**, and formats that. An `impl Display` inside
  `kyubi-core`, outside `verus!{}`, would be shorter, but
  verification.md does not allow it today; it needs a decision first
  (see open-questions.md).
- An `Err` from the core is a decision. Treat it as authoritative: do
  not retry with different arguments to get an `Ok`, and do not fall
  back to a path that skips the core check.

## Error text is a leak path

D7 forbids identifiers in log lines and panic messages, and error
messages end up in both.

- `matrix_sdk`, `ruma`, `reqwest` and `url` errors can print URLs,
  homeserver names and user or room IDs in their `Display`. Treat every
  foreign error's `Display` as untrusted text: it goes through the
  redactor before a log line or a crash report, like any other field
  ([logging.md](logging.md)).
- kyubi's own error messages carry no identifiers at all. Put the
  context in structured fields: `acct` (the `acct-id`), a static step
  name, a status code.
- The UI may show identifiers: the user sees their own accounts and
  rooms. Build the UI message from the typed variant and the context the
  view already holds, not by `to_string()` on the error chain.

## Panics, unwrap and expect

- `unwrap_used` warns in non-test code; `expect` is allowed, so that
  each remaining panic site carries its reason
  ([code-style.md](code-style.md#lint-levels)). Tests may use both.
- An invariant violation is the one legitimate panic. Use
  `expect("invariant: ...")` and state the invariant, with no runtime
  data in the message. `format!` in a panic message is how an MXID
  reaches a crash report.
- The panic hook writes a local, redacted crash report
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#crash-dumps)).
  A panic inside a tokio task kills only that task and surfaces as a
  `JoinError`; inside an account actor it stops that account silently
  unless the supervisor observes the `JoinHandle`. Hold every actor's
  handle and log its exit.
- `KeyBinding::new` in GPUI panics on a parse error. Use it only for
  compile-time constant bindings; user keymaps go through the fallible
  `KeyBinding::load`
  ([research/gpui.md](../../../../docs/research/gpui.md#3-actions-keybindings-dispatch-tree-keymaps-v)).
- Registering two GPUI actions with the same name panics at `App`
  creation. The registry test in
  [features-and-mscs.md](../../../../docs/features-and-mscs.md) catches
  it before a user does.

## Errors across the GPUI boundary

- `Tokio::spawn` returns `Task<Result<R, JoinError>>`. A `JoinError`
  means the tokio task panicked or was cancelled; handle it separately
  from the operation's own `Result`.
- Entity access from async GPUI code is fallible
  (`this.update(cx, ...)?`): the view may have closed. That error means
  "stop", not "report".
- `.detach_and_log_err(cx)` logs through GPUI's own path. Check that the
  message it logs is redacted before using it on anything that carries
  identifiers.

## Fail closed

For an account with network policy `tor` or `tor-external`, a failure to
reach the bridge is an error the user sees. Nothing retries over another
route, and no error path constructs a different client (D6). The same
holds for every security check: a `match` arm that turns a refusal into
a default value is a defect, however reasonable the default looks
([code-review.md](code-review.md)).
