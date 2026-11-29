# Async work and the tokio bridge

GPUI's executors, Zed's `gpui_tokio` bridge, channels to a backend
actor, and applying `VectorDiff` batches to views. Read in `gpui-pre`
0.3.14 and in `crates/gpui_tokio/src/gpui_tokio.rs` at Zed commit
`f126950` on 2026-11-28. Snippets are adapted from the cited files and
are unchecked against a compiler.

## Contents

- [Three places code runs](#three-places-code-runs)
- [GPUI tasks](#gpui-tasks)
- [The gpui_tokio bridge](#the-gpui_tokio-bridge)
- [Talking to a backend actor](#talking-to-a-backend-actor)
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
        decode["image decode,<br/>validation, indexing"]
    end
    subgraph tokio["tokio multi-thread runtime"]
        actor["backend actor<br/>SDK client, network"]
    end
    view -- "handle command<br/>(channel send, no await on tokio)" --> actor
    actor -- "Vec&lt;VectorDiff&lt;Row&gt;&gt;,<br/>status values" --> drain
    drain -- "this.update: splice, cx.notify()" --> view
    view -- "cx.background_spawn" --> decode
    decode -- "Task result awaited in cx.spawn" --> view
```

- **Main thread.** Rendering, input, focus and every view's state. Views
  never block, and never `.await` a tokio-only future.
- **GPUI background executor.** CPU work with `Send` futures.
- **tokio.** One multi-thread runtime that the app creates and hands to
  `gpui_tokio::init_from_handle`. It hosts the backend actors and any
  tokio-based SDK (reqwest, an HTTP or Matrix SDK, arti).

## GPUI tasks

| Call | Runs on | Closure gets | Source |
|---|---|---|---|
| `cx.spawn(async move \|this, cx\| …)` | main thread | `WeakEntity<T>`, `&mut AsyncApp` | `src/app/context.rs` |
| `cx.spawn_in(window, async move \|this, cx\| …)` | main thread | `WeakEntity<T>`, `&mut AsyncWindowContext` | `src/app/context.rs` |
| `cx.background_spawn(fut)` | thread pool; `fut: Send + 'static` | nothing | `src/app/context.rs`, `src/executor.rs` |
| `cx.background_executor().timer(d)` | timer task | nothing | `src/executor.rs` |

All return `Task<R>`. The background executor also has
`spawn_with_priority` and `scoped`.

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

GPUI's executors are not tokio, and tokio-based crates (reqwest, tokio
IO, matrix-sdk, which needs tokio's `rt`/`rt-multi-thread` on native
targets) need a tokio runtime. The bridge is Zed's Apache-2.0
`gpui_tokio` crate, about 100 lines
(<https://github.com/zed-industries/zed/blob/main/crates/gpui_tokio/src/gpui_tokio.rs>).
It is published neither on crates.io nor in the `gpui-pre` family, so
projects on `gpui-pre` vendor it with its licence notice. Take it from
Zed at the commit the GPUI pin snapshots, not from another app that also
vendored it (some are GPL), so the origin record (crate, commit, path)
names the real source.

At `f126950` it provides:

| Item | Behaviour |
|---|---|
| `init(cx)` | builds its own 2-worker multi-thread runtime and stores it as a `Global` |
| `init_from_handle(cx, Handle)` | stores a handle to a runtime the caller owns; prefer this when the app also uses tokio outside GPUI |
| `Tokio::spawn(cx, fut) -> Task<Result<R, JoinError>>` | spawns `fut` on tokio; dropping the returned GPUI task aborts the tokio task |
| `Tokio::spawn_result(cx, fut) -> Task<anyhow::Result<R>>` | the same for futures returning `anyhow::Result` |
| `Tokio::handle(cx)` | the runtime handle |

Its manifest depends on `gpui`, `gpui_util` (for `defer`), `anyhow` and
`tokio` with `rt-multi-thread`. On `gpui-pre` those are the `gpui`
alias,
`gpui_util = { package = "gpui-pre-util", version = "=<the gpui-pre pin>" }`,
and the workspace's tokio. `Tokio::spawn` awaits the tokio `JoinHandle`
on GPUI's background executor, so its result can be awaited inside
`cx.spawn`.

Use it for one-off tokio work started by the UI. Long-lived work (sync
loops, connections) belongs in a backend actor, reached through
channels.

## Talking to a backend actor

When views reach the backend only through a handle (SKILL.md, pattern
5), the handle's shape below is **illustrative**.

- **Commands** go out with a non-blocking channel send. A view never
  awaits a tokio future to send one.
- **Streams** come back as channel receivers that do not need tokio to
  be polled, so the drain loop runs on GPUI's foreground executor and,
  in tests, under the deterministic dispatcher. `futures::channel::mpsc`
  satisfies this; so does `async-channel`.
- **One drain task per stream**, stored on the view. Dropping the view
  drops the task, which drops the receiver, which tells the actor to
  stop sending.

```rust
// Illustrative backend handle; GPUI parts adapted from src/app/context.rs.
// Unchecked against a compiler.
fn open(&mut self, cx: &mut Context<Self>) {
    let mut rx = self.backend.open_feed(self.context.clone()); // handle method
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

`eyeball-im`'s `VectorDiff` (used by matrix-sdk-ui's timeline, among
others) maps directly onto `gpui::ListState` calls. Have the actor
convert SDK items into the app's own row type and forward
`Vec<VectorDiff<Row>>`; SDK item types often have private constructors
(matrix-sdk-ui's `TimelineItem::new` is `pub(crate)`), which makes them
hard to build in tests. The view applies each diff to its row mirror and
its `ListState` together. The variants are those of `eyeball-im` 0.9.1,
the version matrix-sdk 0.20.0 uses (checked 2026-11-28):

| `VectorDiff` | `ListState` call (`len` = item count before the diff) |
|---|---|
| `Append { values }` | `splice(len..len, values.len())` |
| `PushBack { value }` | `splice(len..len, 1)` |
| `PushFront { value }` | `splice(0..0, 1)` |
| `Insert { index, value }` | `splice(index..index, 1)` |
| `Set { index, value }` | `splice_focusable(index..index + 1, [handle])`, keeping the row's focus handle |
| `Remove { index }` | `splice(index..index + 1, 0)` |
| `PopBack` / `PopFront` | `splice(len - 1..len, 0)` / `splice(0..1, 0)` |
| `Truncate { length }` | `splice(length..len, 0)` |
| `Clear` | `reset(0)` |
| `Reset { values }` | `reset(values.len())`, then re-select by stable ID |

If the project keeps decision logic out of views, the mapping,
re-resolving the selected stable ID, and selection moves are plain
functions over row IDs and kinds; the view converts each diff's shape,
asks which `ListState` call to make, and makes it:

```rust
// Illustrative: the decision function and the plain-data types are the project's.
// ListState calls from gpui-pre src/elements/list.rs. Unchecked against a compiler.
fn apply_diff(&mut self, diff: VectorDiff<Row>) {
    // Convert: variant, indices and lengths, plus row IDs and kinds.
    let shape = diff_shape(&diff, self.rows.len());
    // Decide.
    let call = list_mapping::list_call(&shape);
    // Carry out: update the mirror, then make the call that was returned.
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

After the batch, re-resolve the selected stable ID to its new index.
Rows that carry a focus handle must always be spliced with
`splice_focusable`, so that a focused row keeps rendering when it
scrolls off screen and a `Set` (an edit, a late decryption, a reaction)
does not drop focus. Inserted rows have no handle yet, so a plain
`splice` fits them.

## Background work and timers

- Decode images, validate large files and build search indexes with
  `cx.background_spawn(async move { … })`, then await the task in a
  `cx.spawn` to bring the result to the view.
- Delays (a which-key show delay, coalescing announcements) are
  `cx.background_executor().timer(Duration)` awaited in a stored task.
  Waiting is async control flow and stays in the view layer; what
  happens when the timer fires is a decision taken with the elapsed time
  as input. Under `#[gpui::test]` these advance with
  `cx.executor().advance_clock(d)`.
