# Logging with tracing

Nothing makes an agent add logging: no test asserts it, and the feature
works without it. On kyubi the opposite failure is as costly, because a
log line is the easiest way for an MXID, a room ID or a token to leave
the process. Both halves are here. The design is in
[privacy-and-security.md, logs](../../../../docs/privacy-and-security.md#logs-and-the-verified-redactor);
the redactor in `kyubi-core` is **proposed, to be proved with Verus**,
not yet verified. The record format, event names and the `kyubi logs`
outline follow [D22](../../../../docs/architecture.md#decision-records),
which is **proposed**, and so is everything else here. Versions: tracing
0.1.44, tracing-subscriber 0.3.23 (crates.io API, 2026-11-28).

## Contents

- [The pipeline](#the-pipeline)
- [Structured records (D22)](#structured-records-d22)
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
    d["matrix-sdk, ruma, reqwest<br/>tracing events"] --> L
    g["gpui<br/>log records via LogTracer"] --> L
    h["kyubi-tor stderr"] --> L
    L["kyubi's one layer<br/>keyed-hash tags per run"] --> R["kyubi-core redactor"]
    R --> J["JSON Lines record"]
    J --> ring["in-memory ring buffer<br/>log view, kyubi-ctl logs"]
    J -. "privacy.logs.to_file" .-> files["per-acct-id .jsonl files<br/>under &lt;cache&gt;/logs/"]
    ring --> O["kyubi logs: outline,<br/>names and types only"]
    files --> O
```

- Every message and field value passes through the redactor before it is
  shown or written. It replaces each identifier with a kind and a tag
  that is a keyed hash under a key generated at startup, so lines
  correlate within a run and not across runs.
- The default sink is an in-memory ring buffer shown in the log view.
  `privacy.logs.to_file` (application scope, default `false`) also
  writes one JSON Lines file per `acct-id` plus one for the application.
  Nothing reaches the disk while it is `false`.
- No setting turns the redactor off. A level filter removes records,
  never the redaction of the ones it keeps.
- tracing-subscriber 0.3.20 and later escape ANSI sequences in field
  values (RUSTSEC-2025-0055). **Escaping is not redaction**; the
  redactor still has to remove identifiers.

## Structured records (D22)

Agents debug from logs, and kyubi's logs hold identifiers and message
metadata. Names and shapes are safe to read; values are not. D22
separates the two
([privacy-and-security.md](../../../../docs/privacy-and-security.md#logs-and-the-verified-redactor)).

- **Written-out event names, declared once.** Each crate that logs
  declares its events in one `log_events` module: a constant per event
  holding its name (lowercase and dotted, such as `net.client_built`),
  its level, and the names and JSON types of its fields. Every call site
  passes that constant through the macros' `name:` argument; a string
  literal, a `format!` or a missing `name:` fails the source-walk test.
  Without a name, tracing calls the event `"event <file>:<line>"`, which
  changes whenever code moves. tracing 0.1.44 accepts `name:` on
  `event!` and on `info!`, `warn!` and the other level macros, before
  `target:` and `parent:`, and stores it in the callsite's `static`
  metadata, so it must be a constant expression (`src/macros.rs`, read
  2026-11-29). A name never carries data. The macro or table type that
  declares the constants is settled with the first logging code.

  ```rust
  // Unchecked sketch; the event and module names are illustrative.
  tracing::info!(name: log_events::SYNC_STARTED, rooms = n);
  ```

- **Tests pin the names**
  ([testing-and-automation.md, layer 7](../../../../docs/testing-and-automation.md#7-log-event-names)).
  An insta snapshot per crate pins the declared list (name, level, field
  names and types), so adding, renaming or removing an event or field is
  a snapshot diff the commit justifies. A test in `kyubi` fails on a
  duplicate name, a name outside the dotted form, or a field name on a
  short deny list (`token`, `password`, `body`, `display_name` and the
  like). A source walk checks that every event macro uses a declared
  constant, and a capturing layer checks that emitted fields match their
  declaration. Dependencies' events pass through the same layer and
  redactor under whatever names they bring.

- **One JSON object per line.** kyubi's own layer serializes each event
  as JSON Lines: time (UTC), level, target, event name, the fields of
  the spans the event is in, and the event's own fields. String values
  go through the redactor before serialization; numbers and booleans
  pass unchanged. tracing-subscriber's `json` feature is not used,
  because redaction has to happen before serializing.

- **Messages are static.** A message argument, when there is one, is a
  plain string. Interpolated text is data the outline cannot separate
  from the name; put it in a field.

- **Debug by outline.** `kyubi logs` reads log files only, and prints
  for each record its time, level, target, event name and the names and
  JSON types of its fields, and never a value. The shipping `kyubi`
  binary is not a client of the automation endpoint. A running
  development build's ring buffer is read by `kyubi-ctl logs`, through
  the automation endpoint (D25), which prints the same outline. How the
  outline would reach a running release build's buffer is
  [Q113](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
  Use the outline first: it shows what happened, when and in which
  account's span.

- **Values by name, with permission.** `kyubi logs --show FIELD` prints
  only the named field's stored, redacted values. Run it only with the
  user's permission for the task. `kyubi-ctl logs --show` follows D22
  too, but every automation session runs on harness accounts only, so
  its values are synthetic and need no permission
  ([testing-and-automation.md](../../../../docs/testing-and-automation.md#subcommands)).

## Who installs the subscriber

- Only the `kyubi` binary installs a subscriber, once, at startup,
  before the tokio runtime starts a task. `kyubi-tor` installs a minimal
  one that writes to stderr, which the GUI reads and redacts; its stdout
  carries only the bootstrap protocol.
- Library crates call the `tracing` macros and nothing else. A library
  that calls `tracing_subscriber::fmt::init()` or `set_global_default`
  takes the decision from the binary and bypasses the redactor.
- GPUI logs through the `log` crate. tracing-subscriber's default
  `tracing-log` feature makes `init()` and `try_init()` install
  `LogTracer`, so those records arrive as tracing events (checked in
  tracing-subscriber's `util.rs`). A hand-built subscriber registered
  with `set_global_default` must install `LogTracer` itself.
- No `log`, `env_logger`, `println!`, `eprintln!` or `dbg!` in kyubi
  code (the restriction lints in [lints.md](lints.md)).

## Per-account spans

Each account actor runs inside one span carrying its `acct-id`
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md)).

```rust
// Unchecked sketch.
use tracing::Instrument;

let span = tracing::info_span!("account", acct = %acct_id);
tracker.spawn(actor.run().instrument(span));
```

- `acct` is the field name everywhere; its value is the `AcctId`
  newtype's `Display`, `acct-` and a UUID. The log view filters on it.
- **Span context does not follow `tokio::spawn`.** A task spawned inside
  the actor starts with no parent unless passed one:
  `tokio::spawn(fut.in_current_span())`. The same holds for
  `spawn_blocking` (enter a cloned span inside the closure) and for
  futures sent across `gpui_tokio`. A line without `acct` cannot be
  filtered to its account and lands in the application file.
- Never hold `Span::enter()` or `entered()` across `.await`; the tracing
  docs say it gives incorrect traces. Use `.instrument(span)` or
  `span.in_scope(..)`. `clippy.toml` lists both guard types in
  `await-holding-invalid-types`.
- Do not nest one account's span inside another's. Code acting for two
  accounts (the key-share executor, D12) opens a span per side, in turn.

## What a field may hold

| May hold | Never holds |
|---|---|
| `acct-id`, `PanelId`, `NodeId`, interned row numbers | MXIDs, room IDs, aliases, event IDs, `mxc://` URIs, homeserver names (AGENTS.md) |
| Counts, sizes, durations, HTTP status codes, retry numbers | Access or refresh tokens, `Authorization` values, SOCKS credentials, keys, passphrases |
| Static step names: `step = "keyring_read"` (the event's own name goes in `name:`) | Message bodies, display names, topics, any user-written text, at any level |
| Variants of kyubi's own error types | `to_string()` of a foreign error chain inside the message |

- Structured fields, not interpolation:
  `info!(name: log_events::SYNC_STARTED, rooms = n)` inside the
  account's span. Filters, the redactor and the outline see fields; they
  cannot parse a formatted message.
- The redactor is the second line, not the first. Its proof is relative
  to the identifier grammar: an identifier split across fields,
  base64-encoded or in a format the grammar does not cover can survive.
- When a room ID is needed to diagnose a problem, record it as its own
  field (`room = %room_id`) so the redactor sees it whole. Prefer the
  interned row number when it suffices.
- Message bodies never reach a log, redacted or not. The redactor does
  not look for them; the sentinel test is the only guard
  ([testing.md](testing.md#privacy-tests)).

## instrument and its defaults

`#[tracing::instrument]` records **every argument** as a span field by
default (tracing docs). A function taking `&Room`, `&UserId` or a
session puts identifiers or tokens into every span it opens.

```rust
// Unchecked sketch.
#[tracing::instrument(skip_all, fields(acct = %self.acct, step = "paginate"))]
async fn paginate(&self, room: &Room, count: u16) -> Result<(), PaginateError> {
    // ...
}
```

- Always `skip_all`, then add fields by hand.
- `ret` and `err` record the return value and error: use them only when
  the type carries no identifier.
- matrix-sdk's own functions add identifiers on purpose
  (`#[instrument(skip_all, fields(room_id = ?self.inner.room_id()))]` in
  `room/mod.rs` at 0.20.0). Those fields reach kyubi's layer like any
  other, which is why the redactor runs on dependency events too.

## Levels

| Level | For | Example |
|---|---|---|
| `error` | A failure the user sees, or an account that stopped | actor exited; store failed to open; bridge refused every request |
| `warn` | Degraded but working, or a security refusal | a retry; a setting ignored above its max scope; a key share refused by policy |
| `info` | Lifecycle, at most a few lines a minute per account | account started; sync state changed; Tor bootstrap at 100% |
| `debug` | Per operation | a pagination request and its duration; a cache hit or miss |
| `trace` | Wire-level and loop internals | each `VectorDiff` batch's size |

- Fallback paths and caches log at `debug` when they fire.
- A refusal on a security path (fail-closed Tor, policy denial,
  disallowed scope) logs at `warn` with a static reason.

## Dependencies' logs

- Default filter (**proposed**): `info` for kyubi's crates; `warn` for
  `matrix_sdk*`, `ruma*`, `reqwest`, `hyper*` and `gpui*`. Raising a
  dependency's level is a debugging act, and the case where most
  identifiers appear.
- Whether the filter is a setting or comes from `RUST_LOG` is not
  designed yet. If `RUST_LOG` is honoured, it never disables the
  redactor. `env-filter` is a tracing-subscriber feature to enable for
  it.
- arti in `kyubi-tor` already uses `safelog`; kyubi redacts the helper's
  stderr anyway.

## Panic messages

- The panic hook writes a local, redacted crash report: the redacted
  message and a symbolized backtrace, no memory contents, never uploaded
  ([crash dumps](../../../../docs/privacy-and-security.md#crash-dumps)).
- Panic messages are static:
  `.expect("every panel should be in one tab group")`. Never
  `panic!("unknown room {room_id}")`
  ([errors-and-api.md](errors-and-api.md#panics-unwrap-and-expect)).
- Panic messages print the thread ID since 1.91; thread names carry no
  identifiers.

## When to add logging

Code with any of these gets a diagnostic channel in the same change, or
a sentence in the report saying why not:

- a network call or a retry;
- a cache, a fallback, or a decision that silently picks one of two
  paths;
- a subprocess (the Tor helper), a file watcher, a keyring access;
- an actor's start, stop and exit reason.

## Testing logs

- Capture output with a scoped subscriber
  (`tracing::subscriber::with_default`) writing to a buffer the test
  owns, so parallel tests do not share the global one. The default
  applies to the current thread only: run the code on a current-thread
  runtime, or events from tokio workers escape the capture and the
  assertion passes on an empty buffer.
- Assert on event names and fields, not formatted strings.
- The event-name test is updated in the same commit as the event; never
  delete an entry to make it pass.
- The sentinel and redactor-corpus tests are required for any change to
  the log pipeline ([testing.md](testing.md#privacy-tests)).
