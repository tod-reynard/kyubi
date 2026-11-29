# Logging with tracing

Nothing makes an agent add logging: no test asserts it, and the feature
works without it. In a project that handles user identifiers, tokens or
private content, the opposite failure is as costly, because a log line
is the easiest way for them to leave the process. Both halves are here.
A project's own logging design wins where it has one.

Versions: tracing 0.1.44, tracing-subscriber 0.3.23 (crates.io API,
2026-11-28). Sources: <https://docs.rs/tracing/0.1.44/tracing/>,
<https://docs.rs/tracing-subscriber/0.3.23/tracing_subscriber/>, and
tracing's source at the same versions
(<https://github.com/tokio-rs/tracing>). Code sketches are unchecked.

## Contents

- [A redacting pipeline](#a-redacting-pipeline)
- [Structured records with written-out names](#structured-records-with-written-out-names)
- [Who installs the subscriber](#who-installs-the-subscriber)
- [Per-owner spans](#per-owner-spans)
- [What a field may hold](#what-a-field-may-hold)
- [instrument and its defaults](#instrument-and-its-defaults)
- [Levels](#levels)
- [Dependencies' logs](#dependencies-logs)
- [Panic messages](#panic-messages)
- [When to add logging](#when-to-add-logging)
- [Testing logs](#testing-logs)

## A redacting pipeline

The shape for a privacy-sensitive application:

```mermaid
flowchart LR
    k["own code<br/>tracing events and spans"] --> L
    d["dependencies<br/>tracing events"] --> L
    g["log-crate users<br/>via LogTracer"] --> L
    h["helper process stderr"] --> L
    L["one project layer"] --> R["redactor"]
    R --> J["JSON Lines record"]
    J --> ring["in-memory ring buffer"]
    J -. "opt-in setting" .-> files["log files"]
```

- Every message and field value passes through the redactor before it is
  shown or written. A redactor that replaces each identifier with a kind
  and a tag keyed by a per-run random key lets lines correlate within a
  run and not across runs.
- An in-memory ring buffer as the default sink, with files opt-in, keeps
  logs off the disk unless the user asked.
- No setting turns the redactor off. A level filter removes records,
  never the redaction of the ones it keeps.
- tracing-subscriber 0.3.20 and later escape ANSI sequences in field
  values (RUSTSEC-2025-0055). **Escaping is not redaction**; the
  redactor still has to remove identifiers.
- tracing-subscriber's `json` feature serializes before any redaction
  can run. Redact-then-serialize needs the project's own layer.

## Structured records with written-out names

Agents debug from logs. Names and shapes are safe to read; values may
not be. Keeping the two apart makes logs useful without exposing data.

- **Written-out event names, declared once.** Each crate that logs
  declares its events in one module: a constant per event holding its
  name (lowercase and dotted, such as `net.client_built`), its level,
  and the names and types of its fields. Every call site passes that
  constant through the macros' `name:` argument. Without a name, tracing
  calls the event `"event <file>:<line>"`, which changes whenever code
  moves. tracing 0.1.44 accepts `name:` on `event!` and on `info!`,
  `warn!` and the other level macros, before `target:` and `parent:`,
  and stores it in the callsite's `static` metadata, so it must be a
  constant expression (`src/macros.rs`, read 2026-11-29). A name never
  carries data.

  ```rust
  // Unchecked sketch; the event and module names are illustrative.
  tracing::info!(name: log_events::SYNC_STARTED, rooms = n);
  ```

- **Tests pin the names.** A snapshot per crate pins the declared list
  (name, level, field names and types), so adding, renaming or removing
  an event or field is a snapshot diff the commit justifies. A test
  fails on a duplicate name, a name outside the dotted form, or a field
  name on a short deny list (`token`, `password`, `body`, `display_name`
  and the like). A source walk checks that every event macro uses a
  declared constant, and a capturing layer checks that emitted fields
  match their declaration.

- **One JSON object per line.** Time (UTC), level, target, event name,
  the fields of the spans the event is in, and the event's own fields.
  String values go through the redactor before serialization; numbers
  and booleans pass unchanged.

- **Messages are static.** A message argument, when there is one, is a
  plain string. Interpolated text is data an outline cannot separate
  from the name; put it in a field.

- **Debug by outline first.** A tool that prints each record's time,
  level, target, event name and field names and types, never a value,
  shows what happened, when and in which span. Read a value only by
  field name, and only with the user's permission when the logs are
  theirs.

## Who installs the subscriber

- Only the binary installs a subscriber, once, at startup, before the
  runtime starts a task. A helper process installs a minimal one that
  writes to stderr, which the parent reads and redacts; if its stdout is
  a protocol, nothing else goes there.
- Library crates call the `tracing` macros and nothing else. A library
  that calls `tracing_subscriber::fmt::init()` or `set_global_default`
  takes the decision from the binary and bypasses any redaction.
- Crates that log through the `log` crate (GPUI, keyring-core):
  tracing-subscriber's default `tracing-log` feature makes `init()` and
  `try_init()` install `LogTracer`, so those records arrive as tracing
  events (checked in tracing-subscriber's `util.rs`). A hand-built
  subscriber registered with `set_global_default` must install
  `LogTracer` itself.
- No `log`, `env_logger`, `println!`, `eprintln!` or `dbg!` in the
  project's code (the restriction lints in [lints.md](lints.md)).

## Per-owner spans

Each actor or long-lived owner (an account, a connection) runs inside
one span carrying an internal, non-identifying ID.

```rust
// Unchecked sketch.
use tracing::Instrument;

let span = tracing::info_span!("account", acct = %account_id);
tracker.spawn(actor.run().instrument(span));
```

- Use one field name for that ID everywhere, so a log view can filter on
  it.
- **Span context does not follow `tokio::spawn`.** A task spawned inside
  the actor starts with no parent unless passed one:
  `tokio::spawn(fut.in_current_span())`. The same holds for
  `spawn_blocking` (enter a cloned span inside the closure) and for
  futures sent across an executor bridge. A line without the ID cannot
  be filtered to its owner.
- Never hold `Span::enter()` or `entered()` across `.await`; the tracing
  docs say it gives incorrect traces. Use `.instrument(span)` or
  `span.in_scope(..)`. `clippy.toml` can list both guard types in
  `await-holding-invalid-types` ([lints.md](lints.md#clippytoml)).
- Do not nest one owner's span inside another's. Code acting for two
  owners opens a span per side, in turn.

## What a field may hold

| May hold | Never holds |
|---|---|
| Internal random IDs, interned row numbers, UI node IDs | User IDs, room or document IDs, aliases, event IDs, content URIs, user-tied host names |
| Counts, sizes, durations, HTTP status codes, retry numbers | Access or refresh tokens, `Authorization` values, proxy credentials, keys, passphrases |
| Static step names: `step = "keyring_read"` (the event's own name goes in `name:`) | Message bodies, display names, topics, any user-written text, at any level |
| Variants of the project's own error types | `to_string()` of a foreign error chain inside the message |

- Structured fields, not interpolation:
  `info!(name: log_events::SYNC_STARTED, rooms = n)` inside the owner's
  span. Filters, a redactor and an outline see fields; they cannot parse
  a formatted message.
- A redactor is the second line, not the first. It is only as good as
  its identifier grammar: an identifier split across fields,
  base64-encoded or in a format the grammar does not cover can survive.
- When an identifier is needed to diagnose a problem, record it as its
  own field (`room = %room_id`) so a redactor sees it whole. Prefer an
  interned number when it suffices.
- Message bodies never reach a log, redacted or not. A redactor does not
  look for them; a sentinel test is the only guard
  ([testing.md](testing.md#privacy-tests)).

## instrument and its defaults

`#[tracing::instrument]` records **every argument** as a span field by
default (<https://docs.rs/tracing/0.1.44/tracing/attr.instrument.html>).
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
- `ret` and `err` record the return value and error: use them only when
  the type carries no identifier.
- Libraries add identifiers on purpose: matrix-sdk 0.20.0's
  `room/mod.rs` has
  `#[instrument(skip_all, fields(room_id = ?self.inner.room_id()))]`.
  Those fields reach the project's layer like any other, which is why a
  redactor runs on dependency events too.

## Levels

| Level | For | Example |
|---|---|---|
| `error` | A failure the user sees, or an owner that stopped | actor exited; store failed to open; proxy refused every request |
| `warn` | Degraded but working, or a security refusal | a retry; a setting ignored; a request refused by policy |
| `info` | Lifecycle, at most a few lines a minute per owner | account started; connection state changed; bootstrap at 100% |
| `debug` | Per operation | a pagination request and its duration; a cache hit or miss |
| `trace` | Wire-level and loop internals | each diff batch's size |

- Fallback paths and caches log at `debug` when they fire.
- A refusal on a security path (fail-closed proxy, policy denial) logs
  at `warn` with a static reason.

## Dependencies' logs

- A sensible default filter: `info` for the project's crates; `warn` for
  chatty or identifier-heavy dependencies (`matrix_sdk*`, `ruma*`,
  `reqwest`, `hyper*`, `gpui*`). Raising a dependency's level is a
  debugging act, and the case where most identifiers appear.
- If `RUST_LOG` is honoured, it never disables redaction. `env-filter`
  is the tracing-subscriber feature to enable for it.
- arti uses `safelog` for its own redaction; redact a helper's stderr
  anyway.

## Panic messages

- A panic hook can write a local, redacted crash report: the redacted
  message and a symbolized backtrace, no memory contents, never uploaded
  without consent.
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
- a subprocess, a file watcher, a keyring access;
- an actor's start, stop and exit reason.

## Testing logs

- Capture output with a scoped subscriber
  (`tracing::subscriber::with_default`) writing to a buffer the test
  owns, so parallel tests do not share the global one. The default
  applies to the current thread only: run the code on a current-thread
  runtime, or events from tokio workers escape the capture and the
  assertion passes on an empty buffer.
- Assert on event names and fields, not formatted strings.
- An event-name test is updated in the same commit as the event; never
  delete an entry to make it pass.
- Sentinel and redactor-corpus tests belong with any change to the log
  pipeline ([testing.md](testing.md#privacy-tests)).
