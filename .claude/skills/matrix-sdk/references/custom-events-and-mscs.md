# Custom events and MSCs

How to define, send, receive and gate event types that the SDK does not
render itself, for example in a feature module implementing an MSC. SDK
paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`.
ruma facts were read in the crates.io sources of `ruma` 0.18.0,
`ruma-macros` 0.20.3 (the exact version `ruma-events` 0.36.0 pins),
`ruma-common` 0.21.0 and `ruma-client-api` 0.26.0, on 2026-11-28.
Snippets have **not been compiled**.

## Contents

- [Before writing a module](#before-writing-a-module)
- [Content types with the EventContent derive](#content-types-with-the-eventcontent-derive)
- [ruma unstable features](#ruma-unstable-features)
- [Sending](#sending)
- [Receiving](#receiving)
- [Gating on the server](#gating-on-the-server)
- [Tests](#tests)

## Before writing a module

1. Read the MSC at a specific commit in
   [matrix-spec-proposals](https://github.com/matrix-org/matrix-spec-proposals)
   and its state on
   [spec.matrix.org/proposals](https://spec.matrix.org/proposals/). If
   it is in a released spec version, read that version's text instead.
   Record the source of every identifier in the module.
2. Collect the full identifier set for each tier (stable, `.stable`
   flag, unstable): event types, content keys, endpoint paths,
   account-data types, the `/versions` flags (`org.matrix.mscNNNN` and
   `org.matrix.mscNNNN.stable`), and any `/capabilities` key. Unstable
   MSCs often rename content keys as well as types. Use the MSC's own
   identifiers. A client-specific event type, account-data type or
   unstable identifier names the client on the wire (gotcha 33); where
   privacy matters, send none by default.
3. Check whether ruma already has the types behind an `unstable-mscNNNN`
   feature (`ruma-0.18.0/Cargo.toml`), and whether matrix-sdk-ui already
   renders or aggregates them. Where ruma lacks them, define your own
   `EventContent` types. MatrixRTC was such a case at ruma-events 0.36:
   it has only `m.rtc.notification` and `m.rtc.decline`, not
   `m.rtc.member`, `m.rtc.slot` or `m.rtc.encryption_key`.
4. Follow the project's own checklist for adding a feature, if it has
   one.

## Content types with the EventContent derive

The derive's documentation is in `ruma-macros-0.20.3/src/lib.rs`
L200–380.

```rust
// Adapted from matrix-rust-sdk examples/custom_events/src/main.rs. Not compiled.
use matrix_sdk::ruma::events::macros::EventContent;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "org.example.mscNNNN.foo", kind = MessageLike)]
pub struct FooEventContent {
    pub body: String,
}
```

Container attributes (`#[ruma_event(..)]`):

| Attribute | Meaning |
|---|---|
| `type = ".."` | Required. The type used for serialization and as the static `TYPE`. Account-data kinds may end in `.*` with a `type_fragment` field. |
| `kind = ..` | Required. `MessageLike`, `State`, `GlobalAccountData`, `RoomAccountData` (or both with `+`), `ToDevice`, `EphemeralRoom`. |
| `alias = ".."` | "An alternate `type` for the event, used during deserialization", usually the other of a stable/unstable pair (L330–333). |
| `state_key = T` | Required for `State`: `String`, `EmptyStateKey` or an ID type. |
| `custom_redacted`, `custom_possibly_redacted` | Supply the redacted types yourself. |
| `without_relation` | Also generate `FooEventContentWithoutRelation`. |

Field attributes: `skip_redaction`, `type_fragment`.

The derive generates `FooEvent`, `SyncFooEvent`, `OriginalSyncFooEvent`,
`RedactedFooEventContent` and the others listed at L256–282. The struct
name must end in `EventContent`. Generated types are `#[non_exhaustive]`
unless the cfg `ruma_unstable_exhaustive_types` is set (L248–254); leave
it unset.

**Stable and unstable names.** `alias` helps only deserialization: a
value always serializes with `type`, and the SDK's typed event handlers
match only `type` (see [Receiving](#receiving)). Two patterns, both used
by ruma:

- Same content shape under both names: one struct with `alias`. Send
  with an explicit type string chosen by the resolved tier.
- Different content shapes (renamed keys): two structs, one per shape,
  as ruma does for `m.poll.start` and `org.matrix.msc3381.poll.start`.

## ruma unstable features

- ruma 0.18 has about a hundred `unstable-mscNNNN` Cargo features.
  Enable what a module needs in its own `Cargo.toml` against the
  workspace `ruma`.
- matrix-sdk enables many already (its workspace `ruma` dependency, root
  `Cargo.toml` L71, and `crates/matrix-sdk/Cargo.toml` L153). At 0.20.0
  the workspace enables
  `unstable-msc1763/3230/3401/3417/3488/3489/4075/4140/4143/4171/4195/4278/4286/4306/4308/4310`.
  Cargo unifies features, so a feature on anywhere is on everywhere.
- Consequences: never rely on a feature being off; give every match on a
  ruma `#[non_exhaustive]` enum a wildcard arm; "unknown to ruma"
  depends on the build and is not a stable category for an event filter.
- matrix-sdk's own opt-ins (`unstable-msc4388`, `unstable-msc4274`
  galleries, `unstable-msc4354` sticky events, ...,
  `crates/matrix-sdk/Cargo.toml` L92–108) belong in the application's
  manifest only when a default-on feature needs them.
- A compiled-in type should do nothing until its feature's gate opens.

## Sending

| Path | Signature | Local echo |
|---|---|---|
| Send queue (use this) | `room.send_queue().send_raw(content: Raw<AnyMessageLikeEventContent>, event_type: String)` (`matrix-sdk/src/send_queue/mod.rs` L594) | yes |
| Send queue, known types | `RoomSendQueue::send(AnyMessageLikeEventContent)` (L665) | yes |
| Direct | `Room::send(impl MessageLikeEventContent)` (`matrix-sdk/src/room/mod.rs` L2659) | no |
| Direct, raw | `Room::send_raw(event_type: &str, content: impl IntoRawMessageLikeEventContent)` (L2743) | no |
| State | `Room::send_state_event_raw(..)` (L3441), `send_state_event(..)` (L3271) | no |
| Timeline | `Timeline::send(AnyMessageLikeEventContent)` only (`matrix-sdk-ui/src/timeline/mod.rs` L408) | yes |

```rust
// Not compiled.
// `event_type` is the type string chosen for the server's resolved tier.
// Choose it once, outside the module, so the module does not branch on the tier.
let raw = Raw::new(&content)?.cast_unchecked::<AnyMessageLikeEventContent>();
let handle = room.send_queue().send_raw(raw, event_type.to_owned()).await?;
```

- Pick the content struct that matches the type string chosen for the
  tier.
- `Raw::cast_unchecked` (`ruma-common-0.21.0/src/serde/raw.rs` L228) is
  needed because a custom content type is not castable to
  `AnyMessageLikeEventContent` by the checked `cast`.
- The two `send_raw`s take their arguments in opposite order.
- In an encrypted room every path encrypts; the type string is inside
  the ciphertext, so only room members' clients see it.
- Delayed events (MSC4140) exist only on the direct raw sends:
  `Room::send_raw(..).into_delayed(delay)` and the state equivalent
  (`matrix-sdk/src/room/futures.rs` L251, L566), so they get no local
  echo. Sticky events (MSC4354, feature `unstable-msc4354`) use
  `with_sticky_duration` on the send-queue futures (`send_queue/mod.rs`
  L3089, L3133) or the direct ones (`room/futures.rs` L98, L198). Check
  the capability or flag first.
- Custom to-device messages:
  `Client::subscribe_to_custom_to_device_messages(types)`
  (`matrix-sdk/src/client/mod.rs` L1563) to receive; sending custom
  to-device needs the `experimental-send-custom-to-device` feature.
  Never use to-device between two of the user's own local accounts: the
  traffic links them on both homeservers.

## Receiving

**In the timeline.** An event the composed filter admits and ruma does
not know becomes `MsgLikeKind::Other(OtherMessageLike)`, which carries
only `event_type()`
(`matrix-sdk-ui/src/timeline/event_item/content/other.rs` L32). ruma's
`_Custom` content discards the payload. So copy
`EventTimelineItem::latest_json()` (`event_item/mod.rs` L533; the latest
edit, else `original_json()` at L516) into the row type you hand to
renderers, and let the module's renderer parse the row's JSON. Renderers
see rows, never SDK items.

```rust
// Renderer side, over the project's row type. Not compiled.
// `raw`: the row's latest JSON, a Raw<AnySyncTimelineEvent>; no JSON means the fallback renders it.
let ev: SyncMessageLikeEvent<FooEventContent> = raw.deserialize_as_unchecked()?;
```

- The JSON is `None` for a local echo until the server echoes the event.
  The module renders its own echo from the content it sent, keyed by
  transaction ID.
- Whether the JSON of an item that arrived encrypted is the decrypted
  event or the `m.room.encrypted` envelope is untested.
- Edits of custom types are not aggregated by the SDK; the module does
  it. Whether reactions are aggregated onto `Other` items is untested.
- Stable `m.poll.start` also arrives as `Other`, because matrix-sdk-ui
  0.20 aggregates only the unstable poll events.

**Outside the timeline.** Event handlers run on sliding-sync responses
too (`matrix-sdk/src/sliding_sync/client.rs` L303, L419):

- `client.add_event_handler(|ev: SyncFooEvent, room: Room| async move { .. })`
  (`client/mod.rs` L1176), or `add_room_event_handler(&room_id, ..)`
  (L1194), or the stream form `observe_events` / `observe_room_events`
  (L1279, L1296).
- **A typed handler matches only its type's `type` string, never its
  `alias`.** Lookup is by exact (kind, type) key
  (`matrix-sdk/src/event_handler/maps.rs` L72–94), and the key comes
  from `C::TYPE` (`event_handler/static_events.rs` L59–75). To receive
  both names, register a handler per name (one content type each), or
  use an untyped handler such as `Raw<AnySyncTimelineEvent>`
  (`TYPE = None`, L181–183, and `impl SyncEvent for Raw<T>` L211) and
  dispatch on the type string.
- Handlers are per `Client`, so per account. Register a module's
  handlers for each account it is active on, and remove them with the
  returned `EventHandlerHandle` when the gate closes.

## Gating on the server

Per account, from that account's own `Client` (each account may be on a
different homeserver):

| Fact | Call | Where |
|---|---|---|
| Spec versions and flags | `client.supported_versions().await?` → `SupportedVersions { versions: BTreeSet<MatrixVersion>, features: BTreeSet<FeatureFlag> }` | `matrix-sdk/src/client/mod.rs` L2643; `ruma-common-0.21.0/src/api/metadata.rs` L675 |
| Cached copy, no request | `supported_versions_cached()` | L2777 |
| Flags only | `unstable_features()` | L2862 |
| Typed capabilities | `client.homeserver_capabilities()` → `HomeserverCapabilities` with typed getters (`can_change_password`, `extended_profile_fields`, `room_versions`, ...) | L737; `client/homeserver_capabilities.rs` L34–135 |
| Any other capability key | `client.send(get_capabilities::v3::Request::new()).await?.capabilities.get("m.delayed_events")` | `ruma-client-api-0.26.0/src/discovery/get_capabilities.rs` L251 |
| Sliding sync versions | `available_sliding_sync_versions()` | `matrix-sdk/src/sliding_sync/client.rs` L194 |
| Thread subscriptions | `enabled_thread_subscriptions()` | `client/mod.rs` L4267 |

- `FeatureFlag` (`metadata.rs` L713) is `#[non_exhaustive]`, has named
  variants for some flags (`Msc3916`, `Msc3916Stable`, `Msc4186`,
  `Msc4186Stable`, ...) and converts from any string; for a flag with no
  variant compare with `FeatureFlag::from("org.matrix.msc4306")`, as the
  SDK itself does.
- `MatrixVersion` runs to `V1_19` (L428).
- The spec says `unstable_features` may differ per user and that clients
  should authenticate the request
  ([spec v1.19, `/versions`](https://spec.matrix.org/v1.19/client-server-api/#get_matrixclientversions)).
  Read the facts after login, not from the pre-login probe.
- A reasonable tier order: spec version, then the `.stable` flag, then
  the unstable flag. Re-evaluate when the facts change (after login, on
  reconnect). Make gate evaluation a pure function over the gathered
  facts, so it is testable without a server; the async code only gathers
  the facts above and converts them.
- In a multi-account client, never fetch `/versions` for several
  accounts at the same moment.

## Tests

- Serde round-trips for each name and shape, with example JSON from the
  MSC.
- The tier choice, as a pure function, gets unit tests (or proofs) over
  plain facts, without a server.
- One `#[tokio::test]` per tier against `MatrixMockServer` (feature
  `testing`), with the account's `Client` built by the project's own
  constructor pointed at `server.uri()`
  ([client-and-sync.md](client-and-sync.md#testing-against-a-mock-homeserver)):
  `mock_versions()` with `.with_versions(..)` and
  `.with_feature(name, bool)` (`matrix-sdk/src/test_utils/mocks/mod.rs`
  L1192, L4150, L4113). Assert that the right facts were gathered, the
  type actually sent, and that both names are received.
- A custom event reaches the module's renderer through the composed
  filter as a row, and the same event renders through the generic
  fallback when the flag is off.
