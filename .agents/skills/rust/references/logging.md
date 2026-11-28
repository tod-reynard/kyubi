# Logging with tracing

Nothing makes an agent add logging: no test asserts it and the feature
works without it. On kyubi the opposite failure is as costly: a log line
is the easiest place for an MXID, a room ID or a token to leave the
process. Both halves are here. The design is in
[privacy-and-security.md, logs](../../../../docs/privacy-and-security.md#logs-and-the-verified-redactor);
the redactor in `kyubi-core` is **proposed, to be proved with Verus**,
not yet verified. Everything else here is **proposed**. Code sketches
are unchecked.

## Contents

- [The pipeline](#the-pipeline)
- [Who installs the subscriber](#who-installs-the-subscriber)
- [Per-account spans](#per-account-spans)
- [What a field may hold](#what-a-field-may-hold)
- [instrument and its defaults](#instrument-and-its-defaults)
- [Levels](#levels)
- [Dependencies' logs](#dependencies-logs)
- [Panic messages](#panic-messages)
- [When to add logging](#when-to-add-logging)
- [Testing logs](#testing-logs)

## The pipeline

```mermaid
flowchart LR
    k["kyubi code<br/>tracing events and spans"] --> L
    d["matrix-sdk, ruma, reqwest, gpui<br/>their own tracing events"] --> L
    h["kyubi-tor stderr"] --> L
    L["kyubi's one formatting layer<br/>keyed-hash tags per run"] --> R["kyubi-core::redact<br/>find + apply"]
    R --> ring["in-memory ring buffer<br/>log view"]
    R -. "privacy.logs.to_file" .-> files["&lt;cache&gt;/logs/&lt;acct-id&gt;"]
```

- tracing 0.1.44 and tracing-subscriber 0.3.23 (crates.io API,
  2026-11-28). matrix-sdk 0.20 itself depends on `tracing ^0.1.44`.
- Every message and every field value passes through the redactor before
  it is shown or written. The redactor replaces each identifier span
  with `<kind:tag>`, where the tag is a keyed hash under a key generated
  at startup: lines correlate within a run and not across runs.
- Default sink: an in-memory ring buffer shown in the log view.
  `privacy.logs.to_file` (default `false`) writes one file per `acct-id`
  plus one for the application. `privacy.logs.redact` (default `true`)
  can be turned off for a debugging session, with a persistent banner.

## Who installs the subscriber

- Only the `kyubi` binary installs a subscriber, once, at startup,
  before the tokio runtime starts any task. `kyubi-tor` installs its own
  minimal one that writes to stderr, which the GUI reads and redacts;
  its stdout carries only the bootstrap protocol.
- Library crates call the `tracing` macros and nothing else. A library
  that calls `tracing_subscriber::fmt::init()` or `set_global_default`
  takes the decision away from the binary and bypasses the redactor.
- Never `println!` or `eprintln!` for diagnostics; clippy denies both
  ([code-style.md](code-style.md#lint-levels)).

## Per-account spans

Each account actor runs inside one span carrying its `acct-id`
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md):
"every tracing span of the actor carries `acct-id`, never the MXID").

```rust
// Unchecked sketch.
use tracing::Instrument;

let span = tracing::info_span!("account", acct = %acct_id);
let handle = runtime.spawn(actor.run().instrument(span));
```

- `acct` is the field name everywhere, and its value is the `AcctId`
  newtype's `Display`, which prints `acct-<uuid>`. The log view filters
  on it.
- **Span context does not follow `tokio::spawn`.** A task spawned from
  inside the actor starts with no parent span unless you pass it on:
  `tokio::spawn(fut.in_current_span())`. The same holds for work handed
  to `spawn_blocking` (enter a cloned span inside the closure) and for
  futures sent across `gpui_tokio::Tokio::spawn`. A line without `acct`
  cannot be filtered to its account, and lands in the application's
  file.
- Do not nest an account span inside another account's span. Code that
  acts for two accounts (the key-share executor, D12) opens a span per
  side, in turn.

## What a field may hold

| May hold | Never holds |
|---|---|
| `acct-id`, `PanelId`, `NodeId`, interned row numbers | MXIDs, room IDs, aliases, event IDs, `mxc://` URIs, homeserver names (D7) |
| Counts, sizes, durations, HTTP status codes, retry numbers | Access or refresh tokens, `Authorization` values, SOCKS credentials, keys, passphrases |
| Static step names: `"sync_start"`, `"keyring_read"` | Message bodies, display names, topics, any user-written text, at any level |
| Enum variants of kyubi's own error types | `to_string()` of a foreign error chain inside the message text |

- The redactor is a second line, not the first. Its proof is relative to
  the identifier grammar: an identifier split across fields,
  base64-encoded or inside a format the grammar does not cover can
  survive. Do not write identifiers in the hope that it catches them.
- When a room ID is needed to diagnose a problem, record it as a field
  of its own (`room = %room_id`), never formatted into the message
  string, so the redactor sees it whole and tags it. Prefer the interned
  row number when it suffices.
- Message bodies never reach a log, redacted or not. The redactor does
  not look for them, and the sentinel test is the only guard
  ([testing.md](testing.md#privacy-tests)).
- GPUI key-context values and element IDs are visible in GPUI's
  inspector and logs too. They carry no identifiers and no `acct-id`
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md)).

## instrument and its defaults

`#[tracing::instrument]` records **every argument** as a span field,
using its `Debug` implementation, unless told otherwise
([tracing-attributes docs](https://docs.rs/tracing-attributes/latest/tracing_attributes/attr.instrument.html)).
A function taking `&Room`, `&UserId` or a session puts identifiers or
tokens into every span it opens.

```rust
// Unchecked sketch.
#[tracing::instrument(skip_all, fields(acct = %self.acct, step = "paginate"))]
async fn paginate(&self, room: &Room, count: u16) -> Result<(), PaginateError> {
    // ...
}
```

- Always `skip_all`, then add fields by hand.
- `ret` and `err` record the return value and the error with `Debug` or
  `Display`: use them only when the type carries no identifier.
- matrix-sdk's own functions follow the same pattern and add identifiers
  on purpose:
  `#[instrument(skip_all, fields(room_id = ?self.inner.room_id()))]`
  appears in `room/mod.rs` at the 0.20.0 tag. Those fields reach kyubi's
  layer like any other, which is why the redactor runs on dependency
  events too.

## Levels

| Level | For | Example |
|---|---|---|
| `error` | A failure the user sees, or an account that stopped | actor exited; store failed to open; bridge refused every request |
| `warn` | Degraded but working, or a security-relevant refusal | a retry; a setting ignored above its max scope; a key share refused by policy |
| `info` | Lifecycle, at most a few lines a minute per account | account started, sync state changed, Tor bootstrap reached 100% |
| `debug` | Per operation | a pagination request and its duration; a cache hit or miss |
| `trace` | Wire-level and loop internals | each `VectorDiff` batch's size |

- Fallback paths and caches log at `debug` when they fire; silent
  fallbacks are the hardest defect to find later.
- A refusal on a security path (fail-closed Tor, policy denial,
  disallowed scope) logs at `warn` with the reason as a static string.

## Dependencies' logs

- Default filter (**proposed**): `info` for kyubi's crates, `warn` for
  `matrix_sdk*`, `ruma*`, `reqwest`, `hyper*` and `gpui*`. Raising a
  dependency's level is a debugging act, and it is the case where most
  identifiers appear.
- Whether the filter is a setting or comes from `RUST_LOG` is not
  designed yet (see open-questions.md). If `RUST_LOG` is honoured, it
  never disables the redactor.
- arti in `kyubi-tor` already uses `safelog`; kyubi redacts the helper's
  stderr anyway.

## Panic messages

- The panic hook writes a local, redacted crash report: the redacted
  message and a symbolized backtrace, no memory contents, never uploaded
  ([privacy-and-security.md, crash dumps](../../../../docs/privacy-and-security.md#crash-dumps)).
- Panic messages are static:
  `expect("invariant: every panel is in one tab group")`. Never
  `panic!("unknown room {room_id}")`
  ([error-handling.md](error-handling.md#panics-unwrap-and-expect)).

## When to add logging

Code with any of these gets a diagnostic channel in the same change, or
a sentence in the report saying why not:

- a network call or a retry;
- a cache, a fallback, or a decision that silently picks one of two
  paths;
- a subprocess (the Tor helper), a file watcher, a keyring access;
- an actor's start, stop and exit reason.

## Testing logs

- Capture output in tests with a scoped subscriber
  (`tracing::subscriber::with_default`) writing to a buffer the test
  owns, so parallel tests do not share one global subscriber. The
  default applies to the current thread only: run the code under test on
  a current-thread runtime, or events from tokio worker threads escape
  the capture and the assertion passes on an empty buffer.
- Assert on fields, not on formatted strings.
- The sentinel and redactor-corpus tests in
  [testing.md](testing.md#privacy-tests) are required for any change to
  the log pipeline.
