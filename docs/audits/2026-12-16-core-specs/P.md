# Batch P: components 26 (poll tally), 27 (thread rules), 34 (announcements)

Audited at b8a11795, by reading and reasoning only: no build, no Verus,
no test.

## Coverage

| File | Public functions read (contract, spec functions, lemma statements, body) |
|---|---|
| `poll.rs` | `may_end`, `results_visible`, `tally`, `next_ballot`, `vote_ballot`, `check_poll_draft` |
| `poll/retry.rs` | `BackfillWatch::{begun, standing, run, ended, due, voted, returned, back_due}`, `sync_returned` |
| `thread_rules.rs` | `treated_as_subscribed`, `thread_badge`, `room_badge`, `reply_notifies`, `listed`, `subscription_offered`, `next_unread` |
| `thread_rules/wait.rs` | `UnreadWait::{none, waits, pressed, looked}` |
| `announce.rs` | `Announcer::{start, step, waiting}`, `politeness` |
| `announce/rows.rs` | `new_messages` |
| `announce/failed.rs` | `newly_failed` |

Not covered: none of the public functions. Long proof bodies were
skipped, as the brief allows.

Shell callers read: `kyubi-matrix`
`account/{polls,poll_start,threads,rows}.rs`, parts of
`account/actor.rs` and `actor/state.rs`; `kyubi-ui`
`workspace/{announcer,labels,threads,poll_dialog}.rs` and parts of
`notifier.rs`; `kyubi-feature-polls`. No shell caller exists yet for
`sync_returned`, `returned`, `back_due`, `UnreadWait` and
`newly_failed`.

Files with no finding in their own contract: `poll.rs`,
`announce/failed.rs`, `thread_rules.rs` (P-9 is a question about its
design). Findings marked "shell" are a right contract fed a wrong fact,
or its answer wrongly carried out.

## Findings

### P-1. WRONG. A network loss is never `Offline`, so `sync_returned` never answers `true`

- **Function:** `sync_returned`,
  `crates/kyubi-core/src/poll/retry.rs:555` (`spec_sync_returned`, line
  194). The fact comes from `report_of`,
  `crates/kyubi-matrix/src/account/actor/state.rs:59` (shell).
- **Design:** D80, `docs/architecture.md`: a failed back-fill is asked
  for again "also when the account's sync comes back after it was
  offline (Q179)". D73, same file: "`SyncService`'s offline mode is not
  used."
- **Outside fact:** matrix-sdk-ui 0.20.0, `sync_service.rs`, on
  `State::Offline`: "This state will only be entered if the
  `SyncService` has been built with the
  `SyncServiceBuilder::with_offline_mode` setting." Without it, a sync
  that ends on any error, a network error included, sets `State::Error`.
  kyubi builds the service without it (`account/actor.rs:1071`), and
  `report_of` maps `Error(_)` to `SyncReport::Error` whatever the error
  is.
- **Input:** the network drops and comes back, and the service is
  started again. The states are `Syncing`, `Error`, `Syncing`.
  `sync_returned(Error, Syncing)` is `false` by contract, and
  `lemma_pl26_a_return_gives_a_wait` states it in values.
- **Wanted:** a return, so each incomplete poll gets its wait. As the
  facts stand, PL-26 to PL-28 can never act. A poll whose five retries
  were spent during the outage stays failed until the user votes.
- **Also:** for a `tor` account whose helper restarts, the states are
  `Offline` or `Syncing`, then `WaitingForTor`, `Starting`, `Syncing`
  (`spec_after_bridge`). `sync_phase` gives `Starting` for the two in
  the middle, so the last state before `Syncing` is not `Offline`. Two
  adjacent states cannot show this return, even if `Offline` is reported
  correctly.
- **Wrong body:** none; values settle it.
- **Confidence:** high on the SDK fact and the contract. The function
  has no caller yet and nothing restarts a failed sync yet, so no user
  meets it today.
- **Known:** no. Near it: Q286 reading (1) calls a return "sync running
  again after it stopped on a network error", Q72 and D73 keep offline
  mode off, and TODO.md (timed delays) says nothing restarts a failed
  sync. None says that the SDK then reports a network loss as `Error`,
  and TODO.md's shell step (ask `sync_returned` beside `refresh_due`)
  would build the fault in.

### P-2. WRONG. A new message is not announced while one of the account's own messages is unsent

- **Function:** `new_messages`,
  `crates/kyubi-core/src/announce/rows.rs:136` (`spec_adds_at_end`,
  AN-9).
- **Design:** `docs/ui-and-keyboard.md`, Live regions: "New messages are
  announced politely only for the focused panel's room, coalesced ("3
  new messages from Alice"), at most once every 2 seconds."
- **Outside fact:** matrix-sdk-ui 0.20.0, `timeline/event_handler.rs`,
  `add_item`, `TimelineItemPosition::End`. A new remote event goes after
  the latest remote event, with "*push back* when the new item is
  inserted after all items", and "*insert* otherwise". Local echoes come
  after it (`push_local`: "A `Local` is always the last item"). So with
  any local echo present, a newly synced message arrives as
  `VectorDiff::Insert`. verification.md lists the opposite under Not
  proved: "matrix-sdk-ui's timeline adds a newly received event by a
  push at the back or an append".
- **Input:** `held = Some(21)`, the last row a local echo in state
  `Failed`. Alice's message arrives as `batch = [Insert]`,
  `rows = [{diff: 0, shows: Message, own: false, origin: Remote, sender: Some(5)}]`.
  The contract forces `[]`: nothing is announced.
- **Wanted:** "New message from Alice". A failed send keeps its row
  until it is resent or discarded, so one failed message silences the
  room for that whole time. A message still being sent does the same for
  its round trip, which is common in a live conversation.
- **Wrong body:** none; the contract forces the wrong answer. The inputs
  cannot tell this insert from a back-paginated one. The rule needs to
  know whether only local echoes follow the row.
- **Confidence:** high (SDK source read, not run).
- **Known:** no.

### P-3. WRONG (shell). The room list badge leaves every thread out

- **Function:** `room_badge`,
  `crates/kyubi-core/src/thread_rules.rs:548`, called by `entry_badge`,
  `crates/kyubi-ui/src/workspace/labels.rs:66`, with `&[]` for the
  threads.
- **Design:** `docs/features-and-mscs.md`, Threads: "The room list badge
  is the main timeline's count plus subscribed threads' counts. Mentions
  in any thread always count."
- **Outside fact:** matrix-sdk 0.20.0,
  `event_cache/caches/read_receipts.rs`:
  `RoomReadReceiptEventFilter::filter` drops in-thread events from the
  room's own counts when threading support is on, which kyubi sets from
  the account's threading setting (`account.rs:574`). So
  `num_unread_mentions` then holds no thread mention.
- **Input:** a room with nothing unread in the main timeline and one
  thread with one unread mention. The call gives unread `false`, count
  0, mentions 0. `room_badge` with that thread gives mentions 1.
- **Wanted:** the mention shown in the room list. Only the thread-list
  panel passes thread facts (`workspace/threads.rs:2336`, `:2550`). The
  window's badge total reads the same `highlights`
  (`workspace/notifier.rs:437`) and misses the mention too.
- **Wrong body:** none.
- **Confidence:** high.
- **Known:** yes, in part. TODO.md, "Threads: the rest of the module":
  "Not planned for the first release (the owner, 2026-12-06): the room
  list's badge with thread counts (TH-6, TH-7)". The design sentence
  still says otherwise, and the item does not say that a mention in a
  thread shows nowhere in the room list or the window title.

### P-4. WRONG (shell). A vote can read relations older than the notes it reads beside them

- **Function:** `vote_ballot`, `crates/kyubi-core/src/poll.rs:1272`. Its
  facts come from `PollWatch::vote`,
  `crates/kyubi-matrix/src/account/polls.rs:782`.
- **Design:** D67, `docs/architecture.md`: "a second toggle before the
  server's echo keeps the first one's answer", because "dropping a quick
  second toggle's first answer, or voting over a ballot that may miss an
  earlier answer, both send a ballot the user did not mean."
- **Input 1, the echo:** a poll of two selections, the first toggle
  (answer A) sent. Its echo arrives. `keep` (line 1717) drops the queued
  note and stores the response under the lock, but `entry.published`
  changes only when `publish` (line 1798) has awaited
  `room.power_levels()`. The user toggles B in between. `vote` reads
  `queued = []` and relations without A. The contract rightly gives
  `Ok([B])`. Wanted: `[A, B]`.
- **Input 2, the back-fill:** the same order in `Aggregator::outcome`
  (line 1630). `take_end` sets the watch to `Complete` before `publish`
  runs. A vote in between reads `Complete` beside the relations
  published before the back-fill ended, or none, so it sends a ballot
  without the account's earlier answers, and may vote on a poll whose
  end event is held but not published.
- **Wrong body:** none.
- **Confidence:** high that the order is so and that the vote path runs
  on another task. The window is short (one await on the state store).
  Not reproduced.
- **Known:** no.

### P-5. WRONG (shell). Two equal announcements in a row are spoken once

- **Function:** `Announcer::step`,
  `crates/kyubi-core/src/announce.rs:417`. Its answer is written by
  `step_announcer`, `crates/kyubi-ui/src/workspace/announcer.rs:287`.
- **Design:** `docs/ui-and-keyboard.md`, Live regions: "New messages are
  announced politely ... at most once every 2 seconds."
- **Outside fact:** accesskit_windows 0.34.0 (the locked version),
  `adapter.rs`, `node_updated`: for a live region already in the tree,
  `UIA_LiveRegionChangedEventId` is raised only when the live setting or
  the name changed. accesskit_consumer 0.38.0 skips a node whose data is
  equal.
- **Input:** Alice sends one message, and another 10 s later. Both steps
  say `Messages { count: 1, sender: Some(Alice) }`, and both texts are
  "New message from Alice". The node does not change, so no event is
  raised for the second.
- **Wanted:** both spoken. One person writing one message at a time is
  the usual case. Three failed sends in a row, each "Message not sent",
  would do the same once they are fed (§34's reading is "three failed
  sends are three announcements").
- **Wrong body:** none. The core's answer does not say that it repeats
  the last one, and the shell does not handle it.
- **Confidence:** medium-high for Windows (adapter source read, no
  screen reader run). Other platforms' adapters were not read.
- **Known:** no. TODO.md, the announcer item, lists the readings of §34
  but not this.

### P-6. WRONG (shell). "Replied in" is learnt only from a thread's latest reply

- **Function:** `treated_as_subscribed`,
  `crates/kyubi-core/src/thread_rules.rs:383`, and `listed`, line 652.
  `participated` and `mentioned` come from `read_info`,
  `crates/kyubi-matrix/src/account/threads.rs:1207`.
- **Design:** D53, `docs/architecture.md`: "kyubi treats a thread as the
  user's own when the user started it, replied in it, or was mentioned
  in it at any time."
- **Input:** no thread subscriptions. Alice started a thread, the user
  replied in it from a phone while kyubi was not running, and Bob
  replied later. The main timeline reads only the summary's latest event
  (line 1128), and the thread list only the latest reply. That is Bob's,
  so `participated = false`. The core then gives "not subscribed": no
  full count, and not under `Mine`.
- **Wanted:** the user's own thread. Opening the thread corrects it if
  the reply is loaded, and the memory keeps it from then on. A mention
  that was read on another device before kyubi read the thread's facts
  is missed in the same way: `mentioned` is `counts.mentions > 0` at
  that moment.
- **Wrong body:** none. The server's bundled `current_user_participated`
  is not read anywhere in kyubi.
- **Confidence:** medium-high.
- **Known:** yes. TODO.md, "Threads: the rest of the module":
  `participated` comes from the root, the latest reply, replies sent
  through kyubi and those seen in an open thread, and
  `current_user_participated` is not read "because `ThreadListService`
  does not pass it on". The item does not set this against D53's "at any
  time". The missed mention is not in it.

### P-7. WEAK (shell). A back-fill with undecryptable events counts as complete

- **Function:** `vote_ballot`, `crates/kyubi-core/src/poll.rs:1272`, and
  `BackfillWatch::ended`, `poll/retry.rs:435`. `ok` comes from
  `backfill`, `crates/kyubi-matrix/src/account/polls.rs:1760`.
- **Design:** D67 refuses a vote so as not to vote "over a ballot that
  may miss an earlier answer". MSC3381: "Clients are encouraged to tell
  users when there's a possibility that not all responses are known,
  potentially impacting the results, such as where related events are
  undecryptable."
- **Input:** an encrypted room on a new device. `/relations` returns the
  account's earlier response as an `m.room.encrypted` event that cannot
  be decrypted. `parse_related` gives `None`, the loop goes on, and `ok`
  stays `true`. The watch is `Complete`, the view does not say that
  responses may be missing, and a toggle of B sends `[B]`, which
  replaces the earlier `[A]`.
- **Wanted:** the poll shown as possibly incomplete. Whether the vote is
  also refused is the owner's choice, since the events may stay
  undecryptable for good. `Backfill` has no case for "every page, some
  unreadable".
- **Wrong body:** none.
- **Confidence:** medium-high. Not checked: whether a later decryption
  reaches the aggregator's live handler.
- **Known:** no.

### P-8. WEAK (shell). A failure can be replaced by a polite text before a screen reader sees it

- **Function:** `Announcer::step`,
  `crates/kyubi-core/src/announce.rs:417` (AN-7: "the wake time it names
  may be zero").
- **Design:** `docs/ui-and-keyboard.md`, Live regions: "Send failures
  and Tor connection loss for the focused panel's account are
  assertive."
- **Input:** the last polite announcement was at 0 ms. At 5000 ms one
  turn handles `SendFailed` and then Alice's message. The first step
  says `SendFailed`. The second finds a polite one due and says
  `Messages`. The shell has one node and keeps only the last text, so
  the next frame holds "New message from Alice", polite. With messages
  waiting, `wake_in_ms = Some(0)` can do the same.
- **Wanted:** the failure is spoken. The spec sets no distance between
  an assertive announcement and a polite one after it, and tells the
  caller nothing.
- **Wrong body:** none.
- **Confidence:** medium on the mechanism. It cannot happen yet: the
  shell feeds no failures.
- **Known:** no.

### P-9. DOUBT. `threads.notify = all` does nothing where thread subscriptions are used

- **Function:** `reply_notifies`,
  `crates/kyubi-core/src/thread_rules.rs:621`.
- **Design:** `docs/configuration.md`: "which thread replies may
  notify", with the value `all`. `docs/features-and-mscs.md`: "A thread
  reply notifies only when the user is subscribed or mentioned", and,
  for the fallback only, "or `threads.notify` is `all`".
- **Input:** a server with MSC4306, `threads.notify = all`, a reply in
  an unsubscribed thread that mentions nobody. MSC4306's push rules say
  do not notify, so `push_notify = false` and the answer is `false`, as
  under `subscribed`.
- **Question:** on such a server `all` and `subscribed` give the same
  result, and nothing in the settings says so. verification.md notes it
  only under Not proved. Should `all` go past the push rules, be hidden
  there, or be described so?
- **Confidence:** medium.
- **Known:** no (a sentence under Not proved in verification.md §27
  only).

### P-10. DOUBT. Which arrivals are "new messages"

- **Function:** `new_messages`,
  `crates/kyubi-core/src/announce/rows.rs:136`.
- **Design:** only "New messages are announced politely only for the
  focused panel's room". It does not say what counts as a message here.
- **Inputs the contract keeps silent:**
  1. A message that arrives before its key. The row is added as
     `Undecryptable` and becomes a message by a `Set`. It is announced
     neither time. In encrypted rooms this is an ordinary event.
  2. Messages that come with a limited sync, for example after a short
     loss of the network. The event cache then reduces the room to its
     last chunk (matrix-sdk 0.20.0,
     `event_cache/caches/room/state.rs:664`), so the batch should
     replace the list, and nothing is announced of the messages missed.
  3. A poll, a sticker, a location share (`Typed`), or a message of a
     type the SDK does not know (`UnknownMsgType`).
  4. The first message in an empty room.
- **Question:** should 1 and 2 be announced, and is a poll or a sticker
  a message? verification.md gives 3, 4 and the undecryptable row itself
  "for the owner to confirm", but says nothing of the later decryption
  or of a limited sync.
- **Confidence:** high that the contract keeps them silent; medium for
  how case 2 arrives, which was not traced through the timeline.
- **Known:** in part. TODO.md, "Review what the M6 F7 run wrote", lists
  the undecryptable event, the poll and the empty room. The later
  decryption and the limited sync are not in it.

### P-11. DOUBT. Replies in a focused thread panel are not announced

- **Function:** `Announcer::step`,
  `crates/kyubi-core/src/announce.rs:417`. Its `focus` comes from
  `announce_focus` and its events from `added_rows`,
  `crates/kyubi-ui/src/workspace/announcer.rs` (shell).
- **Design:** "New messages are announced politely only for the focused
  panel's room". It does not mention thread panels.
- **Input:** a thread panel is focused, and Alice replies in that
  thread. `focus` is the thread's room, so the room's main-timeline
  messages are announced. The reply is not: `added_rows` hears
  `AccountEvent::Timeline` only, and with threading on the main timeline
  holds no thread replies. The user hears what is not on the panel and
  not what is.
- **Question:** what should a focused thread panel announce: its own
  replies, the room's, or both?
- **Confidence:** medium-high.
- **Known:** no.

### P-12. DOUBT. A press after a failed first page says that no other thread is unread

- **Function:** `UnreadWait::pressed`,
  `crates/kyubi-core/src/thread_rules/wait.rs:273`
  (`spec_unread_press`).
- **Design:** it says what a failed list does to a move that waits, and
  nothing of a press after the failure.
- **Input:**
  `list = { held: true, first_page_ended: true, failed: true }`,
  `marks = []`. The answer is `Nothing`, shown as "No other unread
  thread". The list never loaded, so kyubi does not know that. The next
  press says it again, and nothing asks for the list again.
- **Question:** should the press say that the list could not be loaded,
  or ask for it again?
- **Confidence:** high on the behaviour; the reading is written in
  verification.md §27.
- **Known:** yes, Q320 ("a press once the first page has ended is
  answered from what the list holds, also after a failed later page").
  Q320 names a later page only; the first page failing is in
  verification.md §27, reading 2.

### P-13. DOUBT (shell). An invalid latest response lets an older vote count

- **Function:** `tally`, `crates/kyubi-core/src/poll.rs:955`. Its
  responses come from `parse_related`,
  `crates/kyubi-matrix/src/account/polls.rs:496`.
- **Design:** MSC3381: "Only a user's most recent vote (by
  `origin_server_ts`) is accepted, even if that event is invalid."
- **Input:** Bob votes A at time 1, then sends a response without
  selections, or with selections that are no list of strings, at time 2.
  `parse_related` drops the second, so `tally` counts A. Read literally,
  the MSC leaves Bob with no vote.
- **Question:** follow the MSC's words, or ruma, which also refuses such
  content? No ordinary client should send one.
- **Confidence:** low-medium.
- **Known:** no.

## Considered and dropped

### Design silent: for the owner, though the choice seems fine

- `check_poll_draft` finds a text blank by ASCII white space only, so a
  question of one no-break space is sent.
- `check_poll_draft` allows two answers with the same text, and refuses
  `max_selections` above the number of answers.
- `may_end` and `tally` judge an end event by the sender's power now,
  not at the time of the event.
- An `Unknown` subscription under `threads.notify = subscribed` does not
  notify; the SDK's store should normally hold the answer.
- A send that fails, is resent and fails again in one batch is heard
  once; a row held as failed that one batch resends and fails is heard
  (Q317).
- Messages that waited for a room are dropped when the focus leaves it,
  and messages that came before the focus moved to their room are never
  announced (written as a reading in §34).
- What counts as a lost Tor connection: no function exists, and §34 says
  so.
- What a queued response stands for when its cancellation was missed
  (Q319); nothing cancels one today.
- Number, width and reset of the back-fill retries, and no cap on
  requests when many polls retry after one return (Q179, Q286).
- The order in which `looked` drops a move, and the silent drop when no
  list is held (Q320).

### Dropped

- `tally` differs from ruma on a timestamp of 0: documented, and
  harmless.
- A ballot with an unknown answer is spoiled before it is cut to
  `max_selections`: agrees with ruma and the MSC.
- `max_selections = 0` gives empty ballots: ruma does the same, and the
  MSC requires at least 1.
- A full ballot is refused and a single selection is replaced: the
  owner's answer to Q149.
- A queued response that can never be sent stays the vote's start: D67's
  literal words.
- `listed` shows under `Mine` a thread the user replied in and then
  unsubscribed from: the design says "subscribed or participated".
- `back_due` while a back-fill runs asks nothing: that back-fill is the
  ask.
- A clock that goes back makes no polite announcement due: the shell's
  clock is an `Instant`.
- The row count given to `new_messages`: `workspace.rs:4000` reads it
  before the batch is applied, as the contract wants.
- Steps on focus moves and at the wake time: `update_announcer` runs on
  every frame, and each step replaces the timer.
- `newly_failed` hears nothing of a row that arrives failed: follows
  from "became failed"; its contract, its literal clauses and its cases
  in values agree.
- A redaction handled live before the back-fill page that brings the
  event it redacts leaves the redacted response counted: needs a page
  already in flight, so too narrow to report alone.
- An empty `/relations` page that still carries a token ends the
  back-fill as complete: I know of no server that sends one here.
- The creator key `0` for a row without a sender in the poll view: a
  poll row always has a sender.
- PL-26's planned mutants are printed in verification.md §26, so I saw
  them while reading that section. P-1 does not rest on them.
