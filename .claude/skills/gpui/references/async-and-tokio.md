# Async work and the tokio bridge

GPUI's executors, the vendored `gpui_tokio` bridge, account-actor
channels, and applying `VectorDiff` batches to views. Read in `gpui-pre`
0.3.14 and in `crates/gpui_tokio/src/gpui_tokio.rs` at Zed commit
`f126950`. Snippets are adapted from the cited files and are unchecked
against a compiler. The thread model is decided in
[architecture.md](../../../../docs/architecture.md#runtimes-and-threads).

## Contents

- [Three places code runs](#three-places-code-runs)
- [GPUI tasks](#gpui-tasks)
- [The gpui_tokio bridge](#the-gpui_tokio-bridge)
- [Talking to an account actor](#talking-to-an-account-actor)
- [Applying VectorDiff batches](#applying-vectordiff-batches)
- [Background work and timers](#background-work-and-timers)

## Three places code runs

```mermaid
flowchart LR
    subgraph main["main thread (GPUI foreground)"]
        view["view entity<br/>render, actions, focus"]
        drain["cx.spawn loop<br/>drains one stream"]
    end
    subgraph bg["GPUI background executor"]
        decode["image decode,<br/>schema validation"]
    end
    subgraph tokio["tokio multi-thread runtime"]
        actor["account actor<br/>matrix_sdk::Client"]
    end
    view -- "AccountHandle command<br/>(channel send, no await on tokio)" --> actor
    actor -- "Vec&lt;VectorDiff&lt;TimelineRow&gt;&gt;,<br/>status values" --> drain
    drain -- "this.update: splice, cx.notify()" --> view
    view -- "cx.background_spawn" --> decode
    decode -- "Task result awaited in cx.spawn" --> view
```

- **Main thread.** Rendering, input, focus and every view's state. Views
  never block, and never `.await` a tokio-only future.
- **GPUI background executor.** CPU work with `Send` futures.
- **tokio.** One multi-thread runtime that `kyubi` creates and hands to
  `gpui_tokio::init_from_handle`. It hosts every account actor and all
  of matrix-sdk.

## GPUI tasks

| Call | Runs on | Closure gets | Source |
|---|---|---|---|
| `cx.spawn(async move \|this, cx\| …)` | main thread | `WeakEntity<T>`, `&mut AsyncApp` | `src/app/context.rs` |
| `cx.spawn_in(window, async move \|this, cx\| …)` | main thread | `WeakEntity<T>`, `&mut AsyncWindowContext` | `src/app/context.rs` |
| `cx.background_spawn(fut)` | thread pool; `fut: Send + 'static` | nothing | `src/app/context.rs`, `src/executor.rs` |
| `cx.background_executor().timer(d)` | timer task | nothing | `src/executor.rs` |

All return `Task<R>`.

- The closure form is `async move |this, cx| { … }`; the bound is
  `AsyncFnOnce(WeakEntity<T>, &mut AsyncApp) -> R`. The older
  `|this, cx| async move { … }` shape cannot return a future that
  borrows the `&mut AsyncApp` argument.
- **Dropping a `Task` cancels it.** Keep it in a field
  (`_drain: Task<()>`), or call `.detach()`. A `Task<Result<_, E>>` also
  has `.detach_and_log_err(cx)` (trait `TaskExt`, takes `&App`)
  (`src/executor.rs`). Replacing a stored task cancels the old one,
  which is how a panel stops its previous stream when its context
  reloads.
- Entity access across an await is fallible:
  `this.update(cx, |view, cx| …)` returns `Result`, `Err` once the view
  is released. In `spawn_in`, `this.update_in(cx, |view, window, cx| …)`
  also gives the window (`src/app/entity_map.rs`).

```rust
// Adapted from gpui-pre/examples/testing.rs (Counter::load). Unchecked against a compiler.
self._load = cx.spawn(async move |this, cx| {
    let rows = decode_task.await;              // a Task from background_spawn
    this.update(cx, |view, cx| {
        view.rows = rows;
        cx.notify();
    })
    .ok();
});
```

## The gpui_tokio bridge

GPUI's executors are not tokio, and matrix-sdk 0.20 needs a tokio
runtime ([research/gpui.md](../../../../docs/research/gpui.md) §8). The
bridge is Zed's Apache-2.0 `gpui_tokio` crate, about 100 lines,
published neither on crates.io nor in the `gpui-pre` family. Kyubi
vendors it as `crates/gpui_tokio` with its licence notice (crate map in
[architecture.md](../../../../docs/architecture.md#crate-map)). Take it
from Zed at the pinned commit, not from another client that also
vendored it, so the origin record (crate, commit, path; D21) names the
real source.

At `f126950` it provides:

| Item | Behaviour |
|---|---|
| `init(cx)` | builds its own 2-worker runtime and stores it as a `Global`; kyubi does not use this |
| `init_from_handle(cx, Handle)` | stores a handle to a runtime the caller owns; kyubi uses this |
| `Tokio::spawn(cx, fut) -> Task<Result<R, JoinError>>` | spawns `fut` on tokio; dropping the returned GPUI task aborts the tokio task |
| `Tokio::spawn_result(cx, fut) -> Task<anyhow::Result<R>>` | the same for futures returning `anyhow::Result` |
| `Tokio::handle(cx)` | the runtime handle |

Its manifest depends on `gpui`, `gpui_util` (for `defer`), `anyhow` and
`tokio` with `rt-multi-thread`. In kyubi's workspace those are the
`gpui` alias,
`gpui_util = { package = "gpui-pre-util", version = "=<the gpui-pre pin>" }`,
and the workspace's tokio. `Tokio::spawn` awaits the tokio `JoinHandle`
on GPUI's background executor, so its result can be awaited inside
`cx.spawn`.

Use it for one-off tokio work started by the UI. Long-lived account work
belongs in the account actor, reached through channels.

## Talking to an account actor

Views see accounts only through `AccountHandle` (architecture.md). Its
methods are not defined yet; the shape below is **illustrative**.

- **Commands** go out with a non-blocking channel send. A view never
  awaits a tokio future to send one.
- **Streams** come back as channel receivers that do not need tokio to
  be polled, so the drain loop runs on GPUI's foreground executor and,
  in tests, under the deterministic dispatcher. `futures::channel::mpsc`
  satisfies this.
- **One drain task per stream**, stored on the view. Dropping the view
  drops the task, which drops the receiver, which tells the actor to
  stop sending.

```rust
// Illustrative AccountHandle use; GPUI parts adapted from src/app/context.rs.
// Unchecked against a compiler.
fn open(&mut self, cx: &mut Context<Self>) {
    let mut rx = self.account.open_timeline(self.context.room.clone()); // AccountHandle
    self._drain = cx.spawn(async move |this, cx| {
        while let Some(batch) = futures::StreamExt::next(&mut rx).await {
            let alive = this
                .update(cx, |view, cx| {
                    view.apply_batch(batch);
                    cx.notify();
                })
                .is_ok();
            if !alive {
                break;
            }
        }
    });
}
```

`cx.notify()` once per batch, not per diff.

## Applying VectorDiff batches

The account actor converts matrix-sdk-ui's `TimelineItem`s into kyubi's
`TimelineRow`s and forwards `Vec<VectorDiff<TimelineRow>>`
([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#what-the-timeline-stream-carries),
proposed). The view applies each diff to its row mirror and its
`gpui::ListState` together. The mapping table is in
[ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#applying-vectordiffs).
The mapping, the re-resolution of the selected stable ID and selection
moves are `kyubi-core` functions over row IDs and kinds (D15). The view
converts each diff's shape to plain data, asks the core which
`ListState` call to make, and makes it:

```rust
// Illustrative: the kyubi-core function and the plain-data types are not designed yet.
// ListState calls from gpui-pre src/elements/list.rs. Unchecked against a compiler.
fn apply_diff(&mut self, diff: VectorDiff<TimelineRow>) {
    // Convert: variant, indices and lengths, plus row IDs and kinds.
    let shape = diff_shape(&diff, self.rows.len());            // kyubi-ui conversion
    // Decide.
    let call = kyubi_core::timeline::list_call(&shape);
    // Carry out: update the mirror, then make the call the core returned.
    self.update_mirror(diff);                                   // on Set, keeps the row's focus handle
    match call {
        ListCall::Splice { start, end, count } => self.list.splice(start..end, count),
        ListCall::SpliceKeepingFocus { index } => {
            let handle = self.rows[index].focus_handle.clone(); // Option<FocusHandle>
            self.list.splice_focusable(index..index + 1, [handle]);
        }
        ListCall::Reset { count } => self.list.reset(count),
    }
}
```

After the batch, pass the row IDs and the selected stable ID to the core
and take the selection index it returns. Rows that carry a focus handle
must always be spliced with `splice_focusable` so that a focused row
keeps rendering when it scrolls off screen. Inserted rows have no handle
yet, so the core answers `Splice` for them.

## Background work and timers

- Decode images, validate large settings files and build search indexes
  with `cx.background_spawn(async move { … })`, then await the task in a
  `cx.spawn` to bring the result to the view.
- Delays (which-key's show delay, coalescing announcements) are
  `cx.background_executor().timer(Duration)` awaited in a stored task.
  Waiting is async control flow and stays in `kyubi-ui`; what happens
  when the timer fires (show the overlay, announce which text) is asked
  of `kyubi-core` with the elapsed time as input (D15). Under
  `#[gpui::test]` these advance with `cx.executor().advance_clock(d)`.
