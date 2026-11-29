# Async: tokio practice

The tokio side of async Rust: the runtime, actors, cancellation,
`select!`, locks, blocking work, timers and tests. Code that runs on
GPUI's executor (`cx.spawn`, storing `Task`s, draining streams into
views) is in the gpui skill; matrix-sdk's own services are in the
matrix-sdk skill.

Versions: tokio 1.54.1, tokio-util 0.7.20, checked 2026-11-28. Sources:
tokio's docs and source at 1.54.1
(<https://docs.rs/tokio/1.54.1/tokio/>,
<https://github.com/tokio-rs/tokio/tree/tokio-1.54.1>), Alice Ryhl's
"Actors with Tokio" (<https://ryhl.io/blog/actors-with-tokio/>) and
"Async: what is blocking?"
(<https://ryhl.io/blog/async-what-is-blocking/>). Re-check a version
against `Cargo.lock` before relying on it. Code sketches are unchecked.

## Contents

- [The runtime](#the-runtime)
- [A second executor](#a-second-executor)
- [Actors and sans-IO steps](#actors-and-sans-io-steps)
- [Structured concurrency and cancellation](#structured-concurrency-and-cancellation)
- [select! and cancel safety](#select-and-cancel-safety)
- [Locks](#locks)
- [Blocking work](#blocking-work)
- [Timing and fan-out](#timing-and-fan-out)
- [Testing async code](#testing-async-code)
- [Silent failures](#silent-failures)

## The runtime

- One multi-thread runtime per process, built by the binary at startup
  (`Builder::new_multi_thread().enable_all()`), unless the project says
  otherwise.
- Library crates never build a runtime and never call `block_on`. They
  are called from inside the runtime or take a `tokio::runtime::Handle`.
- Drop the `Runtime` in `main` after the event loop returns, or call
  `shutdown_timeout` there. Dropping it inside async code panics.
- tokio 1.54 needs MSRV 1.85. `LocalRuntime` exists for `!Send` work.
- A helper process (a sidecar, a proxy) has its own runtime in its own
  process.

## A second executor

A future that uses tokio's I/O or timers (reqwest, tokio sockets,
`tokio::time`, every matrix-sdk call) must run on the tokio runtime.
Awaited directly on another executor (GPUI's, `futures::executor`,
smol's) it panics with
`there is no reactor running, must be called from the context of a Tokio 1.x runtime`.
It compiles, so only a run finds it.

- Spawn the work on the runtime through its `Handle` and send the result
  back over a channel, or use the bridge the other framework provides.
  With GPUI's `gpui_tokio` crate, hand it the existing runtime with
  `gpui_tokio::init_from_handle`; `gpui_tokio::init(cx)` builds a second
  runtime of its own (the gpui skill).
- tokio's `sync` primitives are the exception: "All synchronization
  primitives provided in this module are runtime agnostic", except
  methods ending in `_timeout` (`tokio/src/sync/mod.rs` at 1.54.1), so a
  UI thread may await `mpsc::Receiver::recv`.
- Put the boundary behind a trait the project owns (an account or
  service handle that sends commands and hands back streams), so UI
  tests can substitute a fake, and convert library items into the
  project's own types on the tokio side.

## Actors and sans-IO steps

One task owns each stateful resource (a connection, an account, a client
and its streams) and others reach it by message.

- **Commands in:** a bounded `tokio::sync::mpsc` channel. Bounded, so a
  stuck actor applies backpressure instead of growing a queue. An
  unbounded channel needs a comment proving its producer is bounded.
- **Replies:** a `oneshot::Sender` inside the command for
  request-response operations.
- **Streams out:** diffs and status values forwarded over channels,
  converted to the project's own types, rather than handing a library's
  streams to the UI. A subscription that carries a drop handle is
  released by dropping it.
- **State changes:** `watch` for latest-value status (connection state,
  progress), `broadcast` only for fan-out to several listeners.
- **No shared mutable state between actors.** Two actors share only the
  runtime. Code that must touch two actors' state does so through both
  actors, under whatever permission the project's policy grants.
- **Sans-IO.** The async code keeps every `.await`, task, timeout and
  I/O call, and nothing else. The logic between two awaits is a
  synchronous step function: the input that just arrived and the current
  state go in, the next state and the actions to perform come out, as in
  `rustls` and `quinn-proto`. A step that decides over plain data
  belongs in the project's pure or verified core if it has one; the rest
  is shell code tested without a network. Await ordering, cancellation
  and races stay in the async shell and get their own tests, including a
  drop test at each await where a task can be cancelled. A decision
  written inside an `async fn` is a review finding; so is a retry delay,
  sort order or "should this notify" check written inline in the actor
  loop when the project has a core.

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
  orphaned task outlives its owner and leaks state between owners.
- **Shut down with `CancellationToken`:** one per owner, derived with
  `child_token` from an application token; `run_until_cancelled` and
  `drop_guard` exist on tokio-util 0.7.20.
- **Supervise.** The code that starts an actor holds its handle, and
  logs and surfaces its exit, panic included. An actor that dies
  silently looks to the user like a connection with nothing new.
- **Span context does not follow `tokio::spawn`.** Pass it:
  `tokio::spawn(fut.in_current_span())` ([logging.md](logging.md)).
- A future is cancelled by being dropped at an `.await`. Code between
  two awaits always completes, so keep invariants restored at each await
  point.
- **Deadlines.** Every network or IPC await has a
  `tokio::time::timeout`, unless the library owns the timeout (inferred
  rule). A library that owns retries (matrix-sdk's send queue owns
  retries and local echo) is never wrapped in a second retry loop.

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
| Password hashing and key stretching (Argon2id) | `spawn_blocking`; it is deliberately slow |
| CPU batches (indexing, a large schema validation) | A UI framework's background executor, or `rayon` off the async workers |
| Anything on a UI main thread | Nothing that waits: no file I/O, no lock a tokio task holds, no `Handle::block_on` |

`std::thread::sleep`, `futures::executor::block_on`, `Handle::block_on`
and `task::block_in_place` belong in `disallowed-methods`
([lints.md](lints.md#clippytoml)). Box futures larger than
`future-size-threshold` (16384 bytes; `large_futures`, pedantic):
matrix-sdk futures are large.

## Timing and fan-out

- `tokio::time::interval` completes its first tick at once and defaults
  to `MissedTickBehavior::Burst`, so after a stall (a suspended laptop,
  a paused actor) it fires a burst of catch-up ticks, in every actor at
  the same instant. Call
  `interval.set_missed_tick_behavior(MissedTickBehavior::Delay)` (or
  `Skip`) on every interval, and use
  `interval_at(start + period, period)` when the first tick must wait
  (tokio 1.54.1 `time/interval.rs`).
- In a privacy-sensitive application with several identities (accounts,
  profiles) on one machine, actions that fire for all of them in the
  same instant let colluding servers link them, even over separate Tor
  circuits. Do not `join_all` over every identity for a user action;
  start each after an independent random delay; add per-identity jitter
  to a deliberate multi-identity action, and test it. If the project has
  a core, the delay is a decision computed there from a seed the shell
  supplies.

## Testing async code

- `#[tokio::test]` for code that runs on the runtime, against a mock
  server for network code ([testing.md](testing.md)).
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
  that crosses into tokio escapes `run_until_parked`. UI tests use a
  fake behind the project's handle trait (the gpui skill).
- loom 0.7.3 only for a hand-written synchronization primitive; shuttle
  0.9.10 for randomized scheduling.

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
- An interval's burst of catch-up ticks after a stall
  ([above](#timing-and-fan-out)).
- A `tokio::process::Child` keeps running after its handle is dropped
  unless `kill_on_drop(true)` is set (tokio 1.54.1 `process/mod.rs`).
  Spawn a helper process with `tokio::process::Command` and
  `.kill_on_drop(true)`, alongside a graceful shutdown such as stdin
  EOF; never `std::process::Command` in async code.
- A task panic surfaces only as a `JoinError` on a handle somebody must
  be holding.
