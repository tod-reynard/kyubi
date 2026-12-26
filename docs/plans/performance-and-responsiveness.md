# Plan: performance, scale, CI benchmarks and responsive input

Status: **proposed** (researched 2026-12-09). No code depends on this
plan yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

## Problem and goals

Kyubi aims to stay fast on ordinary consumer hardware even when signed
into several accounts holding **thousands of rooms**,
**millions of users** across large public Matrix rooms, and
**hundreds of events per second**. Rust, Tokio and GPUI remove GC pauses
and DOM overhead, but they do **not** grant scale for free: quadratic
sorting, full SQLite reloads, unbounded cross-thread queues, and
per-event root redraws will still drop frames and freeze input.

Goals:

1. Eliminate real scale bottlenecks already visible in Kyubi's codebase
   before they lock into assumptions.
2. Define explicit memory, algorithmic and frame-time budgets for
   thousands of rooms, millions of users and bursts of hundreds of
   events per second.
3. Establish a clean **blocking vs non-blocking** rule so the UI never
   freezes waiting on I/O, yet fast keyboard sequences still
   **compose predictably (DWIM)** under heavy load.
4. Run deterministic automated **benchmarks in CI** alongside local
   wall-clock and allocation benchmarks so regressions are caught early.

## Concrete bottlenecks already in the codebase (inspected 2026-12-09)

1. *Fixed on 2026-12-25 (bug B1030).* **`O(N^2)` allocating sort in
   `kyubi-core::members::member_order`
   (`crates/kyubi-core/src/members.rs:250-355`):** `member_order` calls
   `placed()` inside a loop over all members, and each call allocates a
   fresh `Vec<usize>` and copies every previously placed index. On a
   100,000-member room, one sort performs ~5 billion copies and 100,000
   allocations on the UI thread.
2. *Eased on 2026-12-25 (bug B1030): changes are gathered before the
   list is read again, and a long list is put in order beside the
   window's thread. The whole list is still read and sent.* **Full
   member-list SQLite reload on every membership event
   (`crates/kyubi-matrix/src/account/members.rs:24-27,459-465`):** every
   incoming `m.room.member` or power-levels event triggers
   `sdk_room.members_no_sync(...)`, converts the full list, sends the
   entire `Vec<Member>` to `kyubi-ui`, which case-folds every display
   name and re-runs `member_order` on the GPUI main thread. In an active
   public room receiving several joins/leaves per second, this pins CPU
   and stalls rendering.
3. **`O(N^2)` selection loop in `kyubi-core::keys::rank`
   (`crates/kyubi-core/src/keys.rs:982-1065`):** ranks matched Quick
   Switcher / palette entries by repeated linear scans over `matched` on
   each keystroke. Across 5,000 rooms, typing into the switcher becomes
   sluggish.
4. **One `Workspace::update` + `cx.notify()` per `AccountEvent`
   (`crates/kyubi-ui/src/workspace.rs:3499-3560`):** `drain_events`
   awaits `events.recv().await` one message at a time and calls
   `cx.notify()` on the root `Workspace` entity. At 200–500 events/sec
   across accounts, this triggers hundreds of root workspace redraws per
   second instead of one per display frame scoped to the changed panel.
5. **Unbounded actor channels
   (`crates/kyubi-matrix/src/account/actor.rs:973-1186`):**
   `mpsc::unbounded_channel()` connects SDK streams, actors and
   `kyubi-ui`. If UI frames fall behind a sync burst or historical
   backfill, memory grows without bound and stale intermediate diffs
   keep queueing.
6. **Room-list views send every room
   (`crates/kyubi-matrix/src/account/actor.rs`, `WHOLE_LIST`):** the
   fixed page of 200 hid every room past it (bug B80 in
   [bug-ledger.md](../bug-ledger.md)), so since 2026-12-20 the views
   take a page no list fills. Scaling cleanly to 5,000+ rooms needs
   viewport-driven pagination and local indexed filtering that hide no
   room the navigator's tree, its tabs or the room picker need.

## Architecture for high scale

### 1. Data, Matrix SDK and SQLite layer (`kyubi-matrix`)

- **Sliding sync selective ranges (already chosen by D13):** keep
  `RoomListService` loading only visible/pinned/active ranges first,
  expanding ranges smoothly as the user scrolls or searches. Never fetch
  full state or member lists for unopened rooms.
- **Never hold millions of users in RAM:** keep `lazy_load_members` on
  for sync; load full membership only while a room's member view or
  mention autocomplete needs it, backed by SQLite prefix/FTS queries or
  chunked reads rather than copying 100k structs over channels.
- **Incremental debounced member updates:** when a room's member view is
  open, debounce membership bursts (e.g. 250–500 ms) and emit
  incremental `Insert` / `Update` / `Remove` deltas (keyed by `UserKey`)
  instead of re-reading `members_no_sync` and re-shipping the full table
  on every join/leave.
- **Actor-side diff coalescing and bounded channels:** replace unbounded
  `AccountEvent` channels with bounded queues (or latest-state mailboxes
  for unread counts, typing, sync state, and room-list diffs) that
  coalesce bursts per 8–16 ms window before sending to the UI. For
  example, 80 rapid events in one muted background room collapse into
  one room-row unread bump.
- **Off-UI worker pool for heavy work:** run Unicode case-folding,
  HTML/Markdown sanitization, member sorting, avatar decoding, blurhash,
  and attachment stripping on background tokio/blocking threads — never
  on the GPUI main thread.
- **SQLite contention discipline:** keep `matrix-sdk`'s encrypted SQLite
  stores in WAL mode (check `matrix-sdk-sqlite` defaults) with bounded
  write batching and zero synchronous SQLite reads on the GPUI thread.

### 2. Algorithmic fixes in `kyubi-core` (Verus-proved)

- **`kyubi-core::members::member_order`:** replace the `O(N^2)`
  allocating `placed` loop with an in-place / ping-pong
  **bottom-up merge sort** proved in Verus (`O(N log N)` time, one
  auxiliary buffer allocation, same `MB-1`..`MB-7` guarantees), plus an
  `O(log N)` binary-search single-member insert/update/remove helper for
  live deltas.
- **`kyubi-core::keys::rank`:** replace the `O(N^2)` selection loop with
  either verified `O(N log N)` merge sort or **top-K partial ranking**
  (for example `K = 100` visible switcher entries in `O(N log K)`,
  dropping the rest until the query narrows).
- **Room-tree and unread aggregation:** keep per-room and per-space
  unread counters updated incrementally (`O(depth)` up the space chain)
  instead of scanning all 5,000 rooms on each message.

### 3. GPUI rendering and memory discipline (`kyubi-ui`)

- **Entity-scoped notifications:** split hot state into child GPUI
  entities (`RoomTreeView`, `TimelineView`, `MembersView`, `StatusBar`)
  so an incoming message in room R notifies *only* room R's
  `TimelineView` and the room tree's single dirty row — never the root
  `Workspace`.
- **Frame-paced event drain:** in `drain_events`, await the first event,
  then drain ready events with `try_recv()` up to a strict per-frame
  time/count budget (for example 2 ms or 64 batches), apply them, and
  emit at most **one** `cx.notify()` per affected entity per frame.
- **Strict virtualization:**
  - `uniform_list` for every fixed-row-height list (room tree, member
    list, switcher, palette, thread list, task list, log viewer).
  - `ListState` for variable-height timelines (already built in
    `timeline_list.rs`), with a **bounded live window** (e.g. cap
    mounted timeline items around the viewport / tail to ~1,000–2,000
    rows, trimming old head items when following tail and re-hydrating
    on scroll-up).
- **Memoize per-row expensive data:** cache sanitized rich-text spans
  and decoded avatar `RenderImage`s keyed by
  `(event_id / mxc_hash, width_bucket)` behind bounded LRU caches (e.g.
  64–128 MiB decoded image budget) so GPUI never re-parses HTML/Markdown
  or re-decodes PNGs on scroll frames.

### 4. Target performance budgets (consumer laptop baseline)

| Metric | Target | Scenario |
|---|---|---|
| Input-to-paint (typing, `j`/`k`, focus switch) | p99 ≤ 16 ms (≤ 8 ms on 120 Hz) | While receiving 300 events/sec across 2,000 rooms |
| Quick switcher keystroke filter & rank | ≤ 5 ms | 5,000 rooms across 4 accounts |
| Member list sort / incremental join-leave | ≤ 15 ms full (10k), ≤ 0.2 ms delta | 100,000-member room at 10 joins/sec |
| Room switch (cached in SQLite) | ≤ 30 ms to first painted rows | Cold panel open |
| Idle background CPU (no visible animation) | < 1% single core | 4 live accounts, 2,000 rooms, steady sync |
| Idle RSS (without large image cache) | ≤ 250–350 MiB | 4 accounts, 2,000 rooms, 3 open timelines |

## Blocking vs non-blocking: DWIM input composition under load

The core tension:

- If keystrokes **block** waiting for SQLite or network I/O, the UI
  stutters or locks up under load.
- If keystrokes run **blindly asynchronously** without ordering or
  target awareness, fast composable sequences break (for example,
  switching to room B and typing `i hello enter`, or pressing
  `ctrl-l j r`, fires the second key in the *old* room or before the
  panel focus moves!).

Solve this by splitting every Kyubi action into
**three explicit execution classes**, with sequencing rules checked in
`kyubi-core`:

| Class | Examples | Execution rule | Why it composes without blocking |
|---|---|---|---|
| **1. `SyncLocal`** | Focus move (`ctrl-h/j/k/l`), split/close/tab switch, cursor `j`/`k`, multi-select `s`, open palette/switcher, composer text edits, entering/exiting composer (`i`/`escape`), switching room target | Runs **synchronously inside the current GPUI key event** against `kyubi-core` state (< 1 ms, zero I/O) | `ctrl-l j s j s x` or `switcher -> room B -> i hello enter` updates focus, panel target and composer state *immediately* before the next keystroke is dispatched |
| **2. `OptimisticQueued`** | `r` (reply), `t` (thread), `x` (delete), `l`/`h`/`d` (quick react), `composer::Send`, `g g` followed by row action while a newly opened room is still loading from SQLite | Mutates optimistic local UI state immediately (e.g. composer already points at `(acct, room B)` and buffers the typed draft even while room B's timeline rows are still hydrating), or appends a **typed intent** to a tiny bounded per-panel queue tagged with `(panel_epoch, room_key)` | Never blocks rendering or typing; once the room's initial rows arrive, queued compatible intents run in order. **Safety rule:** any navigation away, `escape`, or staleness expiry (e.g. 1.5 s) clears pending row-targeted intents and shows a brief status-line note — a delayed `x` (delete) can never hit the wrong room or a newly arrived shifted message (intents carry stable `RowKey` or explicit `Tail` / `Composer` target, never bare list index!) |
| **3. `LatestWinsAsync`** | Loading timeline on room switch, live search/filter queries, member-list filter, back-pagination, image decoding | Spawns on tokio / background executor with a per-panel `CancellationToken`; a newer request **cancels the prior in-flight task** immediately | Rapidly pressing `j j j j` in the room list or typing 8 characters in search skips 7 intermediate loads instead of building a 2-second backlog |

Key invariants (candidates for `kyubi-core::input_queue` Verus proofs):

- `IQ-1` (no cross-room bleed): an intent queued under
  `(acct_1, room_1)` never executes after the panel switches to
  `(acct_2, room_2)`.
- `IQ-2` (destructive safety): destructive intents (`Redact`, `Remove`,
  `Report`) require a resolved `RowKey` and open a confirmation dialog;
  they never resolve implicitly against an unloaded timeline.
- `IQ-3` (escape always wins): pressing `escape` synchronously cancels
  pending intents for the focused panel in the same frame.
- `IQ-4` (bounded queue): pending intents per panel are capped (e.g. ≤
  8), preventing runaway buildup if a homeserver or disk stalls.

## Automated CI benchmarks

Wall-clock timing on shared GitHub Actions VMs routinely swings 20–40%,
making naive `criterion` CI gates either noisy or useless. Use a
**two-tier benchmark strategy** (all crates checked against the
crates.io API on **2026-12-09** and compatible with `deny.toml`):

| Tier | Crate & version (2026-12-09) | Licence & MSRV | What it measures | Where it runs |
|---|---|---|---|---|
| **Deterministic CI gate** | **`gungraun` 0.20.1** (2026-11-28, active successor to `iai-callgrind` 0.16.2) | `Apache-2.0 OR MIT`, MSRV 1.88.0 | Exact CPU instructions, L1/L2 cache misses and estimated cycles via Valgrind Callgrind (near-zero runner noise; tight 3–5% regression threshold) | Dedicated `.github/workflows/bench.yml` on `ubuntu-26.04` (weekly schedule, `master` pushes, `workflow_dispatch`, and PRs touching hot crates; keeps `ci.yml` fast and avoids third-party SaaS telemetry such as CodSpeed) |
| **Local wall-clock & heap allocations** | **`divan` 0.1.21** (2025-04-10; optional `criterion` 0.8.2 if statistical HTML reports are wanted) | `MIT OR Apache-2.0`, MSRV 1.80.0 | Wall-clock latency, throughput, and **exact heap allocation counts/bytes** via `divan::AllocProfiler` across parameter matrices (`100`, `1_000`, `10_000`, `100_000`) | Local `just bench` recipe; optional informational job |
| **Headless UI / integration scale test** | `#[gpui::test]` + synthetic event generator | Workspace built-in | End-to-end event-burst coalescing, frame-update counts under 500 events/sec, and DWIM input-sequence ordering assertions (no flaky wall-clock thresholds; counts redraws, allocations and ordering invariants!) | Existing `just test` / CI `test` job |

### Core benchmark suite to build

1. **`kyubi-core` micro-benchmarks (`gungraun` + `divan`):**
   - `member_order` at `N` in `{100, 1_000, 10_000, 100_000}` (full and
     filtered).
   - `keys::rank` at `N` in `{200, 2_000, 10_000}` rooms and actions.
   - `room_list` / space-tree rebuild and unread counter propagation at
     `5_000` rooms across `50` spaces.
   - `rich_text` HTML sanitization on heavy formatted messages & tables.
   - `settings::resolve` across 8 scopes with condition blocks.
   - `layout` split/focus/reconcile diffs on 16-panel workspaces.
   - `timeline_list` `VectorDiff` batches (500 diffs/burst).
2. **Actor & UI pipeline benchmarks (`divan` + headless
   `#[gpui::test]`):**
   - Replaying 500 synthetic `TimelineRow` + `RoomEntry` diffs/sec into
     `Workspace`, asserting coalesced `cx.notify()` counts stay ≤ 60/sec
     (not 500/sec) and keyboard actions complete within the same frame.
   - Rapid room-switch cancellation test (20 switches in 50 ms cancels
     19 stale loads).
   - Input composition test (`open room -> i -> type -> enter` while
     room timeline is artificially delayed by 200 ms).

## Phased delivery

1. **Phase 1 — Benchmark harness + fix existing `O(N^2)` paths:** add
   `divan` 0.1.21 and `gungraun` 0.20.1 dev-dependencies (`just bench`,
   `.github/workflows/bench.yml`), benchmark current `member_order` and
   `keys::rank` as baseline, replace both with Verus-proved `O(N log N)`
   (and top-K for `rank`), and confirm instruction counts drop sharply.
2. **Phase 2 — Frame-paced UI draining & bounded coalescing channels:**
   split `Workspace` notifications into per-panel entities, replace
   unbounded actor-to-UI channels with bounded coalescing queues, add
   per-frame drain budgets, and make `members.rs` emit debounced
   incremental deltas.
3. **Phase 3 — Large room-list scaling & memory caps:** expand
   `RoomListService` beyond the fixed 200-entry window with viewport
   pagination + indexed search, bound mounted timeline windows, and add
   LRU caches for sanitized spans and decoded avatars.
4. **Phase 4 — Explicit input-execution classes & DWIM queue:** add
   `kyubi-core::input_queue` (`IQ-1`..`IQ-4`), optimistic room-target
   composer typing, `LatestWinsAsync` cancellation tokens, and headless
   load-plus-composition regression tests.

## Candidate open questions

Not yet assigned `Q`-numbers in
[open-questions.md](../open-questions.md):

1. Should `.github/workflows/bench.yml` run `gungraun` on every push to
   `ci/*` touching `kyubi-core`/`kyubi-ui`/`kyubi-matrix`, or only on
   `master`, weekly schedules, and manual `workflow_dispatch` (to keep
   `ci/*` turnaround fast)?
2. What regression threshold should fail the `gungraun` CI job (3% or 5%
   instruction increase), and how should intentional regressions be
   acknowledged?
3. What memory cap should Kyubi enforce for decoded image/avatar caches
   and mounted in-memory timeline rows per open room (e.g. 128 MiB /
   1,500 rows)?
4. For `OptimisticQueued` intents on an unloaded room, should the
   staleness timeout be short (~1.5 s) or stay alive until the initial
   SQLite hydration finishes (cancelling only on `escape` or
   navigation)?

## Sources checked (2026-12-09)

- Codebase inspection: `crates/kyubi-core/src/members.rs:250-355`,
  `crates/kyubi-core/src/keys.rs:982-1065`,
  `crates/kyubi-matrix/src/account/actor.rs:973-1395`,
  `crates/kyubi-matrix/src/account/members.rs:24-27,459-465`,
  `crates/kyubi-ui/src/workspace.rs:3493-3560`,
  `.github/workflows/ci.yml`.
- Crates.io API (2026-12-09): `gungraun` 0.20.1 (`Apache-2.0 OR MIT`,
  MSRV 1.88.0), `iai-callgrind` 0.16.2 (`Apache-2.0 OR MIT`, MSRV
  1.74.1), `divan` 0.1.21 (`MIT OR Apache-2.0`, MSRV 1.80.0),
  `criterion` 0.8.2 (`Apache-2.0 OR MIT`, MSRV 1.86), `tango-bench`
  0.9.0 (`MIT`), `codspeed-criterion-compat` / `codspeed-divan-compat`
  6.1.0 (`MIT OR Apache-2.0`, MSRV 1.85).
- CI benchmark workflow patterns:
  <https://github.com/terjekv/rust-pr-bench> and
  <https://codspeed.io/docs/guides/rust-continuous-benchmarking-in-ci>.
