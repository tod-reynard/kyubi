# Plan: unified background tasks view

Status: **superseded in part** (researched 2026-12-08). The view was
built on 2026-12-23 after
[D680, D681 and D682](../architecture.md#decision-records), which
replace this plan where they differ from it; as built it is in
[ui-and-keyboard.md](../ui-and-keyboard.md#tasks). What is left is in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans) and in
the [plan for the system behind it](tasks-system.md).

## Problem and goals

Long-running operations in a multi-account Matrix client span several
subsystems: media downloads and uploads, encrypted key-backup upload and
one-shot recovery download ([D46](../architecture.md#decision-records)),
manual Megolm key export/import, `ffmpeg` HEIC/AVIF/video conversions
([D51, D52](../architecture.md#decision-records)), optional AI model
downloads, search indexing, thread-subscription catch-up (MSC4308), poll
relation backfill retries (`BackfillWatch`), account removal steps
(`ST-13` to `ST-17`), Tor bootstrap, and user-initiated batch jobs
(leaving multiple rooms, bulk redactions, bulk space edits, exporting a
room's media, or multi-account staggered actions under D11).

Today these either surface as isolated inline status strings or run
invisibly. When a homeserver returns HTTP 429 (`M_LIMIT_EXCEEDED`), the
user sees a stall with no countdown, no way to pause the batch, and no
way to cancel cleanly.

Goals:

1. Provide **one place** to observe, pause, resume, cancel and retry
   long-running operations across all accounts of a window's profile,
   with accurate progress bars and rate-limit countdowns.
2. Never fake progress or controls: an operation whose underlying API
   cannot report bytes or pause midway advertises that truthfully.
3. Preserve **strict per-account isolation** (D11): rate limits, queues,
   backoff timers and pauses stay isolated per account; explicit
   multi-account batches use `kyubi_core::timing::fan_out_schedule`.
4. Keep Matrix identifiers out of core state, snapshots, accessibility
   IDs and logs (D22, D54).

## Research findings

### What `matrix-sdk` 0.20.0 exposes today

Inspected in the locked cargo registry sources on **2026-12-08**:

| Operation | SDK API in `matrix-sdk` 0.20.0 | Progress granularity | Pause / cancel |
|---|---|---|---|
| Media upload | `SendRequest::subscribe_to_send_progress()` (`src/client/futures.rs:71`) | **Determinate bytes** via `TransmissionProgress { current, total }` | Abort task or `SendHandle::abort()` before completion |
| Room send queue | `SendQueue::set_enabled(bool)` (`src/send_queue/mod.rs:346`), `SendHandle::abort()` (`:3207`) | Per-item state (queued / sending / error) | **Pause/resume** queue + **cancel** unsent item |
| Media download | `Media::get_media_content()` (`src/media.rs:446`) -> `response.bytes().await` (`src/http_client/mod.rs:313`) | **Indeterminate** (buffers full response in one call) | Task abort drops response; no resume unless streamed |
| Key backup upload | `Backups::wait_for_steady_state().subscribe_to_progress()` (`src/encryption/backups/futures.rs:65`) | **Determinate counts** via `UploadState::Uploading(RoomKeyCounts)` | SDK-managed background loop; observe-only |
| Key export / import | `Encryption::export_room_keys` / `import_room_keys` (`src/encryption/mod.rs:1866, 1927`) | **Indeterminate** (`spawn_blocking` running 500,000 PBKDF2 rounds) | Non-preemptible while hashing; cancel can only discard result and unlink temp file |
| HTTP 429 backoff | `http_client/native.rs:118` (`RetryKind::Transient { retry_after }`) | **Hidden inside `backon` retry loop** | Opaque unless caller disables inner retries (`retry_limit(1)`) and paces externally |
| Thread-sub catch-up | `ThreadSubscriptionCatchup` (`src/client/thread_subscriptions.rs:104`) | Indeterminate boolean (`is_outdated`, crate-internal) | Lifecycle tied to `Client` |

Key architectural takeaway:

- **Uploads and backup sync** already stream real progress.
- **Large media downloads** need a choice: accept indeterminate progress
  for cached inline `Media::get_media_content()` calls, and optionally
  build a thin authenticated streaming downloader on top of
  `kyubi-net`'s `reqwest::Client` (`response.bytes_stream()`,
  `reqwest`'s `stream` feature is *already* enabled in `Cargo.toml:85`!)
  for explicit user "Save file" / bulk media exports — decrypting
  AES-CTR + checking SHA-256 incrementally and supporting clean
  mid-download cancel (and HTTP `Range` resume only if
  unencrypted/supported, though Matrix media streaming works simply by
  aborting and restarting with a temp file).
- **Rate-limited batch jobs** must **not** rely on the SDK's hidden
  `backon` loop. Passing `RequestConfig::new().retry_limit(1)` lets the
  actor catch `M_LIMIT_EXCEEDED { retry_after_ms }` explicitly and hand
  the delay back to `kyubi-core::tasks`, so the UI displays a live
  countdown (`Rate-limited · retrying in 14 s`), honours Pause
  immediately without waking the timer, and respects Cancel cleanly.

### Desktop UI prior art

- **JetBrains IDEs (Background Tasks)**: compact progress strip in the
  bottom status bar; clicking expands a non-modal list of concurrent
  jobs with per-job progress, sub-step text, pause and cancel buttons.
- **VS Code**: status-bar spinner for quiet work, dockable panel for
  logs and active output, cancellable progress notifications for
  explicit commands.
- **Thunderbird Activity Manager**: persistent log of completed, failed
  and active account operations with a "Clear list" action so users can
  verify what just finished after a transient task disappears.
- **qBittorrent / Transmission / Finder**: honest capability controls
  (queue position, pause all / resume all per category, rate-limit state
  distinct from active transfer).

For Kyubi's keyboard-first tiling layout
([D17](../architecture.md#decision-records)), combining a
**quiet status-line summary** with an ordinary
**dockable `Tasks` panel** avoids floating toast pile-ups while keeping
every control one keystroke away.

## Recommended design

### Verified core (`kyubi-core::tasks`)

Under [D15](../architecture.md#decision-records), the task lifecycle,
capability checks and per-account pacing queue live inside `verus!{}` in
`kyubi-core::tasks` (sans-IO,
[D18](../architecture.md#decision-records)):

- `TaskId(u64)` (monotonic, never wraps, matching `PanelId`).
- `TaskOwner`: `App` (e.g. Tor helper, model download) or
  `Account(AcctRef)`.
- `TaskClass`: `Interactive`, `Transfer`, `Batch`, `Maintenance`.
- `TaskCapabilities { can_pause: bool, can_cancel: bool, can_retry: bool }`.
- `Progress`:
  - `Indeterminate`
  - `Bytes { done: u64, total: Option<u64> }`
    (`total.is_some() ==> done <= total`)
  - `Items { done: u32, total: u32, failed: u32 }`
    (`done + failed <= total`)
  - `Steps { done: u16, total: u16 }` (`done <= total`)
- `TaskState`:
  - `Queued`
  - `Running`
  - `WaitingBackoff { resume_at_ms: u64, reason: WaitReason }`
    (`RateLimit`, `NetworkRetry`, `TimingJitter`,
    `WaitingForDependency`)
  - `Paused`
  - `Cancelling`
  - `Completed`
  - `CompletedWithErrors { failed: u32 }`
  - `Failed { code: TaskErrorCode }`
  - `Cancelled`
- `BatchItemState`: optional per-child status for expandable batch tasks
  (`Pending`, `Running`, `Done`, `Failed(code)`, `Skipped`).

Properties for Verus to prove:

1. **Legal state machine**: terminal states (`Completed`,
   `CompletedWithErrors`, `Failed`, `Cancelled`) never transition back
   to `Running` directly; `Retry` checks `caps.can_retry` and creates a
   fresh queued attempt (or re-queues only `Failed` child items of a
   batch).
2. **Honest controls**: `pause(id)` is refused unless `caps.can_pause`
   and the task is `Queued`, `Running` or `WaitingBackoff`; `cancel(id)`
   is refused unless `caps.can_cancel` and the task is non-terminal.
3. **Monotonicity / bounds**: progress clamping preserves
   `done <= total` without overflow; completed history stays
   `<= MAX_HISTORY` (evicting oldest terminal tasks first, never
   evicting an active or paused task).
4. **Per-account concurrency & isolation (D11)**:
   `next_runnable(now_ms)` computes ready tasks independently per
   `TaskOwner`, respecting per-owner per-class concurrency caps (e.g.
   max 1 `Batch` request in flight per account, max 2 `Transfer` jobs
   per account). Pausing or rate-limiting account A **never** changes
   the runnable decision for account B.
5. **Backoff clamping**: server-supplied `retry_after_ms` is clamped to
   `[MIN_BACKOFF_MS, MAX_BACKOFF_MS]` plus a caller-supplied jitter seed
   from `kyubi-core::timing`, never overflowing `now_ms + wait`.
6. **Multi-account batches**: a user action targeting multiple accounts
   spawns *separate* per-account tasks seeded with `fan_out_schedule`
   delays (`WaitReason::TimingJitter`), never a single synchronous
   fan-out.

### Shell plumbing (zero new dependencies)

- Cooperative cancellation and pause use `tokio::sync::watch` (already
  in `tokio` 1.54.1) — no extra `tokio-util` crate required unless
  already pulled in.
- Each account actor emits `AccountEvent::TaskUpdate(TaskSnapshotDelta)`
  over its existing channel; `kyubi-ui`'s `TaskStore` merges updates
  from every account actor in the window's profile plus profile-neutral
  jobs (`kyubi-media` transcodes, `kyubi-net` Tor bootstrap, model
  downloads).
- Every account's tasks stop and mark `Cancelled` on account pause,
  sign-out or removal (respecting D37: windows never show tasks
  belonging to another profile's accounts).
- **Rate-limit smoothing**: when an account hits HTTP 429 on a batch
  item, the actor transitions *that account's* batch scheduler into
  `WaitingBackoff { resume_at_ms, reason: RateLimit }` and leaves normal
  interactive sync/message sends unaffected (unless the server applies a
  global account bucket, in which case `SendQueue` reports its own
  backoff too).
- **No PII or identifiers**: log events (`tasks.started`,
  `tasks.paused`, `tasks.backoff`, `tasks.completed`, `tasks.failed`,
  `tasks.cancelled`) carry only `acct-id` span, `task_id`, `task_kind`,
  `state`, and numeric counters (D22). Display labels in the UI read the
  panel's local room title / account marker label, never exposing MXIDs,
  room IDs, or `mxc://` URIs in `accessibility_id` or automation
  `Snapshot`s.

### UI surfaces (`kyubi-ui`)

1. **Status-line indicator (`kyubi.status.tasks`)**:
   - Hidden or quiet (`Idle`) when no tasks are active or failed.
   - When active: compact icon + summary, e.g. `2 tasks · 48%`, or
     `1 waiting (12s)` when rate-limited, or `1 failed` with `warning` /
     `danger` token until inspected/cleared.
   - Click or `space o t` runs `tasks::Open`, opening/focusing the
     `Tasks` panel in the bottom dock (remembering its last region if
     the user moved it under D17).
2. **`Tasks` view (`ViewKind::Tasks`, key context `Tasks`)**:
   - Ordinary D17 panel, usable in bottom dock, right dock or centre.
   - Filter row: `Active` / `Failed` / `Finished` / `All`, plus account
     filter chip (showing account colour swatch + tag/label).
   - Each row displays:
     - account identity marker (for account-owned tasks) or neutral app
       badge;
     - task title + phase/sub-step label (e.g.
       `"Exporting room keys · encrypting"` or
       `"Leaving 12 rooms · 5 / 12"`);
     - determinate bar (`ProgressBar` role with `aria_numeric_value`
       0–100) or animated/subtle indeterminate strip (static bar when
       `App::reduce_motion` is true);
     - byte/item count, moving-average rate/ETA when meaningful, or
       `Rate-limited: 14 s` / `Jitter wait: 3 s` countdown;
     - inline action buttons
       *shown only when allowed by `TaskCapabilities`*: Pause/Resume,
       Cancel, Retry, Jump to source.
   - Expandable rows (`right`/`left`) for batch jobs show per-item
     outcomes and let the user run `tasks::RetryFailed` on only the
     failed entries.
   - Footer/header batch actions: `tasks::PauseAccount`,
     `tasks::ResumeAccount`, `tasks::ClearFinished`.
3. **Named GPUI actions (`tasks::*`, D25)**:
   - `Open`, `SelectNext` (`j`), `SelectPrev` (`k`), `ToggleExpand`
     (`right`/`left`), `Pause` (`p`), `Resume` (`p` toggle), `Cancel`
     (`x`/`d`), `Retry` (`r`), `RetryFailed` (`shift-r`), `OpenSource`
     (`enter`), `CycleFilter` (`f`), `CycleAccount` (`a`),
     `ClearFinished` (`shift-c`), `PauseAccount`, `ResumeAccount`.
4. **Screen-reader announcements**: wire only coarse transitions
   (`Completed`, `Failed`, `WaitingBackoff(RateLimit)`, `Cancelled`)
   into the existing verified `kyubi_core::announce::Announcer` — never
   announce percentage ticks.

### Initial producer catalogue

| Producer | Crate | Progress | Pause | Cancel | Retry |
|---|---|---|---|---|---|
| Media attachment upload | `kyubi-matrix` | Bytes (`TransmissionProgress`) | Via `SendQueue` | Yes | Yes |
| Cached media fetch | `kyubi-matrix` | Indeterminate | No | Yes | Yes |
| Streaming file download ("Save as") | `kyubi-matrix` + `kyubi-net` | Bytes (`bytes_stream`) | No (Phase 1) | Yes | Yes |
| Key backup upload | `kyubi-matrix` | Items (`RoomKeyCounts`) | No | No | Auto |
| Key backup one-shot recovery | `kyubi-matrix` | Indeterminate / room count | No | No | Yes |
| Key file export / import | `kyubi-matrix` | Indeterminate | No | Discard result | Yes |
| Conversion of HEIC, AVIF and video (D852) | `kyubi-media` | Indeterminate | No | End the process | Yes |
| Account removal (`ST-13..17`) | `kyubi-matrix` | Steps | No | Before start | Yes |
| Tor bootstrap | `kyubi-net` | Steps / bootstrap % | No | Stop helper | Restart |
| Local AI model download | `kyubi-net` | Bytes + SHA-256 verify | Optional | Yes | Yes |
| Batch room operations (leave, redact, media export, space edits) | `kyubi-matrix` | Items + child rows | **Yes** | **Yes** | **Failed-only** |
| Local poll backfill watch | `kyubi-matrix` | Countdown (`WaitingBackoff`) | No | On room close | Yes |

## Phased implementation plan

1. **Phase 1 — Core state machine + `Tasks` view + existing producers.**
   Specify and prove `kyubi-core::tasks`; add `TaskStore`, status-line
   indicator and bottom-dock `Tasks` panel in `kyubi-ui` with view &
   a11y contract tests; connect uploads (`TransmissionProgress`), backup
   upload (`UploadState`), Tor bootstrap, account removal steps and key
   export/import.
2. **Phase 2 — Rate-limited batch runner.** Add per-account sequential
   batch executor in `kyubi-matrix` using
   `RequestConfig::retry_limit(1)`, surfacing `M_LIMIT_EXCEEDED`
   `retry_after_ms` into `WaitingBackoff`, with expandable child rows,
   pause/resume, cancel and `RetryFailed`.
3. **Phase 3 — Streaming downloads & optional persistence.** Add
   authenticated streaming media download for user-initiated "Save file"
   and bulk media export (byte progress + clean abort + SHA-256 check
   for encrypted media). Optionally persist unfinished batch queues
   sealed under the account's store key (`Purpose::TaskQueue`, D32) so a
   long rate-limited batch survives restart (resuming `Paused` on
   startup so nothing runs unexpectedly!).

## Candidate open questions

1. Should an unfinished persisted batch queue resume automatically after
   an app restart, or always restore in `Paused` state requiring
   explicit confirmation? (Recommended: restore `Paused`.)
2. Should streaming byte-level progress replace
   `Media::get_media_content()` for all media downloads, or only for
   explicit "Save as" / attachments above a size threshold (e.g. 2 MiB)?
3. What default per-account concurrency caps fit Tor accounts vs direct
   accounts (e.g. 1 concurrent transfer over Tor vs 2–3 direct)?
4. Should closing a window with active non-resumable tasks (e.g. key
   export or an active upload) prompt before exiting?

## Sources

Inspected **2026-12-08** in the locked cargo registry sources:

- `matrix-sdk` 0.20.0: `src/http_client/mod.rs` (`TransmissionProgress`,
  `response_to_http_response`), `src/http_client/native.rs`
  (`adjust_backoff`), `src/client/futures.rs`
  (`subscribe_to_send_progress`), `src/media.rs` (`get_media_content`),
  `src/send_queue/mod.rs` (`set_enabled`, `abort`),
  `src/encryption/backups/types.rs` (`UploadState`),
  `src/encryption/backups/futures.rs` (`subscribe_to_progress`),
  `src/encryption/mod.rs` (`export_room_keys`, `import_room_keys`),
  `src/client/thread_subscriptions.rs` (`ThreadSubscriptionCatchup`).
- JetBrains progress indicator UI documentation:
  <https://www.jetbrains.com/help/mps/progress-indicators.html>
