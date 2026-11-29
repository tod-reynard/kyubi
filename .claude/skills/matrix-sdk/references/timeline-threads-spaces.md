# Timelines, threads and spaces

The matrix-sdk-ui pieces an account actor holds for open panels. Source
paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/`
unless they start with `matrix-sdk/`, read on 2026-11-28. Snippets are
adapted from that source and have **not been compiled**. The product
design for threads and spaces is in
[features-and-mscs.md](../../../../docs/features-and-mscs.md#threads);
this file is the SDK side.

Decision IDs (D4, D12, ...) refer to
[architecture.md](../../../../docs/architecture.md#decision-records) and
Q-numbers to
[open-questions.md](../../../../docs/open-questions.md).

## Contents

- [Opening a timeline](#opening-a-timeline)
- [TimelineFocus](#timelinefocus)
- [The event filter](#the-event-filter)
- [Items and VectorDiffs](#items-and-vectordiffs)
- [Pagination](#pagination)
- [Sending from a timeline](#sending-from-a-timeline)
- [Receipts](#receipts)
- [Threads](#threads)
- [Spaces](#spaces)

## Opening a timeline

Two entry points, with different defaults:

| Entry point | Focus | Receipt tracking | Where |
|---|---|---|---|
| `TimelineBuilder::new(&room)` | `Live { hide_threaded_events: false }` | `Disabled` | `timeline/builder.rs` L58–65; `timeline/controller/mod.rs` L273–281 |
| `room.timeline_builder()` (`RoomExt`) | same | `AllEvents` | `timeline/traits.rs` L80–83 |

kyubi sets every option explicitly, whichever entry point is used.

```rust
// In the account actor, on OpenTimeline { room_id, focus, filter }. Not compiled.
use matrix_sdk_ui::timeline::{TimelineBuilder, TimelineFocus, TimelineReadReceiptTracking};

let room = room_list.room(&room_id)?;
let timeline = TimelineBuilder::new(&room)
    .with_focus(focus)                                              // builder.rs L74
    .track_read_marker_and_receipts(TimelineReadReceiptTracking::AllEvents) // L106
    .event_filter(move |ev, rules| filter(ev, rules))                // L134
    .add_failed_to_parse(true)                                      // L148, the default
    .build()                                                        // L161
    .await?;
```

The filter is fixed at build. A change to the set of active feature
modules for the context closes and reopens the timeline
([features-and-mscs.md](../../../../docs/features-and-mscs.md#timeline-filter-composition));
what that costs is
[Q47](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).

## TimelineFocus

`TimelineFocus` (`timeline/mod.rs` L147–171):

| Variant | Use in kyubi |
|---|---|
| `Live { hide_threaded_events }` | Room timeline. `true` when the threads module is active for the context, so replies leave the main timeline. |
| `Event { target, num_context_events, thread_mode }` | Opening a permalink or search hit. `thread_mode` is `TimelineEventFocusThreadMode::ForceThread` or `Automatic { hide_threaded_events }` (L177–203). |
| `Thread { thread_id }` | A thread panel. |
| `PinnedEvents` | The pins view. |

The focus and the Client's `ThreadingSupport` are independent switches.
`ThreadingSupport` governs read receipts and unread counts "on the base
SDK level"; a timeline's `hide_threaded_events` hides threaded events
and turns on threaded receipts for that timeline alone
(`matrix-sdk-base/src/client.rs` L179–190). kyubi sets both from
`features.threads`, so receipts and unread counts agree with what the
panels show
([client-and-sync.md](client-and-sync.md#building-an-accounts-client)).

## The event filter

Signature (`timeline/builder.rs` L134–139):

```rust
F: Fn(&AnySyncTimelineEvent, &RoomVersionRules) -> bool + Send + Sync + 'static
```

- `matrix_sdk_ui::timeline::default_event_filter`
  (`timeline/controller/mod.rs` L293, re-exported at `timeline/mod.rs`
  L91) keeps all state events and the message-like types the SDK
  renders, and returns `false` for unknown message-like types and
  unknown `msgtype`s.
- The builder docs add that event types without a timeline-item
  representation "are not added no matter what the filter returns", and
  that `m.room.encrypted` cannot be filtered out (L130–133).
- Aggregations (reactions, edits, poll responses, beacons) are applied
  whatever the filter returns.

kyubi's composed filter is `default_event_filter` OR a `kyubi-core`
decision over the event's plain facts (kind, type string, `msgtype`) and
the claims of the modules active for the context. The closure only
converts the event and calls the SDK default and the core; the claims
and the deny list are the core's (D15). The terms are defined in
[features-and-mscs.md](../../../../docs/features-and-mscs.md#timeline-filter-composition).
The actor receives the composed closure with the `OpenTimeline` command
and does not build it.

## Items and VectorDiffs

```rust
// In the account actor. Not compiled.
let (initial, mut diffs) = timeline.subscribe().await;   // timeline/mod.rs L376
// initial: Vector<Arc<TimelineItem>>
// diffs:   Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>>, batched
// `to_row` stands for the actor's conversion into TimelineRow; the design has not named it.
let rows: Vector<TimelineRow> = initial.iter().map(|i| to_row(i)).collect();
while let Some(batch) = diffs.next().await {
    let batch: Vec<VectorDiff<TimelineRow>> =
        batch.into_iter().map(|d| d.map(|i| to_row(&i))).collect();
    // send `batch` to the UI, tagged with the panel ID
}
```

- The UI never sees a `TimelineItem`. The actor converts each one into a
  kyubi-owned `TimelineRow` (the glossary's **row**), because
  `TimelineItem::new` is `pub(crate)` (`timeline/item.rs`) and view
  tests need fakes. `VectorDiff::map` (eyeball-im 0.9.1, `src/vector.rs`
  L409) converts a diff without changing its shape.
- The proposed fields of a row are in
  [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md): stable ID,
  sender, timestamp, a content enum, shield state, and the raw JSON for
  feature renderers. The conversion is a boundary conversion, so it
  lives in `kyubi-matrix`. Choosing a renderer for a row is a
  `kyubi-core` decision
  ([features-and-mscs.md, Renderer registry](../../../../docs/features-and-mscs.md#renderer-registry)).
- The actor sends the initial rows once and then each batch, tagged with
  the panel ID. The UI keeps its own mirror and applies the diffs in
  order; the gpui skill covers applying them to a `ListState`.

What the actor reads from the SDK item when it converts it:

- `TimelineItem::kind()` / `as_event()` / `as_virtual()`
  (`timeline/item.rs` L62–79). Virtual items are `DateDivider(ts)`,
  `ReadMarker` and `TimelineStart` (`timeline/virtual_item.rs` L25–32).
- `TimelineItem::unique_id()` (L85) is the stable key across diffs. It
  becomes the row's stable ID, which the UI uses as the list item ID,
  not the index.
- `EventTimelineItem::content()` (`timeline/event_item/mod.rs` L349)
  returns `TimelineItemContent`: `MsgLike`, `MembershipChange`,
  `ProfileChange`, `OtherState`, `FailedToParseMessageLike`,
  `FailedToParseState`, and the call variants
  (`event_item/content/mod.rs` L96). `MsgLikeKind` is `Message`,
  `Sticker`, `Poll`, `Redacted`, `UnableToDecrypt`, `Other`,
  `LiveLocation` (`event_item/content/msg_like.rs`).
- `original_json()` / `latest_json()` (L516, L533) carry the raw event,
  which is the only way to read a custom type's content. Both are `None`
  for a local echo. Whether they hold the decrypted event for an item
  that arrived encrypted is
  [Q48](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
- `MsgLikeKind::Poll` covers only the unstable
  `org.matrix.msc3381.poll.*` events; stable `m.poll.start` arrives as
  `Other`
  ([Q63](../../../../docs/open-questions.md#waiting-on-upstream)).
- `get_shield(strict)` (L444) and `forwarder()` (L336): see
  [encryption.md](encryption.md#shields-and-provenance).

## Pagination

- `timeline.paginate_backwards(n)` (`timeline/pagination.rs` L32)
  returns `true` when the start of the timeline is reached.
- `paginate_forwards(n)` (L74) for an `Event`-focused timeline.
- Paginate only while the panel is visible, and only through the panel's
  own account (D11). When to request a page (the back-pagination
  trigger) is a `kyubi-core` decision over row IDs, the visible range
  and whether a request is in flight
  ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md)); the actor
  only runs the request.

## Sending from a timeline

Every send, edit, reply, reaction and redaction below runs only with the
send permit that `kyubi-core`'s send-as check returns for that (account,
room), taken by value
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)).

Calls that go through the room's send queue get a local echo at once,
and their failures show in the item's send state. Not every call does:

| Call | Where | Send queue |
|---|---|---|
| `send(AnyMessageLikeEventContent)` | `timeline/mod.rs` L408 | yes. In a `Thread` focus, a relation-less room message becomes a thread reply with the spec's fallback (doc L398–402). |
| `send_reply(RoomMessageEventContentWithoutRelation, OwnedEventId)` | L496 | yes, through `send` (L506) |
| `edit(&TimelineEventItemId, EditedContent)` | L602 | yes: a remote item's edit goes through `send` (L619); a local echo is edited in the queue |
| `toggle_reaction(&TimelineEventItemId, &str)` | L690 | on a local echo through its send handle (`controller/mod.rs` L611–616); the remote path was not checked |
| `send_attachment(source, Mime, AttachmentConfig)` | L736 | **no by default**: `SendAttachment` starts with `use_send_queue: false`; `.use_send_queue()` is marked experimental (`timeline/futures.rs` L36, L40–49) |
| `redact(..)` | L806 | yes for a remote item (`send_queue().redact`, L817–820); a local echo is aborted instead |
| `retry_send(..)`, `abort_send(..)` | L849, L866 | act on queued sends |

Custom event types cannot use `Timeline::send`; see
[custom-events-and-mscs.md](custom-events-and-mscs.md#sending).

## Receipts

- `timeline.mark_as_read(receipt_type)` (`timeline/mod.rs` L1101) sends
  a receipt on the latest event. With no latest event on a live timeline
  it clears the room's unread flag instead (L1101–1112).
- `send_single_receipt(receipt_type, event_id)` (L967) and
  `send_multiple_receipts(Receipts)` (L1020) skip receipts that would
  not move the user's receipt forward.
- The receipt's thread comes from the focus: `Thread(root)` in a thread
  timeline, `Main` in a threaded live timeline, otherwise `Unthreaded`
  ([research/matrix-sdk.md §3](../../../../docs/research/matrix-sdk.md)).
- `receipt_type` is
  `ruma::api::client::receipt::create_receipt::v3::ReceiptType`. kyubi
  passes `ReadPrivate` unless `privacy.receipts.public` resolves true,
  and calls it only from the account `kyubi-core` names for the focused
  panel (D11, D15). The actor asks; it does not compare focus itself.

## Threads

**Status of the MSCs** (from
[research/prior-art.md](../../../../docs/research/prior-art.md)):
MSC3440, MSC3771, MSC3773 are in spec v1.4; MSC4306 and MSC4308
(subscriptions) are in review, unstable flag `org.matrix.msc4306`.
Recheck before relying on it.

**Thread list.** `ThreadListService`
(`timeline/thread_list_service.rs`), created with
`ThreadListService::new(room)` (L172) or `room.thread_list_service()`
(`RoomExt`, `timeline/traits.rs` L72, L94).

```rust
// Not compiled.
let threads = room.thread_list_service();
let (items, mut updates) = threads.subscribe_to_items_updates(); // L239, Vector + batched VectorDiffs
threads.paginate().await?;                                       // L252; no-op while loading or at the end
let state = threads.subscribe_to_pagination_state_updates();     // L226
```

`ThreadListItem` (L47): `root_event`, `latest_event: Option<..>`,
`num_replies: u32`. `ThreadListItemEvent` carries `event_id`,
`timestamp`, `sender` and content for rendering (L68). `reset()` (L308)
clears and restarts. It wraps `Room::list_threads(ListThreadsOptions)`
(`matrix-sdk/src/room/mod.rs` L4548).

**Thread panel.** A `TimelineFocus::Thread { thread_id }` timeline.
Receipts from it are threaded automatically.

**Subscriptions (MSC4306).** On `matrix_sdk::Room`
(`matrix-sdk/src/room/mod.rs`):

- `subscribe_thread(root: OwnedEventId, automatic: Option<OwnedEventId>)`
  L4605
- `subscribe_thread_if_needed(&root, automatic)` L4664; call it with the
  reply's event ID as `automatic` after sending a reply
- `unsubscribe_thread(root)` L4694
- `fetch_thread_subscription(..)` L4737

`Client::enabled_thread_subscriptions()` (`matrix-sdk/src/client/mod.rs`
L4267) is true only when the Client was built with
`with_subscriptions: true` *and* the server advertises
`org.matrix.msc4306`. `RoomListService` adds the MSC4308 extension only
then. Synapse ships it off by default
([research/matrix-sdk.md §4](../../../../docs/research/matrix-sdk.md)),
so the subscription UI is hidden when this returns false.

## Spaces

`matrix_sdk_ui::spaces::SpaceService` (`spaces/mod.rs`). Its constructor
is async: `SpaceService::new(client).await` (L156). One per account,
owned by the actor.

| Call | Line | Returns |
|---|---|---|
| `subscribe_to_top_level_joined_spaces()` | L215 | `(Vector<SpaceRoom>, batched VectorDiff stream)` |
| `top_level_joined_spaces()` | L229 | `Vec<SpaceRoom>` |
| `space_filters()` / `subscribe_to_space_filters()` | L287 / L302 | `SpaceFilter` list for room-list filtering |
| `editable_spaces()` | L313 | spaces where the user may add children |
| `space_room_list(space_id)` | L337 | `SpaceRoomList` |
| `joined_parents_of_child(&id)`, `top_level_ancestors_of(&id)` | L342, L397 | |
| `add_child_to_space(child_id, space_id)` | L441 | note the argument order: child first |
| `remove_child_from_space(child_id, space_id)` | L478 | |
| `leave_space(&space_id)` | L544 | `LeaveSpaceHandle`, which lists children to leave too |

`SpaceFilter` (L779–791) has `space_room`, `level` (0 or 1 only) and
`descendants`: direct children for a top-level space, all descendants
for a first-level one. Feed `descendants` to `new_filter_identifiers` on
that same account's room list.

`SpaceRoomList` (`spaces/room_list.rs`) pages
`/v1/rooms/{roomId}/hierarchy`: `paginate()` L264, `rooms()` L251,
`subscribe_to_room_updates()` L256, `pagination_state()` L239 and its
subscriber L244, `reset()` L381.

Rules that come from the design, not the SDK:

- Only the panel's own account pages a hierarchy. Never page the same
  space through several accounts (D11;
  [features-and-mscs.md](../../../../docs/features-and-mscs.md#spaces)).
- Join a child with the `via` servers from its `m.space.child` event.
  Room version 12 room IDs carry no server name (MSC4291), so a server
  parsed from a room ID is never a fallback.
- Each account keeps its own `SpaceService`. A space joined by two
  accounts appears once, by room ID. The union of children and the
  power-level check for space edits are `kyubi-core` decisions (D15)
  over the child lists and power levels each actor reports
  ([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#spaces-across-accounts)).
