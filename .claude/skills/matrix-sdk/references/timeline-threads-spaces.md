# Timelines, threads and spaces

The matrix-sdk-ui pieces an account's owner task holds for open views.
Source paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/`
unless they start with `matrix-sdk/`, read on 2026-11-28. Snippets are
adapted from that source and have **not been compiled**.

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

Set every option explicitly, whichever entry point is used.

```rust
// In the account's owner task, on an "open timeline" command. Not compiled.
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

Other builder options: `.with_date_divider_mode(..)` and
`.with_unable_to_decrypt_hook(..)`.

The filter is fixed at build. Changing which custom types a timeline
admits means closing and reopening it; the cost of reopening a large
room (re-pagination, event-cache reads) and whether the scroll position
can be restored by event ID are unmeasured.

## TimelineFocus

`TimelineFocus` (`timeline/mod.rs` L147–171):

| Variant | Typical use |
|---|---|
| `Live { hide_threaded_events }` | Room timeline. `true` when the client shows threads separately, so replies leave the main timeline. |
| `Event { target, num_context_events, thread_mode }` | Opening a permalink or search hit. `thread_mode` is `TimelineEventFocusThreadMode::ForceThread` or `Automatic { hide_threaded_events }` (L177–203). |
| `Thread { thread_id }` | A thread view. |
| `PinnedEvents` | The pins view. |

The focus and the Client's `ThreadingSupport` are independent switches.
`ThreadingSupport` governs read receipts and unread counts "on the base
SDK level"; a timeline's `hide_threaded_events` hides threaded events
and turns on threaded receipts for that timeline alone
(`matrix-sdk-base/src/client.rs` L179–190). Set both from the same
setting, so receipts and unread counts agree with what the views show.
`ThreadingSupport` is a builder input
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

A composed filter is `default_event_filter` OR "this event's kind, type
string and `msgtype` is claimed by an active feature". Keep the closure
thin: convert the event to plain facts and call the SDK default and the
project's decision function. "Unknown to ruma" depends on which ruma
features the build enables, so do not use it as a filter category.

## Items and VectorDiffs

```rust
// In the account's owner task. Not compiled.
let (initial, mut diffs) = timeline.subscribe().await;   // timeline/mod.rs L376
// initial: Vector<Arc<TimelineItem>>
// diffs:   Stream<Item = Vec<VectorDiff<Arc<TimelineItem>>>>, batched
// `to_row` stands for the conversion into a type the project owns.
let rows: Vector<Row> = initial.iter().map(|i| to_row(i)).collect();
while let Some(batch) = diffs.next().await {
    let batch: Vec<VectorDiff<Row>> =
        batch.into_iter().map(|d| d.map(|i| to_row(&i))).collect();
    // send `batch` to the UI, tagged with the view ID
}
```

- Keep `TimelineItem` out of the UI. Convert each one into an owned row
  type, because `TimelineItem::new` is `pub(crate)` (`timeline/item.rs`)
  and view tests need fakes. `VectorDiff::map` (eyeball-im 0.9.1,
  `src/vector.rs` L409) converts a diff without changing its shape.
- A useful row carries a stable ID, sender, timestamp, a content enum,
  the shield state, and the raw JSON for custom-type renderers.
- Send the initial rows once and then each batch, tagged with the view
  ID. The UI keeps its own mirror and applies the diffs in order.

What to read from the SDK item when converting it:

- `TimelineItem::kind()` / `as_event()` / `as_virtual()`
  (`timeline/item.rs` L62–79). Virtual items are `DateDivider(ts)`,
  `ReadMarker` and `TimelineStart` (`timeline/virtual_item.rs` L25–32).
- `TimelineItem::unique_id()` (L85) is the stable key across diffs. Use
  it as the row's ID and the UI list item ID, not the index.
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
  that arrived encrypted is untested.
- `MsgLikeKind::Poll` covers only the unstable
  `org.matrix.msc3381.poll.*` events; stable `m.poll.start` arrives as
  `Other`.
- `get_shield(strict)` (L444) returns the shield state and `forwarder()`
  (L336) the user who forwarded the key; details in
  [encryption.md](encryption.md#shields-and-provenance).

## Pagination

- `timeline.paginate_backwards(n)` (`timeline/pagination.rs` L32)
  returns `true` when the start of the timeline is reached.
- `paginate_forwards(n)` (L74) for an `Event`-focused timeline.
- Paginate only while the view is visible, and only through the view's
  own account. When to request a page is a decision over row IDs, the
  visible range and whether a request is in flight; the owner task only
  runs the request.

## Sending from a timeline

If the project has a send-as check, every send, edit, reply, reaction
and redaction below runs only with its permit for that (account, room).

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

Custom event types cannot use `Timeline::send`; they go through
`room.send_queue().send_raw(content, event_type)` (see
[custom-events-and-mscs.md](custom-events-and-mscs.md#sending)).

## Receipts

- `timeline.mark_as_read(receipt_type)` (`timeline/mod.rs` L1101) sends
  a receipt on the latest event. With no latest event on a live timeline
  it clears the room's unread flag instead (L1101–1112).
- `send_single_receipt(receipt_type, event_id)` (L967) and
  `send_multiple_receipts(Receipts)` (L1020) skip receipts that would
  not move the user's receipt forward.
- The receipt's thread comes from the focus (`controller/mod.rs` L183):
  `Thread(root)` in a thread timeline, `Main` in a threaded live
  timeline, otherwise `Unthreaded`. The low-level call is
  `Room::send_single_receipt(type, ReceiptThread, event_id)`
  (`matrix-sdk/src/room/mod.rs` L2285).
- `receipt_type` is
  `ruma::api::client::receipt::create_receipt::v3::ReceiptType`. Pass
  `ReadPrivate` unless the user chose public receipts, and send only
  from the one account that owns the focused view.

## Threads

**Status of the MSCs**, checked 2026-11-28: MSC3440 (threads), MSC3771
(threaded receipts) and MSC3773 (threaded notifications) are in spec
v1.4; MSC4306 and MSC4308 (thread subscriptions and their sliding-sync
extension) were in review, unstable flag `org.matrix.msc4306`
([MSC4306](https://github.com/matrix-org/matrix-spec-proposals/pull/4306)).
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

**Thread view.** A `TimelineFocus::Thread { thread_id }` timeline.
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
then. Synapse v1.166.0 shipped `msc4306_enabled` off by default
(`synapse/config/experimental.py`, checked 2026-11-28), so hide the
subscription UI when this returns false.

## Spaces

`matrix_sdk_ui::spaces::SpaceService` (`spaces/mod.rs`). Its constructor
is async: `SpaceService::new(client).await` (L156). One per account,
owned by the account's task.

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

Recommendations:

- Only the view's own account pages a hierarchy. Never page the same
  space through several accounts at once.
- Join a child with the `via` servers from its `m.space.child` event.
  Room version 12 room IDs carry no server name (MSC4291), so a server
  parsed from a room ID is never a fallback.
- Each account keeps its own `SpaceService`. A space joined by two
  accounts can be shown once, by room ID; the union of children and the
  power-level check for space edits are decisions over the child lists
  and power levels each account reports.
