# Plan: Discord-grade Matrix threads

Status: **proposed** (researched 2026-12-08). No code depends on these
additions yet. Tracked in
[TODO.md](../../TODO.md#planned-features-and-exploratory-plans).

> **Decision conflict flagged:** Part of this plan — allowing locally
> followed threads to produce desktop notifications even on servers
> without MSC4306 (or inside rooms set to mentions-only / muted) —
> **overrides [D53](../architecture.md#decision-records)** (accepted
> 2026-12-03), which restricted non-MSC4306 thread following to unread
> badges and the thread list. Confirming this plan requires superseding
> D53 and updating `kyubi-core::thread_rules` (`TH-8`) and
> `kyubi-core::notify` (`NT-1`, `NT-9`).

## What Kyubi already has

`kyubi-feature-threads` is implemented in M6 (built 2026-12-03/04,
[features-and-mscs.md](../features-and-mscs.md#threads)):

- `ThreadingSupport::Enabled { with_subscriptions }`, with subscriptions
  when `messages.threads.subscriptions` is on
  ([D49](../architecture.md#decision-records): MSC4306/MSC4308 enabled
  by default when the server advertises `org.matrix.msc4306`).
- `TimelineFocus::Live { hide_threaded_events: true }` with root
  `ThreadSummary` (reply count, latest reply, badge mark) and inline
  `"in thread"` root-jump (`g r`,
  [D68](../architecture.md#decision-records)) when threads are off.
- `ThreadPanel` (`TimelineFocus::Thread { thread_id }`), opening in the
  timeline's thread place split or as a tab
  ([D60](../architecture.md#decision-records)), and per-room
  `ThreadList` backed by `ThreadListService`. Since 2026-12-23 the
  room's threads are listed inside the room, in the member list's place
  ([D610](../architecture.md#decision-records)).
- Threaded read receipts gated by `ReceiptPermit` naming the thread root
  ([D61](../architecture.md#decision-records)).
- Sealed local *thread memory* per account inside the SDK SQLite store
  under `Purpose::ThreadMemory`
  ([D58](../architecture.md#decision-records), proposed), recording
  `participated` and `mentioned`.
- Verified `kyubi-core::thread_rules` (`TH-1` to `TH-13`,
  `crates/kyubi-core/src/thread_rules.rs`).

## Why Matrix threads still feel worse than Discord threads

Checked against `matrix-spec-proposals`, `matrix-sdk` 0.20.0,
`ruma-common` 0.21.0 and `crates/kyubi-core/src/thread_rules.rs` on
**2026-12-08**:

1. **Notifications break when the parent room is mentions-only or
   muted.**
   - **MSC4306 (Thread Subscriptions)** (PR #4306, **open**; updated
     2026-07-15) introduces
     `PUT/DELETE/GET .../thread/{eventId}/subscription` and two
     predefined push rules in a new `postcontent` kind ordered *between*
     `content` and `room`:
     - `.io.element.msc4306.rule.unsubscribed_thread` (suppresses room
       all-messages notifications on unsubscribed threads, while keeping
       mentions/keywords above it);
     - `.io.element.msc4306.rule.subscribed_thread` (notifies on every
       reply in a subscribed thread, **overriding** room-level "mentions
       only" rules in `room`!).

   - **Muted rooms still beat MSC4306.** Muting a room in Matrix adds a
     rule in the `override` kind — the highest priority, *above*
     `content` and `postcontent`. On the server, a muted room silences
     even manually subscribed threads (confirmed in PR #4306
     discussion).

   - **Homeserver support is incomplete.** Synapse supports MSC4306 and
     MSC4308 experimentally since 1.139.0 behind
     `experimental_features.msc4306_enabled` (off by default); Zendrite
     v3.7.0 added MSC4306 (2026-11-06 TWIM);
     **Tuwunel lacks MSC4306 and MSC4308** (checked Tuwunel compliance
     table 2026-12-08).

   - **Kyubi's current core rule blocks local escalation.** In
     `crates/kyubi-core/src/thread_rules.rs:157-164`:

     ```rust
     pub closed spec fn spec_reply_notifies(
         mode: ThreadNotify,
         subscription: Subscription,
         push_notify: bool,
         mention: bool,
     ) -> bool {
         push_notify && (mention || spec_follows(mode, subscription))
     }
     ```

     Because `push_notify` comes from push rules (false in a
     mentions-only room without MSC4306, and false in any muted room),
     and `spec_follows` ignores local tracking when `subscription` is
     `Unavailable`, a user on stock Synapse or Tuwunel cannot get
     per-reply notifications on one active thread without turning on
     all-messages notifications for the whole parent room.
2. **MSC4306 is strictly binary.** Its own *Limitations* section notes
   two missing states compared with Discord and Discourse:
   - no way to *track* a thread in the sidebar / unread list without
     getting pinged on every reply;
   - no permanent **mute** on a single thread to prevent future
     `@mention`s from automatically re-subscribing the user.
3. **Threads are hidden inside rooms.** Today you must open a room, then
   open its `ThreadList` panel, to discover active threads. Discord
   shows joined/active threads nested directly below their parent
   channel in the sidebar and lets you treat each thread as its own
   sub-room.
4. **No cross-room thread inbox.** Following six side conversations
   across four rooms and two accounts means opening four room thread
   lists. Element Web merged a cross-room Threads Activity Centre ("My
   threads" / "Other threads", PR #32851, 2026-09-25) specifically
   because remote teams kept losing track of threads they needed to
   answer.
5. **No thread names in the released spec (v1.19).** Threads are known
   only by the root event's body snippet. **MSC4558 (*Thread names*)**
   (PR #4558, opened 2026-10-08, updated 2026-11-01, **open**) proposes
   a client-side `m.thread.name` event relating to the thread root
   (editable by the root sender or a moderator; newest wins; zero server
   changes; one prototype client, Zam, using unstable
   `moe.crafty.matrix.thread_name`).
6. **Sliding-sync delivery boundary & store scan gap.**
   - Under Simplified Sliding Sync (MSC4186), replies in an *unopened*
     room's thread only reach the client reliably when the room is
     synced with sufficient timeline events or via companion extensions:
     **MSC4308** (thread subscriptions extension, PR #4308, **open**,
     updated 2026-10-01) and **MSC4360** (Sliding Sync threads
     extension, PR #4360, **open**, updated 2026-10-08).
   - In locked `matrix-sdk-base` 0.20.0 (`src/store/`), the public state
     store exposes point lookup
     `load_thread_subscription(room_id, thread_id)`, **not** a
     cross-room `list_all_thread_subscriptions()` scan. Kyubi needs its
     own local index of known subscribed/tracked threads per account
     inside `Purpose::ThreadMemory`.

### Why not fake per-thread rules via custom `m.push_rules`?

In Matrix E2EE, `content.m.relates_to` sits unencrypted at the top level
of `m.room.encrypted`, so a custom `override` or `underride` push rule
matching `content.m\.relates_to.event_id` *could* theoretically run on
legacy servers. However, this plan
**rejects writing per-thread rules into `m.push_rules` by default**:

- It bloats global `m.push_rules` account data (downloaded on every
  sync, slows server-side push evaluation, never garbage-collected when
  a thread goes quiet).
- It reveals a distinctive non-standard client fingerprint to the
  homeserver ([D23](../architecture.md#decision-records)) and exposes
  every thread ID the user manually follows in plaintext account data.
- It fights other clients' room-mute rules and produces messy collisions
  once the server enables MSC4306.

If mobile/push-gateway parity on legacy servers is ever wanted later, it
should be an explicit, opt-in experimental setting with a cap (e.g. ≤ 20
pinned threads) — not the default.

## Recommended design

### 1. Four-level per-thread policy (local + MSC4306 bridge)

Extend each account's sealed thread memory (`Purpose::ThreadMemory`, D58
— zero extra wire traffic, stays encrypted under the account's store
key) with a `ThreadPolicy` enum per `(room, thread_root)`:

| Policy | Desktop notifications | Sidebar & unread badge | MSC4306 server call (when supported) | Auto-resubscribe on mention? |
|---|---|---|---|---|
| `Default` | Follows `messages.threads.notify` and server MSC4306 status | Shown when MSC4306-subscribed or participated/mentioned | Managed by SDK automatic rules | Yes |
| `FollowAll` | **Every reply notifies**, overriding room mentions-only (and muted room if `threads.follow_overrides_mute` is true) | **Yes** — full unread count + listed in sidebar | `PUT /subscription` (manual) | Already subscribed |
| `WatchQuiet` | Mentions only (never pings on ordinary replies) | **Yes** — listed in sidebar with unread count/dot | `DELETE /subscription` (so mobile isn't spammed), tracked locally | **No** (stays `WatchQuiet` so a mention notifies once without flipping to loud) |
| `MentionsOnly` | Mentions only | Hidden from sidebar unless unread mention or pinned | `DELETE /subscription` | Yes (returns to auto-follow if mentioned again) |
| `Muted` | **Suppressed** (optionally except direct `@user` mention via `threads.mute_suppresses_mentions`, default suppresses all) | Hidden from sidebar & thread inbox `Following`; adds 0 to room unread dot | `DELETE /subscription` (and reverses later SDK auto-sub if triggered) | **No** (permanent mute until user unmutes) |

**Be honest with the user about local-only delivery:** when a user sets
`FollowAll` on a server that does *not* advertise `org.matrix.msc4306`,
or inside a muted room, show a quiet one-line hint in the policy menu:
*"Desktop notifications active while Kyubi is running; this server lacks
MSC4306 thread subscriptions for other devices."*

Add a small verified rule change in `kyubi-core::thread_rules` and
`kyubi-core::notify`:

- Replace `push_notify && ...` with an explicit `ThreadNotifyDecision`:
  - `Muted` always returns `Suppress` (unless direct mention & setting
    allows).
  - `FollowAll` returns `Notify` even when `ev.push_notify == false`
    (respecting account-level `notifications.muted` [D66], global DND,
    own-sender check `NT-3`, and session-start window [D65/D69]!).
  - `WatchQuiet` and `MentionsOnly` notify only on mention/highlight.
  - `Default` preserves MSC4306 behaviour when available, and follows
    `threads.default_participated_policy` (`follow_all` / `watch_quiet`
    / `mentions_only`) when `Unavailable`.
- Prove in Verus that:
  - account mute (D66), global DND, and session-start backlog
    suppression (D65/D69) **still override** `FollowAll` (a followed
    thread never breaks DND or blasts historical backlog on login);
  - `Muted` threads contribute `0` to `room_badge.count` and never set
    `room_badge.unread`;
  - encrypted-room notification content hiding (`NT-2`) still holds for
    thread notifications.

### 2. Discord-style expandable threads in the navigator's room tree

Integrate threads directly as **sub-items beneath their parent room** in
the left dock's `room tree` (coordinating with
[navigator-and-splits.md](navigator-and-splits.md)):

- A room displays a compact thread disclosure branch beneath its row
  only when it has **≥ 1 active visible thread**:
  - `Pinned` threads (always visible under the room until unpinned);
  - `FollowAll` or `WatchQuiet` threads with unread messages or activity
    within `threads.sidebar_inactive_days` (default `7`, configurable
    `0` = unread only, `never` = keep all);
  - threads holding an unread mention.
- Tree visual shape: subtle vertical branch line (`├` / `└`), concise
  thread title (1 line, truncated), unread/mention badge, and tiny
  policy icon if `WatchQuiet` or `Pinned`.
- **Hard anti-clutter cap**: show at most `threads.sidebar_max_per_room`
  (default `5`) threads per room sorted by
  `(pinned desc, mention desc, unread desc, last_activity_ts desc)` —
  computed as a verified core sort in `kyubi-core::thread_rules` —
  followed by a compact `N more threads…` row that opens the room's
  `ThreadList` panel.
- **Zero background HTTP fan-out**: the sidebar builds strictly from
  local data (`Purpose::ThreadMemory` index + MSC4308 synced changes +
  `EventCache` summaries). It never polls `/threads` across unopened
  rooms on startup (protects server rate limits and D11 timing).
- **Sub-room panel independence**:
  - Selecting a thread in the sidebar and pressing `enter` opens its
    `Thread` panel **directly in the navigator's target centre group** —
    it does *not* require opening or showing the parent room's timeline!
  - Pressing `v` / `s` splits a thread directly beside any other room or
    thread (even from another account!).
  - Inside a standalone `Thread` panel, its header shows a
    clickable/bound breadcrumb `[WRK] #engineering › Thread title` and
    an action `threads::OpenParentRoom` (`g p`) that opens or focuses
    the parent room scrolled to the root event.

### 3. Cross-room Thread Inbox panel (`ViewKind::ThreadInbox`)

*Since 2026-12-22* the inbox
([D430](../architecture.md#decision-records),
[ui-and-keyboard.md](../ui-and-keyboard.md#the-inbox)) lists the thread
replies that notify, with a filter for threads. The followed threads and
the policies below would be a further filter of that view rather than a
second panel (proposed).

A new ordinary D17 navigation panel (accessible via `space o h` / pinned
navigator icon / palette `threads::OpenInbox`, for one account or all
accounts of the window's profile):

- **Three tabs** (refined from Element Web PR #32851's user feedback):
  1. `Following` — every `FollowAll`, `WatchQuiet`, `Pinned` and
     MSC4306-subscribed thread across rooms, **including read ones**
     (sorted by recent activity, with a quick `u` toggle for
     *Unread only*), so threads awaiting your reply never vanish after
     one click.
  2. `Mentions` — threads with unread mentions across all accounts.
  3. `Other` — recently seen unsubscribed threads from rooms whose event
     cache holds thread summaries (discoverability without noise).
- Each row shows account marker swatch + tag, parent room name, thread
  title, latest reply sender/snippet, relative timestamp, unread/mention
  badge and current policy pill (`All` / `Quiet` / `Muted`).
- Single-key triage: `enter` open, `v`/`s` split, `p` preview without
  marking read, `m` cycle notification policy, `shift-p` pin to sidebar,
  `shift-m` mark thread read (threaded receipt via D61), `x`
  unsubscribe.
- **Quick switcher integration (`secondary-k`)**: typing `t:` filters
  directly across known thread titles and parent rooms across the
  profile.

### 4. Auto-subscribe triggers & thread creation UX

- **Configurable triggers** (room max scope):
  - `threads.auto_follow.on_send = true` (matches MSC4306);
  - `threads.auto_follow.on_mention = true` (matches MSC4306);
  - `threads.auto_follow.on_reaction = false` (opt-in — reacting with an
    emoji to any message in a thread subscribes without posting a noisy
    "+1" reply, a top request on Element Web #32851);
  - `threads.auto_follow.policy = "follow_all" | "watch_quiet"` (so
    users can auto-track threads they react to as `WatchQuiet`!).
- **"Start new thread" workflow**: in addition to replying to an
  existing message with `t`, add `threads::NewThread` from the room
  header / sidebar room context menu — opens a compact panel asking for
  the root message (and optional local nickname) so users can spin up a
  Discord-style topic thread without hunting for an earlier message.

### 5. Thread titles / labels

1. **Immediate (zero wire change, D23-safe):**
   - Derive title from the root event's first non-empty line (stripping
     Markdown syntax cleanly; for media roots use caption or `Image` /
     `File` + neutral label).
   - Support a **local-only personal nickname** (`threads::RenameLocal`)
     stored in sealed `Purpose::ThreadMemory`. Shows in sidebar, tab
     title, header and Thread Inbox without sending any custom event on
     the wire.
2. **Future opt-in (MSC4558):**
   - Track
     [MSC4558](https://github.com/matrix-org/matrix-spec-proposals/pull/4558)
     (*Thread names*, `m.thread.name`). Do **not** ship sending
     `moe.crafty.matrix.thread_name` by default (violates D23 and Q20).
     If MSC4558 gains multi-client consensus or passes FCP, add a gated
     optional reader/writer inside `kyubi-feature-threads` behind
     `threads.names` (precedence: local nickname > verified MSC4558
     event from root sender or moderator > root snippet).

### 6. Handling the Sliding Sync unopened-thread delivery boundary

On servers without MSC4360, a thread reply in a room that is *not* open
in a timeline might not trigger an instant desktop notification if the
sliding-sync list subscription only asks for `timeline_limit: 1` (or
bursts arrive simultaneously). Plan:

- **Spike first**: measure against both Tuwunel and Synapse (with and
  without `msc4306_enabled`) whether replies to a `FollowAll` thread in
  an unopened room reach `RoomListService` / `EventCache` promptly under
  Kyubi's current sliding-sync subscription settings.
- For rooms containing active `FollowAll` threads on non-MSC4306
  servers, optionally keep those specific rooms in the account's
  existing room subscription set (capped, e.g. `<= 25` rooms per
  account) so the server streams their thread replies live without
  polling!
- When `matrix-sdk` adopts **MSC4360** (Sliding Sync threads extension),
  wire it cleanly behind the existing server gate.

## Phased implementation plan

1. **Phase 1 — Decision & core policy upgrade.** Approve superseding D53
   (or keeping it as `default_participated_policy`); extend
   `kyubi-core::thread_rules` and `kyubi-core::notify` with the
   5-variant `ThreadPolicy`, sidebar visibility/sorting/cap rules, and
   Verus proofs. Extend sealed `Purpose::ThreadMemory`
   (`threads.memory.v2` with clean migration from `v1`) to store
   per-thread policy, `pinned`, optional local nickname, cached root
   preview and `last_activity_ts`.
2. **Phase 2 — Sidebar sub-items & standalone `Thread` panels.** Render
   expandable thread rows beneath parent rooms in the room tree; allow
   opening a thread directly into any centre tab group without opening
   the parent room; add `threads::OpenParentRoom`, `threads::SetPolicy`,
   `threads::TogglePin`, `threads::RenameLocal`, `threads::NewThread`.
3. **Phase 3 — Cross-room `ThreadInbox` & quick switcher `t:`.** Add
   `ViewKind::ThreadInbox` (`Following`, `Mentions`, `Other`), unread
   filter toggle, one-key triage actions, and quick-switcher prefix.
4. **Phase 4 — Delivery spike & MSC4360 / MSC4558 watch.** Measure
   unopened-room thread delivery on Synapse and Tuwunel; add capped room
   subscription keeping for `FollowAll` threads if needed; track
   MSC4306, MSC4308, MSC4360 and MSC4558 upstream.

## Candidate open questions

1. Should D53 be superseded so that an explicit manual `FollowAll` (and
   optionally automatic participated threads) emits desktop
   notifications locally on servers without MSC4306?
2. Should `FollowAll` on a thread break through a **muted** parent room
   by default (`threads.follow_overrides_mute = true`), or only through
   `mentions-only` rooms?
3. Should reacting to a message inside a thread auto-follow it by
   default (`false` recommended, or `watch_quiet`)?
4. What default `threads.sidebar_max_per_room` (5) and
   `threads.sidebar_inactive_days` (7) feel right before the sidebar
   gets noisy?
5. Should a `Muted` thread also suppress direct `@user` mentions inside
   that thread, or still ping on direct mentions?

## Sources

Checked **2026-12-08**:

- MSC4306 (*Thread Subscriptions*, open PR, updated 2026-07-15):
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4306>
- MSC4308 (*Thread Subscriptions extension to Sliding Sync*, open PR,
  updated 2026-10-01):
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4308>
- MSC4360 (*Sliding Sync threads extension*, open PR, updated
  2026-10-08):
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4360>
- MSC4558 (*Thread names*, open PR, updated 2026-11-01):
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4558>
- Element Web PR #32851
  (*Add cross-room thread panels to Threads Activity Centre*, merged
  2026-09-25): <https://github.com/element-hq/element-web/pull/32851>
- Tuwunel MSC compliance table (MSC4306/MSC4308 absent):
  <https://matrix-construct.github.io/tuwunel/development/compliance/msc.html>
- This Week in Matrix 2026-11-06 (Zendrite v3.7.0 MSC4306):
  <https://matrix.org/blog/2026/11/06/this-week-in-matrix-2026-11-06/>
- Locked sources: `matrix-sdk` 0.20.0
  (`src/client/thread_subscriptions.rs`), `matrix-sdk-base` 0.20.0
  (`src/store/`), `ruma-common` 0.21.0 (`src/push/condition.rs`).
- Local code: `crates/kyubi-core/src/thread_rules.rs`,
  `crates/kyubi-core/src/notify.rs`,
  `crates/kyubi-matrix/src/account/threads.rs`.
