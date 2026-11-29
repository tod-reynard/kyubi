# Async: tokio practice and the GPUI boundary

Kyubi has two executors. GPUI runs the main thread and its own
background pool. One multi-thread tokio runtime, owned by the `kyubi`
binary, runs every account actor, matrix-sdk, the Tor supervisor and
file watching (**decided**:
[architecture.md, runtimes and threads](../../../../docs/architecture.md#runtimes-and-threads)).
This file is the tokio side. Everything that runs on GPUI's side
(`cx.spawn`, `gpui_tokio::Tokio::spawn`, storing `Task`s, draining
streams into views, applying `VectorDiff` batches to a `ListState`) is
in **the gpui skill**'s `references/async-and-tokio.md`; load it for any
code that crosses the boundary. matrix-sdk services in depth: the
matrix-sdk skill.

Patterns below are **proposed**. Versions: tokio 1.54.1, tokio-util
0.7.20. Sources: tokio's docs and source at 1.54.1 and Alice Ryhl's
"Actors with Tokio" and "Async: what is blocking?", read 2026-11-28.

## Contents

- [The runtime](#the-runtime)
- [The boundary in one paragraph](#the-boundary-in-one-paragraph)
- [Account actors and channels](#account-actors-and-channels)
- [Structured concurrency and cancellation](#structured-concurrency-and-cancellation)
- [select! and cancel safety](#select-and-cancel-safety)
- [Locks](#locks)
- [Blocking work](#blocking-work)
- [Timing between accounts](#timing-between-accounts)
- [Testing async code](#testing-async-code)
- [Silent failures](#silent-failures)

## The runtime

- The `kyubi` binary builds one runtime at startup
  (`Builder::new_multi_thread().enable_all()`) and hands its handle to
  `gpui_tokio::init_from_handle`. Never `gpui_tokio::init(cx)`, which
  builds a second runtime of its own.
- Library crates never build a runtime and never call `block_on`. They
  are called from inside the runtime or take a `tokio::runtime::Handle`.
- Drop the `Runtime` in `main` after GPUI returns, or call
  `shutdown_timeout` there. Dropping it inside async code panics.
- `kyubi-tor` has its own runtime in its own process (D5).
- tokio 1.54 needs MSRV 1.85. `LocalRuntime` (stable since 1.51) exists
  for `!Send` work, but kyubi has no need for it today.

## The boundary in one paragraph

A future that uses tokio's I/O or timers (reqwest, tokio sockets,
`tokio::time`, every matrix-sdk call) must run on the tokio runtime.
Awaited directly on GPUI's executor it panics with
`there is no reactor running, must be called from the context of a Tokio 1.x runtime`.
Views therefore talk to accounts only through the `AccountHandle` trait,
which sends commands to the actor and hands back streams, so view tests
can substitute a fake. tokio's `sync` primitives are the exception: "All
synchronization primitives provided in this module are runtime
agnostic", except methods ending in `_timeout` (`tokio/src/sync/mod.rs`
at 1.54.1), so a view may await `mpsc::Receiver::recv` on GPUI's side.
The mechanics are the gpui skill's.

## Account actors and channels

One actor task per local account owns its `matrix_sdk::Client`,
`SyncService`, `RoomListService` and open `Timeline`s (glossary,
*account actor*).

- **Commands in:** a bounded `tokio::sync::mpsc` channel. Bounded, so a
  stuck actor applies backpressure instead of growing a queue. An
  unbounded channel needs a comment proving its producer is bounded.
- **Replies:** a `oneshot::Sender` inside the command for
  request-response operations.
- **Streams out:** room-list and timeline diffs and status values,
  forwarded over channels rather than handing matrix-sdk streams to the
  UI. Convert SDK items into kyubi's own row type on the tokio side, so
  the GPUI side never calls into matrix-sdk. The timeline subscription
  carries a drop handle; dropping it is how a closed panel releases it.
- **State changes:** `watch` for latest-value status (sync state, Tor
  bootstrap), `broadcast` only for fan-out to several listeners.
- **No shared mutable state between actors.** Two accounts share only
  the runtime. The key-share executor reads both stores only under a
  `ShareGrant` from the verified policy (D12).
- **Decisions stay in the core** (D15). An actor's loop converts inputs,
  calls `kyubi-core`, and carries out the answer. A retry delay, a sort
  order or a "should this notify" check written inline in the actor is a
  misplaced decision.
- **The actor is sans-IO** (D18, decided). The async code keeps every
  `.await`, task, timeout and I/O call, and nothing else. The logic
  between two awaits is a synchronous step function: the input that just
  arrived and the current state go in, the next state and the actions to
  perform come out, as in `rustls` and `quinn-proto`. A step that
  decides over plain data is a core function; one that converts or works
  on library types is a candidate verified island (the verus skill); the
  rest is shell code tested without a network. Await ordering,
  cancellation and races stay in the async shell and are tested
  ([testing-and-automation.md, Step functions and the async shell](../../../../docs/testing-and-automation.md#step-functions-and-the-async-shell)),
  including a drop test at each await where a task can be cancelled. A
  decision written inside an `async fn` is a review finding
  ([verification.md, Sans-IO shells](../../../../docs/verification.md#sans-io-shells)).

```rust
// Unchecked sketch of the shape; the names are illustrative.
loop {
    let input = tokio::select! {
        cmd = commands.recv() => Input::from(cmd),
        ev = sdk_stream.next() => Input::from(ev),
    };
    let (next, actions) = step(&state, input);   // synchronous, no I/O
    state = next;
    for action in actions { self.perform(action).await?; }
}
```

## Structured concurrency and cancellation

- **No detached `tokio::spawn`.** Every task belongs to a `JoinSet`
  ("When the JoinSet is dropped, all tasks in the JoinSet are
  immediately aborted") or a `tokio_util::task::TaskTracker`. An
  orphaned task outlives its account and leaks state between accounts.
- **Shut down with `CancellationToken`:** one per account, derived with
  `child_token` from an application token; `run_until_cancelled` and
  `drop_guard` exist on tokio-util 0.7.20.
- **Supervise.** The code that starts an actor holds its handle, and
  logs and surfaces its exit, panic included. An actor that dies
  silently looks to the user like an account with no new messages.
- **Span context does not follow `tokio::spawn`.** Pass it:
  `tokio::spawn(fut.in_current_span())` ([logging.md](logging.md)).
- A future is cancelled by being dropped at an `.await`. Code between
  two awaits always completes, so keep invariants restored at each await
  point.
- **Deadlines.** Every network or IPC await has a
  `tokio::time::timeout`, unless the SDK owns the timeout (inferred
  rule). matrix-sdk's send queue owns retries and local echo: never wrap
  a send in kyubi's own retry loop.

## select! and cancel safety

In a `tokio::select!` that loops, every branch that loses is dropped and
recreated. From tokio's `select!` docs:

| Cancel-safe | Not cancel-safe |
|---|---|
| `mpsc::Receiver::recv`, `broadcast::Receiver::recv`, `watch::Receiver::changed`, `StreamExt::next`, `CancellationToken::cancelled` | `AsyncReadExt::read_exact`, `read_to_end`, `AsyncWriteExt::write_all` (lose data) |
| | `Mutex::lock`, `RwLock::read`/`write`, `Semaphore::acquire`, `Notify::notified` (lose their place in the queue) |

Pin a non-safe future once, outside the loop, with `std::pin::pin!`, and
poll `&mut fut` in the branch, or move the work into its own task.
`CancellationToken::cancelled` is documented as cancel safe in
tokio-util 0.7.20's source.

## Locks

- `std::sync::Mutex` is the default for plain data. tokio's docs say it
  "is ok and often preferred" in async code. The rule that matters:
  **never hold any guard across `.await`**. Clippy's
  `await_holding_lock` and `await_holding_refcell_ref` (warn by default)
  catch the simple cases, not guards hidden in nested scopes, so review
  every `.lock()` in an `async fn`.
- `tokio::sync::Mutex` only when the critical section must await, such
  as an I/O resource.
- Prefer an actor to any shared mutex: a task owns the state and a
  handle sends it messages.
- Do not lock in a `match` scrutinee: the guard lives through every arm
  ([modern-rust.md](modern-rust.md#edition-2024-semantics)).
- std's `Mutex` and `RwLock` have been futex-based on Linux since 1.62
  and on Windows since 1.78 (`RELEASES.md`); `parking_lot` only after
  measured contention ([libraries.md](libraries.md)).

## Blocking work

Keep each stretch between `.await`s under roughly 10 to 100 µs (Ryhl).

| Work | Where it runs |
|---|---|
| OS keyring reads and writes, file I/O in an actor | `tokio::task::spawn_blocking`, which cannot be aborted |
| Argon2id passphrase stretching (D14) | `spawn_blocking`; it is deliberately slow |
| CPU batches (indexing, a large schema validation) | GPUI's background executor (architecture), or `rayon` off both executors |
| Anything on the GPUI main thread | Nothing that waits: no file I/O, no lock a tokio task holds, no `Handle::block_on` |

`std::thread::sleep`, `futures::executor::block_on`, `Handle::block_on`
and `task::block_in_place` are in `disallowed-methods`
([lints.md](lints.md#clippytoml)). Box futures larger than
`future-size-threshold` (16384 bytes; `large_futures`, pedantic):
matrix-sdk futures are large.

## Timing between accounts

D11 (**proposed**): accounts start syncing after independent random
delays; receipts and typing notices go only from the focused panel's
account; no action fans out to several accounts in the same instant.

- No `join_all` over every account's actor for a user action.
- Startup spawns each actor after its own delay. The delay is a
  decision, so `kyubi-core` computes it from a random seed the shell
  supplies (D15); the shell draws the seed and sleeps.
- Which account a receipt or typing notice may go from is likewise the
  core's answer, not a check in the view.
- A deliberate multi-account action adds per-account jitter and has a
  test.

## Testing async code

- `#[tokio::test]` for `kyubi-matrix` and `kyubi-net`, against
  matrix-sdk's mock server ([testing.md](testing.md)).
- **Never sleep on the wall clock.**
  `#[tokio::test(start_paused = true)]` starts the runtime with time
  paused; it "requires the `test-util` feature" (tokio-macros 1.54.1
  docs). Enable `test-util` in `[dev-dependencies]` only.
- **Measure with `tokio::time::Instant`** in tokio code, never
  `std::time::Instant`. Only tokio's clock follows `start_paused` and
  `time::advance` (tokio 1.54.1 `time/clock.rs`); a backoff or staleness
  check on std's clock ignores paused time, so its test passes without
  exercising the timing, or hangs. Wall-clock timestamps for display are
  `jiff::Timestamp`.
- GPUI's deterministic test dispatcher does not run tokio tasks; work
  that crosses `Tokio::spawn` escapes `run_until_parked`. View tests use
  the fake `AccountHandle` (the gpui skill).
- loom 0.7.3 only for a hand-written synchronization primitive, which
  kyubi does not plan; shuttle 0.9.10 for randomized scheduling.

## Silent failures

None of these raises anything:

- An unawaited future does nothing. `let_underscore_future` catches only
  the `let _ =` form.
- `let _ = tx.send(x);` hides a closed receiver. Handle the error
  (`let_underscore_must_use`).
- An actor loop that ends when its command channel closes looks like
  success. Log why each actor exits.
- With `biased;`, `select!` polls branches top to bottom, so a branch
  that is always ready starves the ones below it. The default picks a
  random first branch for fairness (tokio 1.54.1 `select!` docs). Add
  `biased;` only when the order matters, and then put the always-ready
  branch last.
- `spawn_blocking` work keeps running after its caller is cancelled.
- `tokio::time::interval` completes its first tick at once and defaults
  to `MissedTickBehavior::Burst`, so after a stall (a suspended laptop,
  a paused actor) it fires a burst of catch-up ticks, in every account
  at the same instant (D11). Call
  `interval.set_missed_tick_behavior(MissedTickBehavior::Delay)` (or
  `Skip`) on every interval, and use
  `interval_at(start + period, period)` when the first tick must wait
  (tokio 1.54.1 `time/interval.rs`).
- A `tokio::process::Child` keeps running after its handle is dropped
  unless `kill_on_drop(true)` is set (tokio 1.54.1 `process/mod.rs`).
  Spawn `kyubi-tor` with `tokio::process::Command` and
  `.kill_on_drop(true)`, alongside its stdin-EOF shutdown; never
  `std::process::Command` in async code.
- A task panic surfaces only as a `JoinError` on a handle somebody must
  be holding.
