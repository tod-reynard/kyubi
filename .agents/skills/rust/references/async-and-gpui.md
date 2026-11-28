# Async code, tokio and the GPUI bridge

Kyubi has two executors. GPUI runs the main thread and its own
background pool; tokio runs every account actor, matrix-sdk, the Tor
supervisor and file watching
([architecture.md, runtimes and threads](../../../../docs/architecture.md#runtimes-and-threads),
**decided**). Most async defects in kyubi are a future running on the
wrong one. The patterns below are **proposed** unless they restate the
architecture; code sketches are unchecked.

Views, focus, lists and actions in depth: the `gpui` skill. matrix-sdk
services in depth: the `matrix-sdk` skill.

## Contents

- [Who owns the runtime](#who-owns-the-runtime)
- [The vendored gpui_tokio](#the-vendored-gpui_tokio)
- [Crossing from GPUI to tokio](#crossing-from-gpui-to-tokio)
- [Account actors and channels](#account-actors-and-channels)
- [Applying VectorDiff streams](#applying-vectordiff-streams)
- [Cancellation](#cancellation)
- [Blocking calls](#blocking-calls)
- [Timing between accounts](#timing-between-accounts)
- [Testing async code](#testing-async-code)
- [Silent failures](#silent-failures)

## Who owns the runtime

The `kyubi` binary builds one multi-thread runtime at startup and hands
its handle to `gpui_tokio::init_from_handle(cx, handle)`.

```rust
// Unchecked sketch, in the kyubi binary.
let runtime = tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .thread_name("kyubi-tokio")
    .build()?;
let handle = runtime.handle().clone();
// ... GPUI application start ...
gpui_tokio::init_from_handle(cx, handle);
// `runtime` stays owned by main for the life of the process.
```

- Never call `gpui_tokio::init(cx)`. It builds a second, two-worker
  runtime and stores it in a GPUI global (Zed `main`, read 2026-11-28).
- Never drop the `Runtime` from inside async code. tokio panics with
  `Cannot drop a runtime in a context where blocking is not allowed`
  (tokio 1.54.1 source). Drop it in `main` after GPUI returns, or call
  `shutdown_timeout` there.
- Library crates never build a runtime and never call `block_on`. They
  take a `tokio::runtime::Handle` or are called from inside the runtime.
- matrix-sdk needs tokio's `rt` and `rt-multi-thread` on native targets
  ([research/matrix-sdk.md](../../../../docs/research/matrix-sdk.md));
  arti in `kyubi-tor` runs on that binary's own runtime, in its own
  process (D5).

## The vendored gpui_tokio

`gpui_tokio` is about 100 lines of Apache-2.0 code, published neither on
crates.io nor in the `gpui-pre` family
([research/gpui.md](../../../../docs/research/gpui.md#8-async-executors-tokio-v)).
It is vendored into `crates/gpui_tokio` with its licence notice.

The copy comes from the Zed commit the pinned `gpui-pre` snapshot names
(`f126950` for 0.3.14), not from Zed `main`, and is re-copied with every
`gpui-pre` bump
([docs/dependencies.md, gpui\_tokio](../../../../docs/dependencies.md#gpui_tokio-vendored)).
Upstream depends on `anyhow`, `gpui`, `gpui_util` and tokio; kyubi maps
`gpui_util` to `gpui-pre-util =0.3.14`. The file imports
`gpui_util::defer` (read at Zed `main` on 2026-11-28); confirm the name
in the locked `gpui-pre-util` source when vendoring. Do not change the
behaviour: that drop guard is what aborts the tokio task when the GPUI
task drops. The file has no `unsafe`, so the crate forbids it.

## Crossing from GPUI to tokio

```rust
// Unchecked sketch, inside a view.
let fut = account.paginate_backwards(20); // a tokio-bound future
self.pagination = Some(cx.spawn(async move |this, cx| {
    // Result<PaginationOutcome, JoinError>
    let result = gpui_tokio::Tokio::spawn(cx, fut).await;
    this.update(cx, |view, cx| {
        view.apply_pagination(result, cx);
        cx.notify();
    })
    .ok();
}));
```

- `Tokio::spawn(cx, fut) -> Task<Result<R, JoinError>>` runs `fut` on
  the tokio runtime and awaits the result on GPUI's side. The future
  must be `Send + 'static`.
- Anything that touches reqwest, tokio I/O, tokio timers or a matrix-sdk
  method goes through `Tokio::spawn`. Awaiting it directly in `cx.spawn`
  can fail at runtime: tokio-backed I/O and timers panic with
  `there is no reactor running, must be called from the context of a Tokio 1.x runtime`
  (the message in tokio 1.54.1, `util/error.rs`). Which matrix-sdk calls
  hit that path has not been mapped; treat every one as tokio-bound.
- `tokio::sync` primitives are the exception: the tokio docs state that
  all of them are runtime-agnostic, except methods ending in `_timeout`.
  A `tokio::sync::mpsc::Receiver::recv()` can be awaited inside
  `cx.spawn`.
- Prefer the architecture's shape over ad-hoc `Tokio::spawn` calls:
  views talk to accounts only through the `AccountHandle` trait, which
  sends commands to the actor and hands back streams. Then a view test
  can swap in a fake ([testing.md](testing.md)).

## Account actors and channels

One actor task per local account owns its `matrix_sdk::Client`,
`SyncService`, `RoomListService` and open `Timeline`s (glossary,
*account actor*).

- **Commands in:** a bounded `tokio::sync::mpsc` channel from the UI.
  Bounded, so a stuck actor applies back-pressure instead of growing a
  queue without limit; the sender awaits `send` or reports `try_send`
  failure to the user.
- **Replies:** a `tokio::sync::oneshot` inside the command for
  request-response operations.
- **Streams out:** room-list and timeline diffs, sync and network
  status. Forward them over channels rather than handing matrix-sdk
  streams to the UI, because some SDK streams hold handles tied to the
  SDK's tasks. The timeline stream from `Timeline::subscribe` carries a
  drop handle (`TimelineWithDropHandle`, matrix-sdk-ui 0.20.0); dropping
  it is how a closed panel releases the subscription.
- **No shared mutable state between actors.** Two accounts share nothing
  but the runtime, and the key-share executor reads both stores only
  under a grant from the verified policy (D12).
- **Supervision:** the code that starts an actor holds its `JoinHandle`
  and logs and surfaces its exit, panic included. An actor that dies
  silently looks to the user like an account with no new messages.

## Applying VectorDiff streams

`Timeline::subscribe()` returns the current items and a stream of
`Vec<VectorDiff<Arc<TimelineItem>>>` batches (matrix-sdk-ui 0.20.0).
eyeball-im 0.9.1's `VectorDiff` has eleven variants: `Append`, `Clear`,
`PushFront`, `PushBack`, `PopFront`, `PopBack`, `Insert`, `Set`,
`Remove`, `Truncate`, `Reset`.

- Apply a batch in order, to the model and to the GPUI `ListState` in
  step, then call `cx.notify()` once per batch, not once per diff.
- Map each variant to `ListState::splice(old_range, new_count)`:
  `Set { index, .. }` is `splice(index..index + 1, 1)`, `Reset` is a
  full `reset`, `Truncate { length }` removes `length..len`, and so on.
  Write the mapping once, in one function, with a property test that the
  model and the list's count never diverge.
- Use `splice_focusable` for rows that may hold focus, so the focused
  row stays rendered after it scrolls away
  ([research/gpui.md](../../../../docs/research/gpui.md#7-virtualized-lists-for-timelines-v)).
- Match exhaustively. A `_ => {}` arm drops a diff variant and the list
  drifts from the model without an error.
- Convert SDK items into kyubi's own row type on the tokio side, so the
  GPUI side never calls into matrix-sdk. `VectorDiff::map` exists for
  this.

## Cancellation

- **GPUI:** dropping a `Task` cancels it. Store each task in the view
  field that owns its purpose (`self.pagination: Option<Task<()>>`).
  Replacing the field cancels the previous request, and closing the view
  cancels all of them. `.detach()` only for work that must outlive the
  view, and say why.
- **Across the bridge:** `Tokio::spawn` aborts the tokio task when the
  GPUI task drops. The tokio future stops at its next `.await`; code
  between two awaits always completes.
- **Inside tokio:** a future is cancelled by being dropped at an
  `.await`. In `tokio::select!`, every branch that loses is dropped. Use
  only cancel-safe operations in a looping `select!`
  (`mpsc::Receiver::recv` is; a half-finished read into a local buffer
  is not), or pin the future outside the loop.
- **Sends:** a message send goes through matrix-sdk's send queue, which
  owns retries and local echo. Do not wrap it in kyubi's own retry loop.

## Blocking calls

Neither executor tolerates blocking.

| Work | Where it runs |
|---|---|
| OS keyring reads and writes (`keyring-core` and the platform stores) | `tokio::task::spawn_blocking` inside the actor, or GPUI's background executor before the actor starts |
| Image decoding, search indexing, schema validation of a large file | GPUI's background executor (architecture) |
| Settings file writes | The settings store's own path, atomic write, off the main thread |
| Argon2id passphrase stretching (D14) | `spawn_blocking`; it is deliberately slow |
| Anything on the GPUI main thread | Nothing that waits: no file I/O, no lock that a tokio task holds |

- A `std::sync::Mutex` guard held across `.await` is denied by
  `await_holding_lock`. Restructure so the guard drops before the await,
  or use `tokio::sync::Mutex` when the critical section must await.
- Never call `Handle::block_on` from a GPUI callback: it blocks the main
  thread until the tokio work finishes, and the window stops repainting.

## Timing between accounts

D11 (**proposed**): accounts start syncing after independent random
delays, receipts and typing notices go only from the focused panel's
account, and no action fans out to several accounts in the same instant.
In code, that means:

- no `join_all` over every account's actor for a user action;
- startup spawns each actor after its own delay. The delay is a
  decision, so `kyubi-core` computes it from a random seed the shell
  supplies (D15); the shell only draws the seed and sleeps;
- which account a receipt or typing notice may go from is likewise the
  core's answer, not a check in the view;
- any deliberate multi-account action adds per-account jitter, and has a
  test.

## Testing async code

- GPUI's deterministic test dispatcher does not run tokio tasks. Work
  that crosses `Tokio::spawn` escapes `run_until_parked`. View tests
  therefore use a fake `AccountHandle` with scripted streams
  ([ui-and-keyboard.md, testing](../../../../docs/ui-and-keyboard.md#testing)).
- `kyubi-matrix` and `kyubi-net` are tested under `#[tokio::test]`,
  against matrix-sdk's mock server ([testing.md](testing.md)).
- GPUI timers are tested by advancing the deterministic clock
  (`BackgroundExecutor::advance_clock`), tokio timers with
  `tokio::time::pause` in a current-thread test. Never sleep to sequence
  a test.

## Silent failures

None of these raises anything:

- A `Task` assigned to `_` or not stored is dropped at once and
  cancelled. The request it started never completes.
  `let _ = cx.spawn(..)` is the common form.
- An unawaited future does nothing; `let_underscore_future` catches the
  `let _ =` form, not every form.
- An actor loop that ends when its command channel closes looks like
  success. Log why each actor exits.
- A `select!` branch whose future completes immediately starves the
  others.
- `this.update(cx, ..)` failing because the view closed is normal;
  swallowing every error from the same closure with `.ok()` also hides
  real ones. Separate the two.
