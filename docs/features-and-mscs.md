# Features and MSCs

This document designs requirement **R6**: threads, spaces and modern
MSCs, with an architecture that makes new features and MSCs easy to add.
It defines the `FeatureModule` trait and its registries, the gate that
decides where a module is active, how the gate picks stable or unstable
identifiers, the generic fallback for events nobody claims, the
procedure for adding and removing a module, and the roadmap of features
kyubi plans to carry.

The binding decision is [D10](architecture.md#decision-records): every
feature beyond the core timeline is a `kyubi-feature-*` crate
implementing `FeatureModule`, registered with `inventory`, gated on
build, user flag, server and room, with the timeline's event filter and
renderer registry composed from the active modules. Everything else here
is marked **decided** (backed by a D-record), **proposed** (the
recommendation, open to revision before code depends on it) or **open**
(a question in [open-questions.md](open-questions.md)).

SDK facts come from matrix-sdk 0.20.0, matrix-sdk-ui 0.20.0, ruma
0.18.0, ruma-common 0.21.0, ruma-events 0.36.0 and ruma-client-api
0.26.0, as pinned in [dependencies.md](dependencies.md). Where a fact
was checked in the published crate source rather than taken from a
research record, the citation links the upstream source at that release.

## Contents

- [Shape of a feature module](#shape-of-a-feature-module)
- [The FeatureModule trait](#the-featuremodule-trait)
- [Registries](#registries)
  - [Event types](#event-types)
  - [Timeline filter composition](#timeline-filter-composition)
  - [Renderer registry](#renderer-registry)
  - [Actions and palette entries](#actions-and-palette-entries)
  - [Key binding fragments](#key-binding-fragments)
  - [Settings contributions](#settings-contributions)
  - [Composer slash commands](#composer-slash-commands)
  - [Account lifecycle hooks](#account-lifecycle-hooks)
  - [Background services](#background-services)
- [The gate](#the-gate)
  - [Build tier](#build-tier)
  - [Flag tier](#flag-tier)
  - [Server tier](#server-tier)
  - [Room tier](#room-tier)
  - [Egress needs](#egress-needs)
  - [How the tier selects identifiers](#how-the-tier-selects-identifiers)
  - [When the gate is re-evaluated](#when-the-gate-is-re-evaluated)
- [ruma unstable features versus runtime gating](#ruma-unstable-features-versus-runtime-gating)
- [The generic fallback and view source](#the-generic-fallback-and-view-source)
- [Limits of the module path](#limits-of-the-module-path)
- [Adding a module](#adding-a-module)
- [Removing a module](#removing-a-module)
- [Threads](#threads)
- [Spaces](#spaces)
- [Pinned events](#pinned-events)
- [Reporting](#reporting)
- [Sending to several rooms](#sending-to-several-rooms)
- [Roadmap](#roadmap)
  - [Modules that reach third parties](#modules-that-reach-third-parties)
  - [Room version 12 consequences](#room-version-12-consequences)

## Shape of a feature module

A feature module is a library crate under
`crates/kyubi-feature-<name>/`. It depends on `kyubi-feature-api`,
`kyubi-matrix` and `gpui` directly, never on another feature module and
never on `kyubi-ui`'s internals
([crate map](architecture.md#crate-map)). The `gpui` edge is direct
because GPUI's action and test macros expand to literal `gpui::` paths.
`kyubi` links the crate behind a Cargo feature, and `inventory` collects
its registration at link time.

A module's decisions do not live in its crate. Under
[D15](architecture.md#decision-records), anything a module computes over
plain data goes in `kyubi-core`: its gate is declared as data and
evaluated there, and module-specific rules such as a poll tally or a
thread badge sum are `kyubi-core` functions the module calls. The module
crate holds only what D15 leaves to shell crates: parsing event content,
calls into matrix-sdk, async background services, rendering, and
conversion between SDK types and core types.

A module whose view needs `kyubi-ui`'s timeline, composer or list
components does not build that view itself. The view is hosted in
`kyubi-ui`, and the module's gate enables it for a context. The thread
panel, thread list and space browser are such views
([ui-and-keyboard.md](ui-and-keyboard.md)). The module contributes the
actions, bindings, settings, gate and data wiring.

```mermaid
flowchart LR
    subgraph mod["kyubi-feature-polls"]
        reg["FeatureModule impl<br/>event types, gate, renderers,<br/>actions, bindings, settings,<br/>slash commands, hooks, services"]
    end
    api["kyubi-feature-api<br/>trait, Gate, registries"]
    core["kyubi-core<br/>gate evaluation, filter and<br/>renderer-key decisions"]
    ui["kyubi-ui<br/>timeline, palette, keymap,<br/>composer, settings editor,<br/>module-enabled views"]
    matrix["kyubi-matrix<br/>account actor, TimelineBuilder"]
    reg -- "inventory::submit!" --> api
    api -- "gates as data" --> core
    core -- "active modules per context" --> ui
    ui -- "claim set for the filter<br/>(OpenTimeline command)" --> matrix
    matrix -- "VectorDiff of TimelineRows" --> ui
    ui -- "row to renderer lookup" --> api
```

Crate edges. The [crate map](architecture.md#crate-map) records them:
`kyubi-feature-api` depends on `kyubi-core`, `kyubi-settings`,
`kyubi-matrix`, ruma, `gpui`, `schemars`, `serde`, `serde_json`,
`thiserror` and `inventory`. The `kyubi-matrix` edge exists because the
trait's signatures name `AccountHandle` (account hooks and action
handlers), `RoomKey`, `TimelineRow` (renderers) and `ServiceCtx`, which
carries the `matrix_sdk::Client` and is defined in `kyubi-matrix`
because the actor builds it. `kyubi-matrix` re-exports the matrix-sdk
types modules use. There is no cycle: `kyubi-matrix` depends only on
`kyubi-core`, `kyubi-net`, the SDK crates and tokio. The actor never
sees a module. It receives plain functions and values in commands
(`OpenTimeline`, `StartServices`) that `kyubi-ui` builds from the
registry. `StartServices`, `StopServices`, `RefreshServerFacts` and
`WatchRoomFacts` are built (2026-12-03), and so is `OpenTimeline`
carrying the claim set its timeline's filter is built around
([Timeline filter composition](#timeline-filter-composition)).

A module crate needs `kyubi-settings` only for settings of its own,
because `#[derive(Setting)]` expands to `::kyubi_settings` paths. Its
flag needs no such edge: `kyubi_feature_api::feature_flag!` builds the
setting group through `kyubi-feature-api`, and
`kyubi_feature_api::register_module!` submits the registration through
it, so a module needs no direct `inventory` edge either.

Each part runs on a definite executor (see
[Runtimes and threads](architecture.md#runtimes-and-threads)):

| Contribution | Runs on | Called when |
|---|---|---|
| `event_types`, `gate`, `keybindings`, `settings`, `composer_commands` | main thread, once | startup, to build the registries |
| Timeline filter claim | tokio, inside matrix-sdk-ui | for each event a timeline sees; must be pure, cheap, `Send + Sync` |
| Renderers | main thread (GPUI) | each frame a row is visible |
| Actions | main thread (GPUI) | on dispatch |
| Account hooks | main thread | account ready, gate change, removal |
| Background services | tokio, owned by the account actor | while the module is active for that account |

## The FeatureModule trait

Status: **decided** in outline by D10. The signatures below are built in
`kyubi-feature-api` (2026-12-03); the crate's source and rustdoc are the
reference, and this block is its summary.

```rust
// kyubi-feature-api
pub trait FeatureModule: Send + Sync + 'static {
    /// Stable snake_case identifier: "threads", "polls", "image_packs".
    /// It names an experiment's switch (`labs.<id>`), the action namespace
    /// (`<id>::Name`).
    fn id(&self) -> ModuleId;

    /// Title, one-line description, MSC numbers, docs anchor.
    fn info(&self) -> &ModuleInfo;

    /// Maturity and build/flag/server/room requirements, as data.
    /// kyubi-core evaluates them.
    fn gate(&self) -> &Gate;

    /// Every event type the module reads or writes, with all aliases.
    fn event_types(&self) -> &'static [EventTypeSpec] { &[] }

    /// Renderers for the rows the module claims.
    fn renderers(&self, reg: &mut RendererRegistry) {}

    /// GPUI actions with their palette entries and handlers.
    fn actions(&self, reg: &mut ActionRegistry) {}

    /// Default key binding fragments, per key context.
    fn keybindings(&self) -> &'static [KeyBindingSpec] { &[] }

    /// The module's setting groups: its flag from feature_flag!, and its
    /// own groups from #[derive(Setting)] with feature = "<id>".
    fn settings(&self) -> &'static [&'static SettingGroup] { &[] }

    /// Slash commands for the composer.
    fn composer_commands(&self) -> &'static [SlashCommand] { &[] }

    /// Per-account lifecycle callbacks.
    fn account_hooks(&self) -> Option<&dyn AccountHooks> { None }

    /// Long-running per-account tasks.
    fn services(&self) -> &'static [ServiceSpec] { &[] }
}

pub struct ModuleRegistration(pub &'static dyn FeatureModule);
inventory::collect!(ModuleRegistration);
// In a module crate: kyubi_feature_api::register_module!(Polls);
```

The module's maturity lives in its `Gate` alone, not also in
`ModuleInfo`. `settings` lists groups rather than single metadata, so
the settings editor can show a module's settings under its group titles.

`kyubi-feature-api` holds the trait, the `Gate` data type and the
registries. At startup `kyubi` iterates
`inventory::iter::<ModuleRegistration>` and freezes the registries
(`registry::Modules::collect`, called from
`crates/kyubi/src/features.rs`). The frozen registries keep every entry,
sorted by module ID and then in registration order, so link order
changes nothing. Before the window opens, `kyubi` passes the module IDs,
the names of item and aggregation event types (each with its kind),
action names and renderer keys to a `kyubi-core` function that finds
duplicates (`Modules::check`, built 2026-12-03). A duplicate is a
startup error in debug builds, and a diagnostic plus "first registered
wins" in release builds. The function is `kyubi-core::registry`'s
`check_registry`, with `outcome` for what startup then does, properties
RG-1 to RG-8 in
[verification.md](verification.md#29-registry-duplicates), specified on
2026-12-03. A renderer key held twice is refused in every build
([Renderer registry](#renderer-registry), RG-7). A refusal stops `kyubi`
with a message naming every clash; a release build's diagnostic is the
log event `features.duplicate`. A release build keeps exactly the
registrations the core lists as kept and drops nothing else (RG-2, RG-6;
changed 2026-12-04, when it had dropped a module whose ID was registered
twice whole): such a module loses its ID's registration, and its event
types and actions that are the first of their key stay, under the module
that kept the ID. A type a module only reads (`EventRole::Hidden`) is
not passed: two modules may read the same state. Slash command names and
default bindings are passed too since 2026-12-05, a binding as its
keystrokes with its key context, and a duplicate of either is reported
like an action name (RG-11). Since 2026-12-07 the core's own commands
and the default bindings of the keymap preset in force go first
(`CoreDefaults`, which `kyubi-ui` gives), so a module that registers one
of them again is the registration reported. Registries are immutable
after startup. The gate changes which entries are *active*; it does not
add or remove entries.

**Built (2026-12-03):** renderers draw with plain `gpui` elements plus a
small widget kit that `kyubi-feature-api` defines as a trait and
`kyubi-ui` implements (message bubble, sender line, reaction row, media
thumbnail, button, and since 2026-12-16 a choice with its share of the
votes, which the polls module draws its answers with). Module crates do
not import `gpui-component`. That keeps D2's facade intact and keeps a
module's look consistent with the core timeline.

## Registries

### Event types

```rust
pub struct EventTypeSpec {
    pub kind: EventKind,          // MessageLike | State | RoomAccountData
                                  // | GlobalAccountData | ToDevice | Ephemeral
    pub stable: &'static str,     // "m.poll.start"
    pub unstable: &'static [&'static str], // ["org.matrix.msc3381.poll.start"]
    pub role: EventRole,
}

pub enum EventRole {
    Item,         // becomes its own timeline item and needs a renderer
    Aggregation,  // relates to another event; never admitted as an item
    Hidden,       // read by the module (state, account data), not rendered
}
```

Status: **proposed**. The table is the module's whole wire vocabulary.
The filter, the renderer lookup, the sender and the tests all read it,
so a new unstable prefix is one edit.

The module parses content with a ruma type where ruma has one, and with
its own `#[derive(EventContent)]` type otherwise. ruma's derive takes
`type`, `kind` and `alias`. `alias` is "an alternate `type` for the
event, used during deserialization", typically the stable and unstable
pair
([ruma-macros 0.20.3 src/lib.rs L330](https://docs.rs/crate/ruma-macros/0.20.3/source/src/lib.rs);
[research/prior-art.md](research/prior-art.md#part-3-extensibility-architecture)).
Serialization always uses `type`, so an aliased type cannot send under
the other name. ruma itself uses both patterns:

- `BeaconInfoEventContent` is
  `type = "org.matrix.msc3672.beacon_info", alias = "m.beacon_info"`
  ([source](https://docs.rs/crate/ruma-events/0.36.0/source/src/beacon_info.rs)).
- Polls are separate types: `m.poll.start` in `poll/start.rs` and
  `org.matrix.msc3381.poll.start` in `poll/unstable_start.rs`
  ([source](https://docs.rs/crate/ruma-events/0.36.0/source/src/poll/)).
  Their content keys differ too, for example `org.matrix.msc1767.text`.

Unstable MSCs often rename content keys as well as the event type. For
example, `BeaconInfoEventContent` serializes its timestamp as
`org.matrix.msc3488.ts`. An *identifier set* in this document therefore
means event type, content keys, endpoint paths and account-data types
together. When the stable and unstable content shapes differ, the module
keeps one content type per shape, as ruma does for polls.

### Timeline filter composition

matrix-sdk-ui's `TimelineBuilder::event_filter` takes
`Fn(&AnySyncTimelineEvent, &RoomVersionRules) -> bool + Send + Sync + 'static`
([builder.rs L134](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/builder.rs#L134)).
`default_event_filter` keeps every state event, hides edits and
redactions of known events, and returns `false` for any message-like
type or `msgtype` it does not list. Its list of message-like types is:
room messages with a known `msgtype`, stickers, *unstable* poll starts,
`m.call.invite`, RTC notifications and encrypted events. It returns
`false` for `m.beacon` and RTC declines, which the SDK aggregates onto
other items
([controller/mod.rs L293–L371](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/controller/mod.rs#L293-L371);
[research/matrix-sdk.md §8](research/matrix-sdk.md#8-custom-events-and-mscs)).

kyubi installs a composed filter with three terms. Status: **proposed**,
implementing D10.

```rust
move |ev: &AnySyncTimelineEvent, rules: &RoomVersionRules| {
    !joined(ev, rules)                           // the SDK gives it no row
        && (default_event_filter(ev, rules)      // 1. what the SDK shows anyway
            || kyubi_core::timeline::admits(     // 2 and 3, decided in the core
                   &EventFacts::from(ev),        // kind, type string, msgtype
                   &claims))                     // Item types of modules active here
}
```

Terms 2 and 3 are a `kyubi-core` decision (D15). The closure converts
the event into plain facts (its kind, its type string and, for
`m.room.message`, its `msgtype`) and calls the core. It calls
`default_event_filter` itself, because that is a library call. The
core's side is `kyubi-core::timeline`: `claim_set` and `admits`, with
the deny table behind `protocol_denied`, properties EF-1 to EF-12 in
[verification.md](verification.md#30-timeline-filter), specified on
2026-12-03 (EF-10, EF-11 and EF-12 added 2026-12-04, 2026-12-05 and
2026-12-25; EF-1 to EF-3 changed 2026-12-19). A type a module only reads
(`EventRole::Hidden`) registers nothing in the filter either: the first
entry that declares a type as an item or an aggregation decides its
role, as the startup check keeps it, and a `Hidden` entry before or
after it changes no answer (EF-1; [Q380](open-questions.md#for-the-user)
asks about a type registered twice). As specified there, `EventFacts`
holds the kind and the type string and no `msgtype`, because no rule of
terms 2 and 3 reads one; the deny table lists both names of
`m.call.notify` and of `m.encrypted`; and a type an active module claims
as an item is admitted even when the deny table lists it, since the
closure tests the claim first (EF-5).

1. **SDK default.** This term is unchanged, so core behaviour matches
   every other matrix-sdk-ui client.
2. **Active claims.** `claims` is a set of event-type strings, covering
   stable and unstable names, for every `EventRole::Item` type of every
   module active for this (account, room). `kyubi-core` computes it once
   per timeline from the resolved gates and the modules' `EventTypeSpec`
   tables.
3. **Fallback.** This term admits any message-like event that terms 1
   and 2 rejected, unless its type is on the *protocol deny list*.
   Admitted events render through the
   [generic fallback](#the-generic-fallback-and-view-source).

The filter's answer only gates *new items*. When the SDK turns an event
into an aggregation (reactions, `m.room.message` edits, unstable poll
edits, responses and ends, beacon updates, RTC declines), it applies the
aggregation whatever the filter returned
([state_transaction.rs L564–L577](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/controller/state_transaction.rs#L564-L577);
[event_handler.rs L668–L681](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/event_handler.rs#L668-L681)).
Those types need no deny entry. The answer still counts for more than
the row: the SDK takes a yes for "this event has a row" and draws the
readers whose receipt stands on it there. While term 3 admitted
reactions and edits, whoever reacted to a message, or had read an edit,
stood at no message at all (B1000, 2026-12-25). So the closure first
answers no for every event the SDK joins onto another item
(`kyubi_matrix::account::filter::joined`, read from the SDK's
`TimelineAction`), before any term, and their readers stand at the last
message before. A type the SDK joins is never an item, so a module
cannot claim one either. The deny list covers the ruma-known
message-like types that would otherwise become `Other` items although
they are protocol traffic. The classification below is from ruma-events
0.36.0's message-like event table
([enums.rs](https://docs.rs/crate/ruma-events/0.36.0/source/src/enums.rs)):

| Class | Types | Handling |
|---|---|---|
| Shown by the SDK | `m.room.message` with a known `msgtype`, `m.sticker`, `org.matrix.msc3381.poll.start`, `m.call.invite`, `m.rtc.notification`, `m.room.encrypted` | term 1 |
| Aggregated by the SDK | `m.reaction`, `m.room.redaction`, message edits, `org.matrix.msc3381.poll.response`/`.end`, `m.beacon`, `m.rtc.decline` | no item, whatever the filter says. A message that was deleted keeps its item, redacted, and `messages.timeline.show_deleted_messages` says whether it is drawn ([D1033](architecture.md#decision-records)) |
| Protocol, denied | `m.key.verification.{ready,start,cancel,accept,key,mac,done}`, `m.call.{answer,hangup,candidates,negotiate,reject,select_answer,sdp_stream_metadata_changed}` and its `org.matrix.call.` alias, `m.call.notify` (deprecated for `m.rtc.notification`), `m.encrypted` (MSC3956), stable `m.poll.response`/`m.poll.end`, and every `EventRole::Aggregation` type a compiled module declares, active or not | never an item |
| Fallback | stable `m.poll.start` when `polls` is inactive; extensible-event types `m.message`, `m.emote`, `m.file`, `m.image`, `m.audio`, `m.video`, `m.voice`, `m.location` and their unstable names; `m.room.message` with an unknown `msgtype`; every type ruma does not know | term 3 |

The in-room verification *request* is an `m.room.message` with `msgtype`
`m.key.verification.request`, which the SDK shows (term 1). The steps
that follow it are denied, so a verification adds one row, not seven.
The deny list is a table of type strings in `kyubi-core`. A test in
`kyubi-matrix`, which can see ruma, pins it against the enum. It fails
when a ruma upgrade adds a message-like type, so that someone classifies
the new type.

Term 3 is what makes D10's rule true: an event no module claims renders
through the generic fallback, unless it is an SDK aggregation or
protocol traffic the design deliberately hides. Without term 3,
`default_event_filter` would drop every unregistered message-like type
and nothing would reach the fallback. Term 3 is defined by what the SDK
rejects, not by ruma's `_Custom` variant. Which types ruma knows depends
on which `unstable-*` features are on in the build
([below](#ruma-unstable-features-versus-runtime-gating)), so "unknown to
ruma" is not a stable category.

ruma keeps only the event type for an event it does not know. Its
`_Custom` content structs are built `from_parts(event_type, _content)`
and discard the content
([_custom.rs](https://docs.rs/crate/ruma-events/0.36.0/source/src/_custom.rs)).
The filter therefore cannot see `m.relates_to` on an unknown event type,
so it cannot tell a custom-type edit from a new custom event. Such
events are admitted, and the renderer stage hides them
([Limits](#limits-of-the-module-path)).

The filter is fixed when the timeline is built. The account actor in
`kyubi-matrix` builds timelines, but it does not know about modules. The
`OpenTimeline` command therefore carries the claim set `kyubi-core`
computed for that context (`TimelineClaims`), and the actor builds the
closure around it in `kyubi_matrix::account::filter`, the one crate that
sees the SDK's event types. When a gate change alters which modules are
active for a room whose timeline is open, `kyubi-ui` sends
`OpenTimeline` again with a new claim set, and the actor drops the
timeline and builds it with the new filter. The rebuilt timeline's rows
get new keys. The actor sends with its batches the pairs of keys whose
rows stand for one event, and the timeline panel moves its selection,
reply target and its other references to rows onto the new keys, and
puts its list back at the event that stood at the top of its view, when
the rebuilt rows hold those events (built 2026-12-13, its view tests not
yet run locally). The first batch of a rebuilt timeline may lack them,
and then the selection moves to a neighbour and the list to its end
(TODO.md, "A timeline rebuilt for a new claim set keeps its place").
Status: built (2026-12-03); what a rebuild costs is
[Q47](open-questions.md#settled-by-a-test-or-prototype), measured
2026-12-14: no request to the homeserver, and the rebuilt rows come from
the event cache, in every local run starting from the room's last chunk,
older ones read back from its store as pages reach them (the shrink to
that chunk is a background task's, so a rebuild can also start with
every row the cache held). A room's timeline opens before its room facts
arrive, with no module active. Whether it is built again when they
arrive is `kyubi-core`'s answer since 2026-12-05
(`kyubi_core::timeline::rebuild_due`, EF-11 in
[verification.md](verification.md#30-timeline-filter)): only when terms
2 and 3 would answer differently for some event under the new gates.
That is narrower than "the active list changed", which the shell used
until then, and than "the claim set changed": a module whose item types
the fallback admits anyway, such as `polls`, becomes active without a
rebuild. What a rebuild costs, and whether the anchor survives it, is
[Q47](open-questions.md#settled-by-a-test-or-prototype), answered above.
A test in `kyubi-matrix` (`tests/filter.rs`) pins the deny table against
ruma-events 0.36.0's message-like types and the locked version.

### Renderer registry

Renderers see a *row*: the kyubi-owned `TimelineRow` that the account
actor converts from each matrix-sdk-ui `TimelineItem`
([glossary](architecture.md#glossary);
[ui-and-keyboard.md](ui-and-keyboard.md)). A row carries a content enum
and access to the event's raw JSON. The SDK facts below describe what
the actor converts from. Which `RendererKey` a row gets, and whether it
goes to the fallback, is a `kyubi-core` decision over the row's content
kind, event type and `msgtype` (D15). `kyubi-feature-api` holds the map
from key to renderer and calls the one the core chose. The decisions are
`kyubi-core::renderer`'s `renderer_key` and `render_with`, properties
RN-1 to RN-3 in
[verification.md](verification.md#31-renderer-choice-and-fallback-row),
specified on 2026-12-03.

Each row is matched in this order. Status: built (2026-12-03), in
`kyubi_feature_api::dispatch` and `kyubi-ui`'s timeline. The core
timeline registers no renderer key: its renderers are for the content
kinds outside `ContentKind`, which no module may claim. Rows the core
timeline draws (messages, undecryptable events, membership and the state
types the SDK has a case for) never reach the lookup.

1. **Typed content.** A row whose content the SDK already understands
   (converted from a `TimelineItemContent` or `MsgLikeKind` variant such
   as `MsgLikeKind::Poll` or `MsgLikeKind::LiveLocation`) is matched by
   `RendererKey::Content(kind)`. A module may claim a core kind only if
   no core renderer exists for it.
2. **Event type.** The SDK's `MsgLikeKind::Other(OtherMessageLike)` and
   `TimelineItemContent::OtherState` carry only the event type
   ([other.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/event_item/content/other.rs)).
   Any message-like event that reaches the item builder without a
   dedicated case becomes `Other`, with `thread_root`, `in_reply_to` and
   `thread_summary` still filled in
   ([event_handler.rs L522–L534](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/event_handler.rs#L522-L534)).
   The actor converts both into a row content variant that keeps the
   type string. The string is looked up under `RendererKey::EventType`,
   which matches stable and unstable names alike. For `m.room.message`
   with an unknown `msgtype`, the lookup uses `RendererKey::MsgType`.
3. **Parse.** The renderer deserializes the row's latest JSON into its
   ruma or own content type. The actor takes that JSON from
   `EventTimelineItem::latest_json()`, which is the latest edit or else
   `original_json()`
   ([event_item/mod.rs L512–L535](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/event_item/mod.rs#L512-L535)).
   D15 leaves parsing a wire format to shell crates, so this stays in
   the module crate. If parsing fails, the row goes to the generic
   fallback with a "could not parse" note, and the error goes to the
   debug log without content.
4. **Fallback.** Nothing matched, or the module is inactive for this
   context: the
   [generic fallback](#the-generic-fallback-and-view-source) renders it.

Two cases need care:

- **Local echoes.** `original_json()` returns `None` until the server
  echoes the event. A module that sends a custom type keeps the content
  it sent, keyed by transaction ID, until the remote echo replaces the
  local one. It renders the local echo from that copy.
- **Encrypted events.** The JSON of an item that arrived encrypted is
  the decrypted event
  ([Q48](open-questions.md#settled-by-a-test-or-prototype), answered by
  the T1a test of an encrypted poll round, 2026-12-06), as the renderer
  contract assumes.

Exactly one renderer may hold each key. A clash is a startup error,
found by the same `kyubi-core` duplicate check as module IDs, and caught
first by the registry test in [Adding a module](#adding-a-module).
Element Web's module API uses "first match wins"
([research/prior-art.md](research/prior-art.md#prior-art)). kyubi
rejects clashes instead, so that the order modules link in can never
change rendering.

### Actions and palette entries

A module defines GPUI actions in its own namespace:
`actions!(polls, [Create, End])`, or
`#[derive(Action)] #[action(namespace = polls)]` for actions with
arguments
([research/gpui.md §3](research/gpui.md#3-actions-keybindings-dispatch-tree-keymaps-v)).
Action names are therefore `<id>::Name`, as the
[glossary](architecture.md#glossary) requires.

```rust
reg.register::<polls::Create>(
    PaletteEntry {
        title: "Create poll",
        description: "Start a poll in this room",
        category: "Polls",
        when: "Composer || Timeline",   // GPUI key-context predicate
    },
    |action: &polls::Create, cx: &ActionCx, window, app| { /* ... */ },
);
```

A module crate cannot reach `kyubi-ui`'s panels, so it registers each
action's handler with the action. The handler gets an `ActionCx`: the
panel's `AccountHandle`, its `RoomKey` for a room context, the module's
`Resolution` there, and the panel. `kyubi-ui` installs the handlers on a
panel's element only where the core's resolution for the panel's context
says the module is active (`Modules::install_actions`), so the module
itself never decides. The command palette lists a module's action only
where its handler is available on the focused panel's path
(`Window::is_action_available`, asked while the palette opens and focus
is still on the panel) and, since 2026-12-21, where its entry's `when`
predicate matches the key context there (D165), with its palette entry's
title and category. An inactive module's actions therefore drop out of
the palette and the which-key overlay without extra bookkeeping. Core
actions are listed as before. The action's doc comment is its keymap
schema documentation. Status: built (2026-12-03) for timeline panels,
and (2026-12-04) for space browsers and the navigator, which take only
the spaces module's actions meant for them (`ActionEntry::meant_for`,
the entry's `when` predicate against the panel's key context). Since
2026-12-13 (M6 task 12A) a space browser also takes another module's
actions whose `when` predicate matches the browser's key context,
through the browser's account and the module's account-level resolution;
no module of this release names one. The palette and which-key overlay
are designed in
[ui-and-keyboard.md](ui-and-keyboard.md).

A handler cannot reach a view `kyubi-ui` hosts for its module, such as
the thread panel. It hands a typed `HostRequest` to
`kyubi_feature_api::host::request`, and the `ViewHost` `kyubi-ui`
installs carries it out for the panel the handler ran on, with that
panel's selection and account. Built (2026-12-03) for the threads
module, and (2026-12-04) for the spaces module's browser; a module that
needs another request adds its variant. The bridge is
[D57](architecture.md#decision-records) (proposed). A send the account's
actor asks the user to confirm (`writing.composer.confirm_send`) goes to
the host as a typed `HeldSend` through `host::hold_send` (2026-12-05,
the polls module): the panel, a timeline or (2026-12-06) a thread panel,
holds it behind its send confirmation, and the confirmation calls back
into the module to send it again confirmed. A handler whose action names
no row reads the panel's selected row, and a thread panel's thread,
through `host::place` (`PanelPlace`), and tells the user why it did
nothing through `host::tell`, which the status line shows (2026-12-06,
the polls module). A renderer may give its row's accessible label with
`RendererRegistry::register_labelled`, a function of the row and its
JSON that runs without a window.

### Key binding fragments

```rust
pub struct KeyBindingSpec {
    pub layer: Layer,              // Every, Kyubi, Standard or Vim
    pub context: &'static str,     // predicate: "Composer"
    pub keystrokes: &'static str,  // "secondary-shift-p"
    pub action: &'static str,      // "polls::Create"
    pub args: Option<&'static str> // JSON, for actions with arguments
}
```

Fragments form the module layer of the default keymap. The layers are
core defaults, then module defaults, then the user keymap, and the user
keymap wins. They are loaded with the fallible `KeyBinding::load`, which
resolves `secondary-` per OS
([research/gpui.md §3](research/gpui.md#3-actions-keybindings-dispatch-tree-keymaps-v)).
Each binding names the keymaps that have it (`Layer`, since 2026-12-25,
[D564](architecture.md#decision-records)): every one, the `kyubi` preset
without Vim keys, the `standard` preset, or the Vim keys. A sequence
that starts with `space` is the Vim keys' alone. `Modules::for_keys`
leaves the others out before the startup check and again at install.
Fragments are installed for every compiled-in module, whatever its flag
(built 2026-12-03): a flag that is off closes the module's gate in every
context its value reaches, so its handlers are absent there, and a flag
that changes needs no rebinding. The which-key overlay lists only
bindings whose action is available on the focused path. Gating per
account, per room and by flag happens through action availability, not
through the key context: a panel registers a module's action handlers
only where the module's gate is open for its context
([Actions and palette entries](#actions-and-palette-entries)). Where a
fragment's action has no handler on the dispatch path, GPUI tries the
next matching binding or lets the key through to text input
([ui-and-keyboard.md](ui-and-keyboard.md#feature-module-bindings)). A
fragment's predicate uses the key contexts that
[ui-and-keyboard.md](ui-and-keyboard.md) defines (`Workspace`,
`RoomList`, `Timeline`, `Composer`, `ThreadPanel`, `ThreadList`,
`SpaceBrowser`, ...), and its action must be in the module's own
namespace. A module also names its key prefixes for the which-key
overlay (`FeatureModule::key_groups`, after the core's) and declares the
key-context identifiers it adds (`FeatureModule::key_contexts`), both
built 2026-12-13
([ui-and-keyboard.md](ui-and-keyboard.md#feature-module-bindings)).
Status: **proposed**.

Module fragments must not collide with each other or with core defaults
in the same context. The startup check finds a duplicate (context,
keystrokes) pair, with the core's defaults of the preset in force passed
first (since 2026-12-07), and `kyubi`'s test runs it over every linked
module against both presets' defaults. Two spellings of one keystroke,
or two predicates that match one panel, are the conflict checker's
([ui-and-keyboard.md](ui-and-keyboard.md#conflict-detection)).

### Settings contributions

A module declares its settings as Rust structs with
`#[derive(Setting)]`, which generates the schema, descriptions, max
scope and merge kind and registers them through `inventory`
([D9](architecture.md#decision-records);
[configuration.md](configuration.md)). `FeatureModule::settings` lists
the same metadata so that the settings editor can group the module's
settings under its title, and mark them "inactive here" when the gate is
closed for the context being edited. Built (2026-12-03) for an account's
editor, by the account-level resolution; the window's and a profile's
editors have no single context to mark. *Built, 2026-12-13:* the
settings of a module whose maturity is `Experimental` are listed after
every other, in a group under "Labs" (D651; the bots module, since
2026-12-25), and a key a module lists in
`FeatureModule::start_settings`, read when an account's client is built,
carries the note "Takes effect at the account's next start"; the threads
module lists `messages.threads.subscriptions`. The panel, its selection
and its snapshot take the same order (`kyubi-ui`'s
`settings_editor::view`).

Rules. Status: **proposed**.

- A module's settings stand where their topic belongs, as every setting
  does ([configuration.md](configuration.md#where-a-setting-goes)), and
  its struct says `feature = "<id>"`. The switch of an experiment is
  `labs.<id>`. The key names in this document are illustrative.
- The default `max_scope` is `room`. A module setting that would leak
  data when enabled, such as publishing location or joining a call, uses
  merge kind `tighten-only` with "off" as the safe end. A space
  administrator's room binding can then never switch it on
  ([configuration.md](configuration.md)). The rule covers a module's
  flag and its other settings. Publishing the timezone is not a module
  setting: the core key `privacy.profile.publish_timezone` has max scope
  `account` and merge kind `replace`, as
  [configuration.md](configuration.md#initial-registry-outline)
  registers it. The owner kept it an opt-in on 2026-12-03
  ([Q68](open-questions.md#for-the-user)).
- A setting whose value lives in Matrix account data is declared with
  `storage = homeserver(...)`. It has no file layers, a file key for it
  gets a diagnostic, and it is read and written through `kyubi-matrix`
  ([configuration.md](configuration.md#settings-in-matrix-account-data)).
  A setting of this kind that is on by default uses a spec or MSC
  account-data type. One in kyubi's own namespace makes its module
  kyubi-specific ([Flag tier](#flag-tier);
  [D23](architecture.md#decision-records)). `m.media_preview_config` is
  the core example, not a module's: it appears as
  `privacy.media.homeserver_previews` and
  `privacy.media.homeserver_invite_avatars`, which also limit
  `privacy.media.autoload`.

### Composer slash commands

The composer has commands of its own, and a feature module adds more
([D460 to D469](architecture.md#decision-records); built 2026-12-23,
`/calculate` and `/convert` 2026-12-25, `/delete`, `/whois`,
`/sharehistory`, `/myroomnick` and `/myroomavatar` 2026-12-26):

| Command | What it does | Flags |
|---|---|---|
| `/me`, `/notice` | send the message as an emote or a notice | |
| `/plain`, `/markdown` | send it as typed or as Markdown, whatever `writing.composer.markdown` says | |
| `/spoiler` | hide the message until it is clicked | `-r`, `--reason` |
| `/paste` | send the text behind it as a file, or the clipboard's once it was looked at ([Long messages](ui-and-keyboard.md#long-messages)) | `-a`, `--as` (`md`, `txt` or another extension), `-c`, `--caption` |
| `/shrug`, `/tableflip`, `/unflip`, `/lenny` | put the face behind the message, or send it alone; only where `writing.composer.silly_commands` is on (D469) | |
| `/join` | join rooms by address, and open the room where there is one | `-r`, `--reason`, `--via` (a server that knows the room, for a room ID), `-n`, `--dry-run`, `-y`, `--yes` |
| `/knock` | ask to join a room that lets people in on request ([D740](architecture.md#decision-records)) | `-r`, `--reason` (or the reason at the end), `--via` (as for `/join`), `-y`, `--yes` |
| `/leave`, `/part` | leave this room, or the rooms named | `-r`, `--reason`, `-n`, `--dry-run` |
| `/msg`, `/dm`, `/query` | open the direct chat with a person, with the message in its composer | |
| `/whois` | open somebody's profile, met or not | |
| `/sharehistory` | let somebody in this room read its older encrypted messages ([D1100](architecture.md#decision-records)) | `-y`, `--yes` |
| `/poll` (the polls module) | start a poll | `-u`, `--undisclosed`, `-s`, `--select` |
| `/broadcast` (the broadcast module) | send one message to several rooms ([Sending to several rooms](#sending-to-several-rooms)) | `-g`, `--group`, `-s`, `--shown`, `-o`, `--open` |
| `/invite` | invite people | `-r`, `--reason` (or the reason at the end), `-i`, `--in`, `-n`, `--dry-run`, `-y`, `--yes` |
| `/kick`, `/remove` | remove people from the room | `-r`, `--reason` (or the reason at the end), `-j`, `--joined` (`30s`, `5m`, `2h`, `1d`: everybody who joined in that time, or those of them you name; the reason then only by its flag, D1262), `-d`, `--delete` (`30s`, `5m`, `2h`, `1d`: also delete what they wrote in that time, D1261), `-i`, `--in`, `-n`, `--dry-run`, `-y`, `--yes` |
| `/ban` | ban people | as `/kick` |
| `/unban` | lift people's ban | as `/kick`, without `--joined` and `--delete` |
| `/delete`, `/purge` | delete people's messages in the room | `-p`, `--past` (`30s`, `5m`, `2h`, `1d`), `-l`, `--last` (a number), `-a`, `--all`, `-t`, `--type`, and those of `/kick` |
| `/op` | give people a role | `-l`, `--level` (`moderator`, if none is given, `admin` or a number), `-i`, `--in`, `-n`, `--dry-run`, `-y`, `--yes` |
| `/deop` | give people the power level everyone has | `-i`, `--in`, `-n`, `--dry-run`, `-y`, `--yes` |
| `/topic`, `/roomname` | change what the room is about, or its name | `--clear`, `-i`, `--in`, `-n`, `--dry-run`, `-y`, `--yes` |
| `/resendstate` | send this room's encrypted name, topic and other state again, for people who have no key to it (D1094) | |
| `/myroomnick` | change one's own name in this room, for everyone in it | `--clear` (back to the account's own) |
| `/myroomavatar` | choose one's own picture in this room, the same way | `--clear` |
| `/calculate`, `/calc` | work out a sum, with units if there are any, and put the answer in the composer | |
| `/convert` | convert an amount to another unit, the same way: `/convert 5 ft to m` | |

`/msg` puts the message in the chat's composer and does not send it: the
composer's own checks and its hint about encryption stand before a first
message to somebody. Where there is no direct chat, the question a link
to a person asks comes first (LA-9). `/leave` always asks, and has no
`--yes`, since a room may let nobody back in. `/join` asks where it
names several rooms.

A `--reason` is told to everyone in the rooms it goes to, and one of
several words stands in quotation marks: `/leave -r "moving on"`. Behind
`/leave` and `/join` it needs the flag, since plain text there is as
often a mistyped room (D463).

`/calculate` and `/convert` (since 2026-12-25,
[D464, D465](architecture.md#decision-records)) send nothing: their
answers stand in the completion menu while the sum is typed, and
`enter`, `tab` or a click puts one in the composer in the command's
place, as a draft (`kyubi-ui`'s `workspace/sums.rs`). `/convert 5 miles`
alone offers the units people convert miles to. Neither knows
currencies, whose rates a server would have to give.

The commands about people take any number of them, each a mention or a
whole user ID, and all but `/invite` take patterns such as
`@*:spam.example`, and `*` for everybody (D466). `--in`, any number of
times, names the rooms to act in instead of this one; a space there
stands for itself and the joined rooms in it, nested ones too. A pattern
is held against the members of each room, read anew from the homeserver,
and means those there is something to do to: not the account itself, nor
for `/ban` whoever is banned already. The list then goes to the
moderation question ([D470](architecture.md#decision-records)), which
lists whom it is about and which `--yes` skips, for a pattern and a
space as well; only what cannot be taken back is asked about all the
same. `/deop` is refused where everyone's level differs between the
rooms named. Whom the menu offers follows the command too: the banned
for `/unban`, and the people of the room `--in` named last. `/topic` and
`/roomname` change one room at once and list several first; there `--in`
with a space means that space alone, since one name for all of its rooms
is never meant. A topic is Markdown
([D950](architecture.md#decision-records)). The draft of a command that
could not be carried out stays in the composer.

`/delete` (since 2026-12-26,
[D467, D468](architecture.md#decision-records)) wants people and how far
back: `/delete @spammer:example.org --past 2h`, `/delete * --last 20`.
It reads the room back, counting along in the question, which then says
whose messages go, how many and from when. `s` ends the reading early,
`y` deletes, `b` puts the work in the tasks, where it can be paused,
cancelled and tried again. `--dry-run` only shows the list.

`/myroomnick` and `/myroomavatar` (since 2026-12-26,
[D469](architecture.md#decision-records)) write the account's own member
event of the room and nothing else. The picture comes from the file
dialog and is cleaned before it is uploaded.

A command is described by its table, which the core's reader
([verification.md §114](verification.md#114-the-command-language)), the
completion menu and the usage line share:

```rust
pub struct SlashCommand {
    pub spec: CommandSpec,   // name, aliases, summary, flags, arguments, what follows
    pub keeps_draft: bool,   // the action takes the draft out itself
    pub parse: fn(&Parsed) -> Result<Box<dyn gpui::Action>, ArgError>,
}
```

`kyubi_core::composer::split_draft`
([verification.md §32](verification.md#32-the-composers-draft)) says
whether a draft is a message, an escaped one (`//`, sent with one slash)
or a command, for the composers of timeline and thread panels alike
(`kyubi-ui`'s `workspace/slash.rs`).
`kyubi_feature_api::command_line::read` then gives the core the
command's table and turns its answer into flags, people, rooms and a
message. A draft that is a command is never sent as it stands: an
unknown name, a mistake, and a known name behind a space (` /leave`)
keep the draft, and the status line says what is wrong, with the name or
flag that was probably meant. A command of the composer's own makes the
message that is sent (`workspace/command_table.rs`), acts on rooms
(`workspace/room_commands.rs`) or hands a list of people to the
moderation question (`workspace/people_commands.rs`).

A module's `parse` gets what was read and returns a GPUI action,
dispatched from the composer, so it reaches the module's handlers on the
panel around it, which are installed where the module is active for the
panel's (account, room). `parse` is conversion at the boundary; any rule
it applies beyond that is a core function it calls. A command name
already taken by the core or another module is a startup error (RG-11,
reported like an action name: a debug build refuses, a release build
keeps the first); the composer's own names, aliases included, go to the
check first. A command of a module that is inactive in the room is
refused with "not available in this room", so the user learns why.

### Commands of bots

A bot describes its commands in the room, and the composer offers them
([D920](architecture.md#decision-records),
[MSC4391](https://github.com/matrix-org/matrix-spec-proposals/pull/4391);
built 2026-12-25). The switch is `labs.bots`, off by default while the
proposal is in review. The module `kyubi-feature-bots` holds the switch
and the row of a command without a message; reading and sending are
`kyubi-matrix`'s (`account/bots.rs`), and the composer's part is
`kyubi-ui`'s (`workspace/bot_commands.rs`, `workspace/to_bot.rs`).

- **In the menu** they stand below Kyubi's own, under the name of their
  bot with a "Bot" tag. Typing `/` in a room asks the account for them.
  It answers at once with what its store has, and asks the homeserver at
  most every ten minutes, or half a minute after a request that failed.
  Until the whole list was read, an unknown name is refused with the
  hint that commands are still being read, or could not be. Bots that
  the user ignores offer nothing, and of one bot at most 100 commands
  are listed.
- **Names.** A name that is Kyubi's own, an alias or a switched-off
  module's included, is always Kyubi's. Such a command of a bot is typed
  with the bot behind it: `/ban@gate`, or `/ban@gate:example.org` where
  two bots share both the localpart and the command's name. The menu
  writes the shortest form that means the command. A name that several
  bots have is refused without one. `/Ban` alone is Kyubi's `/ban` too,
  and is refused with a word on its case. A name or a localpart that
  holds characters nobody sees hides the command.
- **Parameters.** Optional ones are flags and come first, and required
  ones follow in the bot's order: `/paint --days 3 red two boats`. A
  boolean flag takes no value, unless the bot takes true where nothing
  is given. More words than parameters go to the first list, or else to
  a last free text. Quotation marks hold words together, and `--` before
  the values ends the flags. Anything else there that looks like a flag
  is refused.
- **The line over the composer** says whom the command is for, marks the
  parameter at the caret and shows what the bot says of it. The menu
  offers fixed values, people at `@` and rooms at `#`.
- **Sending.** The command goes to the bot with its values and, for
  people, the draft as the message's text. The draft goes once the
  command is queued. One that its bot asks to have without a message is
  sent as an event of its own, and the status line says to which bot,
  and that the room shows no message. A draft that answers a message is
  refused. If the bot left the room meanwhile, or describes the command
  in another way, nothing is sent and the draft stays.
- **White space before a command** is a slip, as with Kyubi's own: the
  draft is refused and not sent as a message, also while the list is
  still being read.

`kyubi-core::bot_command`
([verification.md §160](verification.md#160-bot-commands)) decides which
commands are offered, which one a name means, which parameter a word is
for and which kind of value it is.

### Buttons of bots

A message may carry buttons
([D921](architecture.md#decision-records),
[MSC4604](https://github.com/matrix-org/matrix-spec-proposals/pull/4604);
built 2026-12-26). They stand under the message where `labs.bots` is on.
Reading them and answering a press are `kyubi-matrix`'s
(`account/buttons.rs`); drawing them is `kyubi-ui`'s
(`workspace/buttons.rs`), and so is the form for values
(`workspace/button_form.rs`).

- **Where.** In the timeline of a room and of a thread, under anybody's
  message, up to 50 of them, in the bot's rows. A bot picks one of five
  styles, which take their colours from the theme.
- **What a button does** is in its tooltip and its label for screen
  readers: "Sends /deploy to Helper as a message", the whole address, or
  that it copies a text. One that does nothing is drawn as disabled, and
  its tooltip says why: it is for other people, the room is read-only,
  the last press is still on its way.
- **A command** goes to whoever wrote the message, as a typed one does,
  with a message that says which button was pressed. A bot may ask to
  have it without one; then the status line says that an event was sent.
  A message that is in a thread, or is shown in one, is answered in the
  thread, whose settings then hold.
- **A form** comes first where the command takes values, one field for
  each. What the bot proposes stands in the fields. The form stays open
  with what was typed if the command is refused.
- **A link** is asked about as one in a message is, and only `https`,
  `http` and Matrix links open. **A text to copy** is shown whole first,
  each character that is not seen by its name.
- **What was seen is what is pressed.** If the bot edited the message
  since it was drawn, or since a menu with its buttons was opened, the
  press is refused.
- **A picture** on a button loads as a custom emoji does, by the room's
  setting for previews ([D923](architecture.md#decision-records)); where
  it may not load or fails, its emoji or a sign stands for it.

`kyubi-core::bot_button`
([verification.md §170](verification.md#170-bot-buttons)) decides which
buttons are drawn and where, what a press does, which addresses open and
what a form sends.

### Marks of bots

Where `labs.bots` is on, a bot has a "Bot" tag behind its name
([D922](architecture.md#decision-records); built 2026-12-26,
`kyubi-ui`'s `workspace/bot_marks.rs`).

- **Who has it.** Whoever describes commands in the room, once Kyubi has
  read them (when `/` is first typed there), and whoever wrote a message
  with buttons that Kyubi loaded in the room or one of its threads. The
  tooltip says so. Kyubi asks nothing for it and forgets it when it
  quits.
- **Where.** At the head of a message in a room or a thread, and in the
  list of members. Screen readers hear "from a bot" with each message.
- **While a bot types** the line above the composer says "Helper is
  preparing a reply…". People are named first: "Ann is typing… · Helper
  is preparing a reply…".
- **Not built:** a mark that a bot sets itself in its profile, and one
  for text that was generated, both step 4 of the [plan](plans/bots.md).

### Account lifecycle hooks

```rust
pub trait AccountHooks: Send + Sync {
    fn on_ready(&self, acct: &dyn AccountHandle, cx: &mut gpui::App) {}
    /// `room` is `None` for the account-level resolution.
    fn on_gate_changed(&self, acct: &dyn AccountHandle, room: Option<RoomKey>,
                                              now: Resolution, // kyubi-core's answer, see the gate
                       cx: &mut gpui::App) {}
    /// The gate dropped the room's resolution: no panel shows it any more.
    fn on_room_dropped(&self, acct: &dyn AccountHandle, room: RoomKey,
                       cx: &mut gpui::App) {}
    fn on_removed(&self, acct: AcctId, cx: &mut gpui::App) {}
}
```

A room is named by its `RoomKey`, the actor's interned key, never by its
room ID, as everywhere the UI holds rooms.
*Built, 2026-12-07 (M6 R6-A):* `on_removed` runs once for every
registered module, active for the account or not, when the account's
removal run finishes (`kyubi-ui`'s `FeatureState::account_removed`); a
run that stops at a failed step calls no hook, and the next run that
finishes does. *Built, 2026-12-13:* `on_room_dropped` runs for every
registered module when the gate drops a room's resolutions because no
panel shows the room any more (`FeatureState::keep_rooms`); until a
panel shows it again the module has no answer for the room. The threads
module sends each room resolution, and its drop, to the account's actor,
whose notification task asks the core's `thread_rules_apply` with it
(NT-13).

The hooks run on the main thread. `on_ready` fires once, when the
session is restored, the gate has resolved for the first time and the
account's sync is running (GT-12). The sync's first answer may still be
on its way then, and until it is here a module sees the rooms that were
stored. (Until 2026-12-23 this text promised the first answer, which
matrix-sdk-ui's sync service does not report: it calls itself running as
soon as its tasks are started.) `on_removed` fires after logout or
removal. A module deletes its own files under `accounts/<acct-id>/`
there ([On-disk layout](architecture.md#on-disk-layout)). Async work
goes through `AccountHandle` commands or a background service. A hook
never blocks. The `AccountHandle` trait is the UI's only view of an
account ([Runtimes and threads](architecture.md#runtimes-and-threads)),
so the hooks run against the same fake in view tests. Status:
**proposed**.

### Background services

```rust
pub struct ServiceSpec {
    pub name: &'static str,
    pub run: fn(ServiceCtx) -> ServiceFuture, // Pin<Box<dyn Future<Output = ()> + Send>>
}
```

`ServiceCtx`, defined in `kyubi-matrix` because the actor builds it,
carries the account's `matrix_sdk::Client` clone, a stop signal
(`stopping`, `stopped().await`) and `report(status)`, which sends a
written-out status word to the UI as `AccountEvent::ServiceStatus`,
which the Labs view shows until the services stop (built 2026-12-13).
`kyubi-ui` keeps a word only while the core's `status_counts` says it
counts (GT-15, built 2026-12-15): the event names no run, so a word of
an earlier run that arrives after the services started again is taken as
the new run's. On stop the actor signals and then aborts the task, so a
service that never looks still ends. Services are per account, so they
follow the *account-level* resolution: the flag resolved at account
scope, plus the server tier. Room-level overrides do not start or stop
them. The actor knows nothing about modules, so `kyubi-ui` sends it a
`StartServices { module, specs }` command when a module's account-level
resolution becomes active, and `StopServices { module }` when it becomes
inactive. The actor runs the futures on tokio and cancels them on stop
or when the account stops. Examples: the live location beacon sender,
the MatrixRTC delayed-leave heartbeat, thread-subscription catch-up. A
service acts for one account only. It never coordinates with the same
service on another account, which follows
[D11](architecture.md#decision-records). Status: **proposed**.

## The gate

A module is active for a context only when four checks pass, in order:
*build*, *flag*, *server* and *room*
([glossary](architecture.md#glossary)). The server check is per account
and the room check per room. Status: **decided** (D10) for the four
checks, and decided by D15 and the glossary that `kyubi-core` evaluates
them. The data model and resolution order below are **proposed**.

The work splits three ways:

- **The module declares its gate as data.** `Gate` holds no code. Even
  the room check is a `RoomPredicate` value, not a function the module
  supplies.
- **The shell gathers the inputs.** `kyubi-ui` and the account actor
  collect, for each context, the resolved `labs.<id>` flag, the server's
  spec versions and `unstable_features` flags, the `/capabilities`
  response, the account's network policy, and the room's version and
  state. They convert them from ruma and matrix-sdk types into plain
  core types. For each third-party egress need they also resolve the
  setting that switches it, which is the input `kyubi-core::egress`
  needs ([Egress needs](#egress-needs)).
- **`kyubi-core` evaluates the gate** for that context and returns a
  `Resolution`. Its proof states that `active` holds exactly when every
  check passes, and that the tier follows the order below.

```rust
// kyubi-feature-api: what a module declares
pub struct Gate {
    pub maturity: Maturity,               // an experiment has the switch labs.<id>
    pub server: ServerRequirement,
    pub capability: Option<&'static str>, // "/capabilities" key, if any
    pub transport: TransportNeeds,        // HttpOnly | MediaOutsideHttp | Webview
    pub egress: &'static [EgressNeed],    // every destination class and transport it reaches
    pub room: Option<RoomPredicate>,
}

pub struct EgressNeed {
    pub destination: DestinationClass,
    pub transport: Transport,             // Tcp | Udp, kyubi-core::egress's own enum
    pub switch: Option<&'static str>,     // the setting that switches a ThirdParty path
}

pub enum DestinationClass {
    Homeserver,       // the account's own homeserver
    OtherHomeserver,  // another homeserver, reached through the account's homeserver
    ThirdParty,       // any other host
    OperatingSystem,  // the OS, or a program it starts, fetches on kyubi's behalf
}

pub enum ServerRequirement {
    /// Pure client-side event types. The server need not support them.
    ClientOnly { stable_since: Option<SpecVersion> },
    /// Server API needed.
    Tiered {
        spec: Option<SpecVersion>,            // e.g. v1.4, as (major, minor)
        stable_flag: Option<&'static str>,    // "org.matrix.msc3440.stable"
        unstable_flag: Option<&'static str>,  // "org.matrix.msc4306"
    },
}

pub enum RoomPredicate {
    CanSend(&'static str),            // the user may send this event type
    CanSendState(&'static str),
    RoomVersionFeature(RoomFeature),  // e.g. extensible events
    IsSpace,
    Encrypted,
    All(&'static [RoomPredicate]),
    Any(&'static [RoomPredicate]),
}

// kyubi-core: plain types and the decision
pub enum ServerTier { Spec, StableFlag, Unstable, Unsupported }

pub struct Resolution {
    pub active: bool,
    pub tier: ServerTier,
    pub reason: GateReason,   // shown in the Labs view
}

pub fn resolve(gate: &CoreGate, flag: bool, server: &ServerFacts,
               room: Option<&RoomFacts>) -> Resolution;
```

`CoreGate` is the module's `Gate` converted to `kyubi-core`'s types. It
holds what `resolve` reads: the server requirement, the capability, the
transport and the room predicate, and neither the maturity nor the
egress needs. The core's types and `resolve`'s properties, GT-1 to GT-7,
are in [verification.md](verification.md#8-gate-evaluation), as
specified on 2026-12-03; its `Tiered` names the version field `version`,
because `spec` is a Verus keyword, and its `GateReason` carries the tier
when the module is active. `kyubi-ui` calls `resolve` per (account,
room) and caches the result. The Labs view lists account × module with
the `reason`, for example "unstable: org.matrix.msc4306 advertised", or
"inactive: account uses Tor and the module needs media outside HTTP".
*Built, 2026-12-13* (`features::Open`, `space o f`;
[ui-and-keyboard.md](ui-and-keyboard.md#labs-view)): the account-level
resolution only, its reason in words that name the `GateReason` variant
and the tier but not the identifier advertised, and under each module
its services' last `ServiceStatus` words.

```mermaid
flowchart TD
    b{"build: crate compiled in?"} -- no --> off1["absent"]
    b -- yes --> f{"flag: features.&lt;id&gt; resolved<br/>for (account, room)"}
    f -- off --> off2["inactive (flag)"]
    f -- on --> t{"transport allowed by<br/>account network policy?"}
    t -- no --> off3["inactive (network policy)"]
    t -- yes --> s{"server versions contain spec?"}
    s -- yes --> spec["tier Spec"]
    s -- no --> sf{"stable flag advertised?"}
    sf -- yes --> stablef["tier StableFlag"]
    sf -- no --> uf{"unstable flag advertised?"}
    uf -- yes --> unst["tier Unstable"]
    uf -- no --> co{"ClientOnly?"}
    co -- yes --> unst
    co -- no --> off4["inactive (server)"]
    spec --> cap
    stablef --> cap
    unst --> cap
    cap{"capability, if any,<br/>enabled?"} -- no --> off5["inactive (capability)"]
    cap -- yes --> r{"room predicate holds?"}
    r -- no --> off6["inactive here (room)"]
    r -- yes --> on["active, with tier"]
```

### Build tier

The crate is compiled in, or it is not. `kyubi`'s `Cargo.toml` lists
each module as an optional dependency behind a Cargo feature
`feature-<name>`. The default feature set contains the modules planned
for the release. `crates/kyubi/src/features.rs` names each linked module
crate under the matching `#[cfg(feature = ...)]`, so the linker keeps
its `inventory` registration. Status: **proposed**. Whether `inventory`
needs that explicit reference has not been checked, and the line is
cheap either way.

### Flag tier

A module that is finished has no switch: it runs wherever its server and
room let it. A module that is still an experiment has one, `labs.<id>`,
a boolean setting that the editor lists under "Labs". The rule is
[D651](architecture.md#decision-records):

1. **An experiment is support for an MSC that is not final**, or one
   that uses an identifier of kyubi's own (D23): its maturity is
   `Experimental` in the table below.
2. **It is off by default**, and its switch goes when the proposal is
   accepted. A value that is left in a file is then an unknown key and
   changes nothing.
3. **Off is complete.** Where the switch is off nothing of the module is
   offered: no button, menu entry, palette entry, key, slash command or
   completion. Nothing is sent or asked for on its behalf. This holds at
   once, or the setting's description says when.
4. **Off hides no content.** What somebody else sent stays, as one plain
   row that says what it is and that the feature is off here, also where
   `messages.timeline.unsupported_events` is `hide`
   ([The generic fallback](#the-generic-fallback-and-view-source)).
5. **A switch goes no narrower than its off can be kept.** A module that
   decides anything for the whole account, or is offered where no one
   room is in question, has max scope `account`.
6. **Its description says what off means**, in a sentence that starts
   with "When off".

A finished feature that somebody may have a good reason to turn off, or
to turn off a part of, gets an ordinary setting that says what it does,
such as `messages.threads.subscriptions`. Reaching a third party is such
a reason
([below](#modules-that-reach-third-parties)).

A test over the linked modules (`crates/kyubi/src/features.rs`) holds
that exactly the `Experimental` ones have a switch, that it is off, and
the fourth and sixth rule.

Where the bots module's switch, which each room can have its own way, is
off, the bots' commands are not read, not listed in the menu and not
sent, and no buttons stand under messages; a command without a message
is a line that says they are off here.

Each experiment declares its switch with `kyubi-feature-api`'s
`feature_flag!` macro, which registers a one-setting group with prefix
`labs`, max scope `room` unless `max_scope` names a wider one, the
group's `feature` set to the module's ID, and the metadata
`#[derive(Setting)]` gives a `bool` field, so the flag is a registered
setting like any other (D9). As built (2026-12-03) the macro takes the
default, the merge kind (`Replace` or `TightenOnly`, which adds `false`
as the safe end), the restricted bit and the tags as written:

```rust
kyubi_feature_api::feature_flag! {
    pub static FOO_FLAG: foo {
        title: "Foo",
        description: "Show and send foos (MSCNNNN, a proposal that may still change). When off, a foo somebody sends shows as text.",
        default: false,
        merge: Replace,
        restricted: false,
        tags: [Experimental],
    }
}
```

That the written default and merge kind agree with the module's gate
(its maturity, its transport and any third-party egress) is a check over
plain data, so it is `kyubi-core`'s: `registry::check_declaration`
(RG-10 in [verification.md](verification.md#29-registry-duplicates),
verified 2026-12-05), which the startup check asks. Whether there is a
flag comes from the module's `Maturity`:

| Maturity | Meaning | `labs.<id>` |
|---|---|---|
| `Spec` | In a released spec version | none |
| `Accepted` | FCP passed or merged, not yet released | none |
| `Experimental` | In review, or kyubi-specific | off by default; shown under "Labs" in settings |

A kyubi-specific module is one that sends an event type, account-data
type or other identifier in kyubi's own namespace
([Q18](open-questions.md#for-the-user)). Such an identifier tells the
homeserver the client's name, so [D23](architecture.md#decision-records)
keeps the module off by default, and turning it on says in the UI that
the homeserver will learn the client's name. Status: **decided** by D23.
MSC identifiers such as `org.matrix.msc3381.poll.start` are not
kyubi-specific, and the maturity table above governs them.

The flag resolves like any setting through the verified resolver, so it
can differ per profile, account, space or room
([configuration.md](configuration.md#scopes)), as far as its max scope
goes. The merge kind is `replace`. Whether what was read lets the module
run is the core's `switch_value`
([verification.md §133](verification.md#133-what-a-feature-switch-turns-off)).
Modules whose `Gate::transport` is not `HttpOnly`, or that publish data
about the user (location, calls), use `tighten-only`. The timezone is
published through a core setting with merge kind `replace`, not a module
flag
([Settings contributions](#settings-contributions);
[Q68](open-questions.md#for-the-user)).

A module that contacts any host other than the account's own homeserver
is off until the user turns it on, whatever its maturity: finished, it
has the ordinary setting `privacy.third_parties.<id>` where an
experiment has `labs.<id>` (**proposed**, D651; no such module is built,
and the registry has to read that key as the module's flag when the
first one is). The reason is the third-party egress review that
[D16](architecture.md#decision-records) requires before such a module is
merged ([Adding a module](#adding-a-module), step 4). Status:
**decided** by D16. Its merge kind is `tighten-only`, so an untrusted
layer such as an unpinned space can never turn it on. Status:
**proposed**.

`privacy.third_parties.calls` is off by default whatever the calls
module's maturity, on every network policy, including after MatrixRTC
reaches a released spec version. Status: **decided** by D16, because a
call reaches the SFU and TURN operators, who are third parties
(inventory rows 16 and 17 in
[privacy-and-security.md](privacy-and-security.md#the-inventory);
[Modules that reach third parties](#modules-that-reach-third-parties)).
On `tor` and `tor-external` accounts a derived policy value also pins it
to `false` ([Server tier](#server-tier)). configuration.md registers it
as `room`, `tighten-only`, ordered `false` ⊑ `true`
([configuration.md](configuration.md#initial-registry-outline)).

The spec advises clients to avoid unstable features in stable releases
([research/prior-art.md](research/prior-art.md#prior-art)). Which
`Accepted` modules ship on by default with unstable identifiers is
[Q20](open-questions.md#for-the-user), decided per release. For the
first release the owner chose on 2026-12-03 that polls (MSC3381) and
thread subscriptions (MSC4306, MSC4308) ship on
([D49](architecture.md#decision-records)).

Some modules change how the account's `matrix_sdk::Client` is built.
Threads is one: `ClientBuilder::with_threading_support`
([research/matrix-sdk.md §3](research/matrix-sdk.md#3-matrix-sdk-ui-building-blocks-verified-source)).
For those modules a flag change takes effect at the account's next
start, and the settings editor says so (built 2026-12-13, through
`FeatureModule::start_settings`;
[Settings contributions](#settings-contributions)).

### Server tier

Per account, from that account's own `matrix_sdk::Client`. Each account
may be on a different homeserver, so one room seen through two accounts
can resolve to two tiers.

**Facts.** The account actor reads `Client::supported_versions()` (a set
of ruma `MatrixVersion`s and a set of `FeatureFlag`s), the cached
`/capabilities` response from `Client::homeserver_capabilities()`, and
the account's network policy. It converts them into `kyubi-core`'s
`ServerFacts`: versions as (major, minor) pairs, flags and capability
keys as strings, and the policy as an enum. ruma's `MatrixVersion` runs
to `V1_19`. `FeatureFlag` is `#[non_exhaustive]` and carries named
variants for some flags, such as `Msc3916Stable`, `Msc4140`,
`Msc4143Stable`, `Msc4186` and `Msc4380`. Any other string goes into
`_Custom`
([metadata.rs](https://docs.rs/crate/ruma-common/0.21.0/source/src/api/metadata.rs)).
The conversion therefore writes every flag as its string form, so the
core compares strings and never sees which flags ruma happens to name.
matrix-sdk itself checks thread subscriptions with
`FeatureFlag::from("org.matrix.msc4306")`
([client/mod.rs L4267](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L4267-L4287)).

As built (2026-12-03, `kyubi_matrix::account::facts`), checked in the
pinned source:

- The actor reads `Client::supported_versions()`: the SDK's cache, or
  else one `/versions` request. matrix-sdk 0.20 caches only an
  authenticated response, and `build()` asks before the session is
  restored, so the cache is empty at the account's first reading; a
  cache-only read would leave every `Tiered` module `Unsupported` until
  the next trigger (`refresh_supported_versions_cache` in
  [client/mod.rs](https://docs.rs/crate/matrix-sdk/0.20.0/source/src/client/mod.rs);
  tested by `facts::server_facts_read_versions_flags_and_capabilities`
  in `kyubi-matrix`, 2026-12-03). The request is the one the SDK makes
  itself on its first authenticated use. ruma keeps `MatrixVersion`'s
  parts private (ruma-common 0.21.0 `api/metadata.rs`, `into_parts`), so
  each version is read from `as_str()` (`"v1.4"`); `V1_0` has no string
  and is `(1, 0)`. The SDK's `SupportedVersions::features` keeps only
  flags advertised as `true`.
- `Client::homeserver_capabilities()` exposes typed accessors only, and
  they fetch when the cache is empty
  ([homeserver_capabilities.rs](https://docs.rs/crate/matrix-sdk/0.20.0/source/src/client/homeserver_capabilities.rs)),
  so a gate's arbitrary capability key cannot be read from it. The actor
  instead sends `GET /capabilities` through the account's own client and
  reads the key's `enabled` member, and does so only when a linked
  module's gate names a capability. No first-release module does, so no
  request is made.
- The UI sends `RefreshServerFacts` with the account's network policy
  and the capability keys when the account starts; the actor repeats it
  with the same inputs when sync returns to running after an error or
  going offline, and sends `ServerFacts` only when the reading differs
  from the last one sent.

**Order.** The tier is `Spec` if `versions` contains a version at or
after `spec`. Otherwise it is `StableFlag` if `stable_flag` is
advertised, then `Unstable` if `unstable_flag` is advertised. Otherwise
it is `Unsupported`, or `Unstable` for a `ClientOnly` module. This is
the order MSC texts use
([research/prior-art.md](research/prior-art.md#prior-art)). A module
with a `capability` is then inactive if the capability is present and
disabled.

**Network policy.** The account's network policy is part of the server
tier, because it decides what the account's connection can carry. A
module whose `transport` is `MediaOutsideHttp` or `Webview` resolves to
inactive on accounts with policy `tor` or `tor-external`. The check is
`transport_allowed(transport, policy)`, which GT-1 and GT-3 in
[verification.md](verification.md#8-gate-evaluation) name: it is false
exactly when `transport` is `MediaOutsideHttp` or `Webview` and `policy`
is `tor` or `tor-external`, and true otherwise. Media in a WebRTC call
does not travel over the SOCKS HTTP path, and a webview makes its own
requests. Either would break D6's fail-closed rule
([privacy-and-security.md](privacy-and-security.md#tor)). A module that
only makes HTTP requests to a third party, such as a map-tile or GIF
fetch, is not blocked by this check. Its requests go over the account's
SOCKS path like any other, with their own isolation token, as D16's
review requires. The route each request takes is decided per request by
`kyubi-core::egress` from the module's [egress needs](#egress-needs),
not by the gate.

Calls are blocked on Tor accounts twice, and both mechanisms are in the
[glossary](architecture.md#glossary). The server check above applies to
any module whose transport is not `HttpOnly`. The calls module also has
a [derived policy value](configuration.md#derived-policy-values):
`privacy.third_parties.calls = false` for every context of a `tor`,
`tor-external` or, by D48, `proxy` account. That value pins the flag, so
the settings editor shows the calls toggle as managed rather than
offering a switch that could never take effect
([privacy-and-security.md](privacy-and-security.md#calls)). Because the
flag check comes first, the Labs view gives the *flag* as the reason
calls are inactive on such an account and names the derived policy value
as the flag's source. Status: **decided** by D6 and D16 that calls never
run over Tor; the two mechanisms are **proposed**.

On `proxy` and `direct` accounts every module whose transport is not
`HttpOnly` is off by default, like any module that reaches a third
party. Calls are never offered on a `proxy` account, because WebRTC
media bypasses the proxy ([D48](architecture.md#decision-records), from
[Q19](open-questions.md#for-the-user)). The calls module's own egress
rules are in the [roadmap](#modules-that-reach-third-parties).

**Endpoints.** ruma's endpoint metadata applies the same three tiers to
request paths. `VersionHistory::is_supported(&SupportedVersions)` and
the path selection behind it pick the stable or unstable path
([path_builder.rs L270–L282](https://docs.rs/crate/ruma-common/0.21.0/source/src/api/path_builder.rs)).
matrix-sdk relies on this, for example to choose authenticated media
([media.rs L843](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/media.rs#L843)).
A module that only calls ruma endpoints can leave path choice to ruma
and use its tier for event types and UI.

### Room tier

`kyubi-core` evaluates the module's `RoomPredicate` over `RoomFacts`.
The actor converts the room's state into those facts: the
`RoomVersionRules` properties the predicates read, whether the user is
one of the creators (v12), the user's power level and the levels
required for the event types the module sends, encryption state, and
room type (space or not). No predicate reads the join rule or the room
version itself, so `RoomFacts` holds neither until one does
([verification.md](verification.md#8-gate-evaluation), 2026-12-03). "May
the user send this type" is computed in the core from those facts
(GT-6): a type for which the facts list no level cannot be sent, except
by a creator with unlimited power. Examples:

- `image_packs` offers "edit pack" only where the user may send
  `m.room.image_pack`.
- `calls` is inactive in rooms where the user cannot send call
  membership events.
- A future extensible-events module is active only in rooms of an
  extensible-events room version.

`kyubi-ui` asks the core to re-evaluate the room tier when the room's
state changes: create, power levels, encryption, join rules, tombstone.

As built (2026-12-03): when a timeline opens, `kyubi-ui` sends
`WatchRoomFacts` with the (type, state) pairs every linked module's room
predicate asks about. The actor reads the facts from local state only
(the room's info and `Room::power_levels_or_default` from the state
store), sends `RoomFacts`, and sends them again whenever
`Room::subscribe_info` reports a change that alters them. The user's
power is their entry in the power levels' `users` map, else
`users_default`; a creator's unlimited power is `creators_unlimited`
(`explicitly_privilege_room_creators` of the room version's
authorization rules) with `is_creator`. Each type's required level is
the power levels' own lookup (`for_message` or `for_state`, which fall
back to `events_default` and `state_default`); the core alone decides
"can send" from them (GT-6), and no SDK "can send" helper is used. No
room version ruma 0.18 knows has extensible events, so
`extensible_events` is always false.

### Egress needs

Status: **proposed**, carrying out D16 for modules.

`Gate::egress` lists, as data, every destination class and transport the
module's requests reach, the account's own homeserver included. It is
the module's declaration for
[the egress decision](privacy-and-security.md#the-egress-decision) in
`kyubi-core::egress`, which the third-party egress review asks for
(review item 6 in
[privacy-and-security.md](privacy-and-security.md#third-party-egress-review)).
The gate does not decide egress: `resolve` does not read the list, so
the four checks and GT-1 to GT-7 in
[verification.md](verification.md#8-gate-evaluation) are unchanged. When
the module needs a permit, its shell code passes one declared entry to
the decision:

- `destination` and `transport` become the decision's destination class
  and transport (`Destination` and `Transport` in
  [verification.md](verification.md#the-egress-route)). Its other inputs
  are the account's network policy, the settings in force, and the
  stage, which for a module is always the running account, because a
  module is active only for an account that exists.
- `switch` names the setting that turns a `ThirdParty` path on, and is
  `None` for every other class. It is the module's flag or a key of
  `privacy.third_parties` (`privacy.third_parties.gifs`,
  `privacy.third_parties.map_tiles`), as configuration.md's naming
  convention says
  ([configuration.md](configuration.md#initial-registry-outline)). The
  shell resolves it for the context and passes it as `third_party_on`,
  so EG-3 tests the path's own switch, not only the module's flag.
- Requests through the account's client, to its homeserver and to other
  homeservers through it, are covered by that client's permit. Every
  other entry that `kyubi-net` carries gets a permit of its own, which
  over Tor names a per-destination isolation slot (EG-4).
- An entry for traffic that does not go through `kyubi-net`, such as
  libwebrtc's media sockets (inventory row 17) or a webview (rows 18 and
  21), is not put to the egress decision, which governs only
  `kyubi-net`'s connections
  ([privacy-and-security.md](privacy-and-security.md#the-egress-decision)).
  It is declared so that the gate, the review and the inventory see it,
  and it follows its inventory row's own rule. On `tor` and
  `tor-external` accounts the gate's network-policy check is what keeps
  such traffic from starting.

Examples, taken from the inventory in
[privacy-and-security.md](privacy-and-security.md#the-inventory):

| Module | `egress` entries | `transport` |
|---|---|---|
| `polls`, `bots` | (`Homeserver`, `Tcp`) | `HttpOnly` |
| `location` | (`Homeserver`, `Tcp`); (`ThirdParty`, `Tcp`, switch `privacy.third_parties.map_tiles`) for the map style and tiles, row 13 | `HttpOnly` |
| `calls` | (`Homeserver`, `Tcp`) for RTC transport discovery, row 1; (`ThirdParty`, `Tcp`, switch `privacy.third_parties.calls`) for LiveKit signalling, row 16, and TURN over TCP, row 17; (`ThirdParty`, `Udp`, switch `privacy.third_parties.calls`) for media through the SFU and TURN, row 17 | `MediaOutsideHttp` |
| `moderation` | (`Homeserver`, `Tcp`); (`ThirdParty`, `Tcp`) for policy-server discovery, row 14, with the switch the module's egress review assigns | `HttpOnly` |

Row 14 is a third party, not another homeserver, for the reason given
[below](#modules-that-reach-third-parties).

Rules for the declaration, checked at startup by the same `kyubi-core`
registry check that finds duplicates (the first three are
`registry::check_declaration`, RG-9 in
[verification.md](verification.md#29-registry-duplicates), verified
2026-12-05; the startup check does not call it yet,
[TODO.md](../TODO.md)):

- Every `ThirdParty` entry names a switch, and no other entry does.
- A module with a `Udp` entry declares a `transport` other than
  `HttpOnly`, so the gate keeps it inactive on `tor` and `tor-external`
  accounts (GT-3). EG-2 refuses UDP for those policies only on
  `kyubi-net`'s path, and libwebrtc's UDP never reaches that path.
- A module whose transport is `Webview` cannot list its destinations,
  because a webview opens its own connections. It declares
  (`ThirdParty`, `Tcp`) and (`ThirdParty`, `Udp`) under its flag, which
  says only that it reaches third parties. No webview exists (inventory
  rows 18 and 21).
- A module asks for permits only for entries it declared.

### How the tier selects identifiers

| Resolved tier | Receives | Sends | Account data |
|---|---|---|---|
| `Spec` | stable and unstable | stable | reads both, writes stable, migrates unstable |
| `StableFlag` | stable and unstable | stable | as `Spec` |
| `Unstable` | stable and unstable | unstable | reads both, writes unstable |
| `Unsupported` or inactive | nothing; the module's items go to the fallback | nothing | untouched |

The module always *receives* both names, because other users' clients
pick their names from their own servers. The tier decides only what this
account sends. `EventTypeSpec` gives both names. `kyubi-core` maps the
resolved tier to the identifier set to send and to the account-data rule
in the table; the module picks the matching content type and sends under
the type string the core chose. It sends custom content through the
room's send queue with an explicit type,
`RoomSendQueue::send_raw(content, event_type)`, so local echo and
retries work as for core messages
([send_queue/mod.rs L594](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/send_queue/mod.rs#L594)).
`Timeline::send` accepts only `AnyMessageLikeEventContent`
([research/matrix-sdk.md §8](research/matrix-sdk.md#8-custom-events-and-mscs)).
Migration rule for account data: never delete the unstable copy. Write
the stable one, and read stable first. MSC2867 asks clients to migrate
`com.famedly.marked_unread` this way
([research/prior-art.md](research/prior-art.md#pitfalls)).

### When the gate is re-evaluated

| Trigger | Re-evaluates |
|---|---|
| A setting that affects `labs.<id>` changes | flag tier, for affected contexts |
| The account's server facts change | server tier, for that account |
| Room state changes | room tier, for that (account, room) |
| Network policy changes | server tier, for that account (the account restarts anyway) |

matrix-sdk caches `/versions` with a TTL and only caches authenticated
responses. That matters because servers may enable features per user.
When a cached value has expired, the next read returns it and spawns a
background refresh. No public signal reports that the value changed
([client/mod.rs L2777–L2818](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L2777-L2818)).
The account actor therefore re-reads `supported_versions_cached()` and
the capabilities, compares them with its last `ServerFacts`, and
publishes `ServerFactsChanged` on a difference. It does so:

- at actor start, which D11 already staggers per account;
- after the sync loop recovers from an error;
- after a module endpoint returns `M_UNRECOGNIZED`;
- on a per-account timer with its own random phase, which `kyubi-core`
  computes from a random seed the actor supplies, as it does D11's
  startup delay.

No refresh is ever scheduled for several accounts at once (D11). Status:
built for the first three triggers (2026-12-03): the UI's refresh at
account start, the actor's at sync recovery, and the
`RefreshServerFacts` command a module sends after `M_UNRECOGNIZED`. The
timer is built since 2026-12-07: each actor reads again
`kyubi_core::timing::phase_in(seed, period)` seconds after it starts and
once a period after that, with a seed the account manager draws for that
account and that timer (`actor::FactsTimer`). The period is one day,
matrix-sdk's lifetime for the cached `/versions` answer, as a suggestion
that [Q235](open-questions.md#for-the-user) leaves open. A reading asks
`/capabilities` only for the keys a module's gate names, so with this
release's modules, which name none, it sends nothing: `/versions` comes
from the SDK's cache. Tested with two accounts whose phases differ
([TODO.md](../TODO.md), Done). A settings write re-evaluates every
account at once, and asks each account's actor to resolve its watched
rooms' settings again; a room keeps its resolutions until the answer
comes.

A module's flag in a room is a room-scope setting, and the room's ID,
condition facts and space graph are the actor's
([D54](architecture.md#decision-records), built 2026-12-04). The watch
of a room (`WatchRoomFacts`) names every module flag and
`messages.timeline.unsupported_events`. The actor reads the room's
inputs from its client's local state
(`kyubi_matrix::account::room_settings`: the condition facts, and the
child and parent edges, memberships, `canonical` flags and power levels
of the room and every joined space) and sends them to the lookup route
the `kyubi` binary serves on the window's thread, where
`Settings::room_values` resolves them through the settings store and the
core (the space chain is `kyubi-core`'s). The same route carries the
account's sealed room settings
([configuration.md](configuration.md#sealed-room-settings)). The actor
reports the values by `RoomKey` (`AccountEvent::RoomSettings`): when the
watch starts, when the room's inputs change (its own info, or a sync
that touches any room, which may change the space graph), and after
`RefreshRoomSettings`. `kyubi-ui` keeps them by `RoomKey` and evaluates
a room only once both its facts and its settings arrived: no module is
active in a room on the strength of another scope's value. It keeps a
room's facts and settings only while it watches the room (the core's
`answer_kept`, GT-17, built 2026-12-15): an answer the actor sent before
it heard that the room's last panel closed is dropped, and the modules'
hooks hear nothing of it. `messages.timeline.unsupported_events` takes
the room's value once it arrived and the account's before, since it
governs only how a row looks. No room ID reaches `kyubi-ui`. Tests:
`kyubi-ui` `features::tests` (`a_rooms_own_flag_value_takes_effect`),
`kyubi-settings` `room_values_take_the_rooms_own_table`, and the T1a
`a_rooms_own_flag_value_comes_back_by_room_key`, where the real actor
and a real store answer one room's own table.

## ruma unstable features versus runtime gating

ruma's `unstable-mscNNNN` Cargo features are compile-time switches that
add types, enum variants and endpoints. ruma 0.18 has about a hundred of
them. They decide what kyubi *can* parse and send. The gate decides what
kyubi *does* at runtime for each account and room. A compiled-in type is
inert until its module's gate opens.

Rules. Status: **proposed**.

- A module enables the ruma features it needs in its own `Cargo.toml`,
  against the workspace's single `ruma` version.
- Cargo unifies features across the graph. A feature enabled anywhere is
  on everywhere, and the matrix-sdk crates already enable many:
  `unstable-msc3381` (from matrix-sdk-base and matrix-sdk-ui),
  `unstable-msc3489`, `unstable-msc4140`, `unstable-msc4143`,
  `unstable-msc4278`, `unstable-msc4306`, `unstable-msc4308` and others
  ([matrix-sdk 0.20.0 Cargo.toml](https://docs.rs/crate/matrix-sdk/0.20.0/source/Cargo.toml)).
  Code must therefore never rely on a ruma feature being *off*. Matches
  over ruma's `#[non_exhaustive]` enums always need a wildcard arm. The
  ruma cfg `ruma_unstable_exhaustive_types` stays unset.
- matrix-sdk's own opt-in features, `unstable-msc4388` (QR rendezvous)
  and `unstable-msc4354` (sticky events), follow the same rule: the
  `kyubi` crate enables them when a module that needs them is in the
  default set.
- Removing a module does not remove a ruma feature that another crate
  still enables. A removal is complete when kyubi no longer *acts* on
  the types. They may stay compiled in.

## The generic fallback and view source

The generic fallback renders every admitted event that no active module
claims. By D10, that is every event no module claims except SDK
aggregations (an edit, a reaction) and protocol traffic the design
deliberately hides (the deny list above). Status: **decided** by D10
that it exists; this behaviour is built (2026-12-03) as below, except
where a paragraph says otherwise.

Extracting `body` or `m.text` from the JSON is parsing and stays in the
shell. Which row of the table applies, given the extracted facts, is a
`kyubi-core` decision: `kyubi-core::renderer`'s `fallback_row`,
properties RN-4 to RN-8 in
[verification.md](verification.md#31-renderer-choice-and-fallback-row),
specified on 2026-12-03. As specified there, an unknown state event
comes first, then a relation-only event, which is read as an edit of a
custom event (`rel_type` `m.replace`), then `body` before `m.text`.

| Event | Rendering |
|---|---|
| Message-like, content has a string `body` | sender line plus `body` as plain text, with a small "unsupported: `<type>`" tag |
| Message-like with `m.text` or `org.matrix.msc1767.text`, as a string or a representations array | the `text/plain` representation if present, else the first one, sanitized like formatted messages. Same tag |
| Message-like with neither | a one-line stub "`<sender>` sent an unsupported `<type>` event" |
| `m.room.message` with an unknown `msgtype` | `body`, as above |
| Unknown state event (`OtherState`) | a line "`<sender>` changed `<type>`" that opens to what changed, as every [change of the room](ui-and-keyboard.md#changes-of-the-room) (since 2026-12-26, D1030; `messages.timeline.event_visibility` decides on it, not `messages.timeline.unsupported_events`) |
| Relation-only event (see [Limits](#limits-of-the-module-path)) | hidden (zero-height row) |

An event of a kind some module draws, where that module is not active,
is one Kyubi knows (D651). It has the same rows with other words, here
for polls: the tag is "Polls are off here" where an experiment's switch
is off, "Polls do not work here" where the server or the network policy
stands in the way, or "Polls are not ready here yet" until the room's
settings have arrived; and the stub is "`<sender>` sent a poll". The
module gives the names (`FeatureModule::item_name`).

The setting `messages.timeline.unsupported_events` controls the first
four rows. Its values are `show` (the table above), `stub` (the one-line
stub for every row) and `hide` (a zero-height row), default `show`, max
scope `room`, merge kind `replace`
([configuration.md](configuration.md#initial-registry-outline)). `hide`
is for what Kyubi does not know: for an event whose module is not active
it counts as `stub` (the core's `fallback_setting`, SW-4). An event
whose renderer could not parse it, and one the key pool shows, follow
the setting as it is. The fallback never fetches media and never follows
URLs from an unknown event. Formatted content is sanitized like any
other message. *Built (2026-12-13, M6 task 12A):* a representation that
is not `text/plain` goes through the rich-text sanitizer a message's
`formatted_body` goes through (`kyubi_matrix::html` and the core's
`sanitize`, HS-1 to HS-8), parsed on GPUI's background executor the
first time its row is drawn, and the row shows the text the sanitizer
keeps, with each spoiler masked: "Formatted text" until the parse is in,
and "Formatted text with nothing to show" when it keeps nothing. Every
representation that is not `text/plain` is read as HTML, whatever its
`mimetype`. The formatting itself is not drawn and its links are not
followed. *Built (2026-12-14, M6 task 19D):* on a timeline panel,
`timeline::ToggleSpoilers` (`g h`) reveals the spoilers of the
representation the fallback shows, as the sanitizer's text in the clear,
and masks them again, with the snapshot's `rich.spoilers` as for a
message; a row the fallback shows by `body`, or a module's renderer
draws, has none to reveal, and a thread panel reveals none. A thread
panel has a representation parsed when it draws the row, as a timeline
panel does, so it shows the sanitizer's text without the room's timeline
panel drawing the row first. What a fallback row shows, and a module
renderer's label, is its row's `text` in the panel's snapshot
(automation protocol 22).

**View source** is the core action `timeline::ViewSource`, bound in the
`Timeline` key context and available on every event row, including
fallback rows. It opens a read-only panel with the row's original JSON
and its latest edit's JSON if any (taken by the actor from
`original_json()` and `latest_edit_json()`), the encryption info and
shield state, and a copy button. Nothing from it is written to logs. It
is the first tool for debugging a new module, and for telling the user
what an unsupported event was. Built (2026-12-03) as a part of the
timeline panel below its rows, and (2026-12-13, M6 task 12A) as a panel
of its own: `g s` (`timeline::ViewSource`) opens the selected row's
source panel where the layout core's open rules place it, or focuses the
open one, and `g c` (`timeline::CopySource`) or its button copies the
source, in the source panel or, on a timeline panel, the selected row's
([ui-and-keyboard.md](ui-and-keyboard.md#views)). The panel keeps the
source it took when it opened, and shows it once the account's mirror of
the room's timeline no longer holds the row. The JSON is drawn as text
with no role or label, so neither the accessibility tree nor a snapshot
holds it. It reaches every row the selection rests on: messages,
undecryptable events and, since 2026-12-04, the rows a module's renderer
or the fallback draws, which the core's `selectable` (KS-35) admits
under [D55](architecture.md#decision-records). A row the fallback hides
is not there to select. Since 2026-12-21
([D136](architecture.md#decision-records)) the JSON is drawn in the
monospace face and highlighted (keys, strings, constants, punctuation),
and for an encrypted row the original JSON is headed "Decrypted event"
and followed by the `m.room.encrypted` event as the homeserver holds it,
which opening the panel asks the account's homeserver for
(`Command::FetchSentEvent`, `GET /rooms/{roomId}/event/{eventId}`):
matrix-sdk keeps no ciphertext once it has decrypted an event. Until the
answer is in, or when there is none, the panel says so in that place.
`g c` copies what the panel shows, each part under its heading.

**The redacted source** (*built 2026-12-26*,
[D1120](architecture.md#decision-records)) is the same panel with
stand-ins for what names somebody, made to be handed to whoever looks
into a fault. `g shift-s` (`timeline::ViewRedactedSource`, "View source
redacted" in a message's menu) opens it, and `r`
(`source::ToggleRedacted`) or the box "Redacted" goes from one form to
the other. `t` (`source::ToggleRealText`, "Keep the real text") keeps
the words of what people wrote, and `m` (`source::ToggleMyAccounts`,
"Say which other people are me") says which of the message's other
people are accounts of the user's in the same profile; that box is there
only where the message names one. Both are off each time the redacted
source is opened. The copy is the text the panel draws, with the
sentences above the events. A reply to an account of the user's, seen by
another with the same localpart, reads:

```text
The source of a message. Names, IDs, servers, files and words have stand-ins, each the same one throughout.
Seen as @user1:server3.example.

{
  "content": {
    "body": "> <@user1:server1.example> word1'word2 word3\n\nword4 word5",
    "msgtype": "m.text",
    "m.relates_to": { "m.in_reply_to": { "event_id": "$event1" } }
  },
  "sender": "@user2:server2.example",
  "type": "m.room.message"
}
```

The core decides how a field is treated, what is shown of a value and
which pieces of a text stay (`kyubi-core::source_copy`, component 188 in
[verification.md](verification.md#188-redacted-source)). `kyubi-ui`
(`workspace/source_redacted.rs`) holds the lists of known fields and
constants and collects the names to hide: those in the event, the people
whose messages the timeline holds, and the room. The names of the user's
other accounts in the profile are looked for only with the real text:
without it a stand-in of its own kind would say that the word means
something to the user. A text with more names than are looked for (2,000
spellings) does not stay, and the copy says so. The texts beside a
location are removed with it. A field or type that is missing from the
lists is shown as `field1` or `custom1`: adding it there is a safe
change only where its values name nobody.

## Limits of the module path

The filter-and-renderer path adds *items*. It cannot add new
*aggregations*. matrix-sdk-ui folds related events onto their target
with a closed set of aggregation kinds: reactions, `m.room.message`
edits, unstable poll edits, responses and ends, beacon updates and RTC
declines
([event_handler.rs L425–L520](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/event_handler.rs#L425-L520)).
A module cannot add a kind. Consequences:

- **Edits of custom types are not applied.** An edit of a custom event
  has the custom type plus `m.relates_to.rel_type: m.replace`. The
  filter cannot see the relation (ruma drops unknown content), so the
  edit is admitted as a separate item. Its `latest_edit_json()` on the
  original stays `None`. The renderer stage hides such items, and the
  module applies edits itself (below). Which edit applies is
  `kyubi-core::custom_event`'s `applied_edit` since 2026-12-07 (CE-1 to
  CE-6 of
  [verification.md](verification.md#39-custom-event-edits-and-reaction-rows)):
  the most recent valid one by the Matrix specification's rule, which is
  not matrix-sdk-ui's for an `m.room.message`
  ([Q223](open-questions.md#for-the-user)). Nothing calls it yet.
- **Stable polls are not aggregated by the SDK.** The SDK aggregates
  only `org.matrix.msc3381.poll.*`. A stable `m.poll.start` becomes
  `MsgLikeKind::Other`, and stable responses get no aggregation. The
  polls module therefore sends unstable identifiers and aggregates
  stable responses itself until the SDK handles stable ones
  ([Q63](open-questions.md#waiting-on-upstream)). The SDK's unstable
  aggregation is not enough for the core's tally either (read 2026-12-03
  in matrix-sdk-ui 0.20.0, `event_item/content/polls.rs` and
  `event_handler.rs`): it keeps the first end event it sees whoever sent
  it, so PL-1 and PL-2 cannot be applied, and it keeps the responses it
  aggregated private, giving only ruma's result. So the account actor
  keeps every poll's related events itself, under both names, for rooms
  where the module is active (`kyubi_matrix::account::polls`, built
  2026-12-03): it back-fills them from `/relations` when a poll row
  first shows and adds each new one from a room event handler, drops
  redacted ones, and carries them on the poll's row as plain data with
  interned users and each end's `can_redact`. The module converts them
  and asks `kyubi-core::poll`. A vote toggles one answer (built
  2026-12-06): the actor parses the poll's start from its row
  (`kyubi_matrix::account::poll_start`, which the module re-exports for
  its view) and asks the core's `vote_ballot` (PL-13 to PL-19) which
  ballot to send, with the related events it holds, where their
  back-fill stands and the account's own responses that are still on
  their way, and sends that ballot. Nothing is sent until the poll's
  back-fill has ended, nor after it failed, since the account's earlier
  answers may be missing; and a vote starts from the account's own
  response queued last while its echo has not arrived, so a second
  toggle keeps the first one's answer
  ([D67](architecture.md#decision-records), answering
  [Q150](open-questions.md#for-the-user)). A failed back-fill is asked
  for again by the core's rule (PL-20 to PL-25 of
  [verification.md](verification.md#26-poll-tally), built 2026-12-07):
  after a seeded wait that doubles from 30 seconds, at most five times,
  and at once on a vote, which is itself refused. By the owner's answer
  to [Q179](open-questions.md#for-the-user)
  ([D80](architecture.md#decision-records)) it is also asked for once
  more when the account's sync comes back after it was offline, after a
  seeded wait of up to 30 seconds (PL-26 to PL-28, built 2026-12-22,
  [D381](architecture.md#decision-records); log event
  `account.poll_return_waiting`). The responses the room's send queue
  still holds, from an earlier run too, are noted as on their way when
  the actor starts to watch the room. Thread timelines carry poll
  relations too, and a vote or end from a thread panel names its thread,
  so the actor finds the row in the thread's timeline. The composer's
  poll button ([D1050](architecture.md#decision-records)) and the
  palette's "Create poll" open a dialog in the timeline panel that asks
  the core's `check_poll_draft` before it dispatches `polls::Create`
  with the draft
  ([ui-and-keyboard.md](ui-and-keyboard.md#timelineevent)). The
  composer's `/poll <question> | <answer> | ...` (since 2026-12-07)
  splits its text at each `|` into the question and the answers of a
  poll of one selection with its results shown, asks the same check, and
  dispatches `polls::Create`; a draft the check refuses stays in the
  composer with the reason in the status line, and `/poll` with nothing
  after it opens the dialog. From a thread panel's composer the poll is
  started in the room's timeline, as `polls::Create` is from anywhere,
  and the dialog does not open there: the host routes `OpenPollDialog`
  to timeline panels only.
- **Reactions on custom items.** The SDK aggregates `m.reaction` by
  target event ID. Whether that fills the reaction list of a
  `MsgLikeKind::Other` item is
  [Q49](open-questions.md#settled-by-a-test-or-prototype), answered by a
  test on 2026-12-14: it does, for remote reactions and their
  redactions. Where the reaction row of module items is drawn from, the
  SDK item or the module's own aggregation, is not decided by that
  answer; nothing draws it yet. How such a row is grouped and ordered is
  `kyubi-core::custom_event`'s `reaction_row` since 2026-12-07 (CE-7 to
  CE-12 of
  [verification.md](verification.md#39-custom-event-edits-and-reaction-rows);
  [Q224](open-questions.md#for-the-user)). Nothing calls it yet. Read
  2026-12-07 in matrix-sdk-ui 0.20.0 (`timeline/event_item/mod.rs`,
  `timeline/controller/aggregations.rs`): an item's reactions are a
  field of `EventTimelineItem` itself, and the reaction aggregation
  writes it without reading the item's content, which suggested that
  `Other` items are filled too; the test of 2026-12-14 (`kyubi-matrix`'s
  `custom_reactions::a_custom_item_carries_its_reactions`) confirms it.

**Module-side aggregation.** Status: **proposed**. When a module needs
an aggregation the SDK lacks, it runs a background service with three
parts:

1. It listens with `Client::add_room_event_handler` or
   `Client::observe_room_events` for its relation types, typed with its
   own `EventContent`.
2. It back-fills with `Room::relations` for items that become visible.
3. It keeps per-room state keyed by target event ID, in memory with an
   optional encrypted cache under `accounts/<acct-id>/`.

The service does the I/O. The aggregation itself is a `kyubi-core`
function over plain data (D15): which responses count in a poll tally
(`kyubi-core::poll`, PL-1 to PL-12 in
[verification.md](verification.md#26-poll-tally), specified on
2026-12-03), which edit of a custom event applies, how a reaction row is
grouped (`kyubi-core::custom_event`, CE-1 to CE-13 in
[verification.md](verification.md#39-custom-event-edits-and-reaction-rows),
specified on 2026-12-07). The service converts each related event into
core values, folds it into the state with the core function, and the
renderer reads the result. As specified there, the two functions of
component 39 take everything the service holds for an item each time and
keep no state of their own, so the service asks again whenever what it
holds changes. A module that aggregates therefore has a section in
`kyubi-core` as well as its crate. The module's `EventTypeSpec` lists
the relation types as `EventRole::Aggregation`, so the filter never
shows them as items. Read receipts, unread counts and notifications for
module items still come from the SDK unchanged, because those depend on
event IDs, not on content.

If a feature needs deeper integration than this, it does not belong in a
module yet. Examples are a new focus mode, or changes to receipt or
unread logic. The work goes upstream to matrix-sdk-ui, or into
`kyubi-matrix` behind a D-record.

## Adding a module

This is the checklist an implementer follows. It assumes a new MSC
"foo", module ID `foo`.

1. **Crate.** Create `crates/kyubi-feature-foo/` with dependencies on
   `kyubi-feature-api`, `kyubi-matrix`, `gpui` and the workspace `ruma`,
   and add it to the workspace members. Implement `FeatureModule` on a
   unit struct and `inventory::submit!(ModuleRegistration(&Foo))`.

2. **Types.** List every event type in `event_types()` with its stable
   and unstable names, kind and role. Use ruma's types when the needed
   `unstable-mscNNNN` feature exists, and enable that feature in the
   crate. Otherwise define content types with `#[derive(EventContent)]`:
   one type with `alias` if the shapes match, two types if they differ.
   Write serde tests with example JSON from the MSC for each name.

3. **Gate.** Fill in `Gate`: maturity, `ServerRequirement` (spec
   version, the `.stable` flag, the unstable flag; or `ClientOnly`),
   capability, transport needs, egress needs (every destination class
   and transport, with the switch of each third-party path;
   [Egress needs](#egress-needs)) and room predicate. The gate is
   declared as data and holds no code. `kyubi-core` evaluates it with
   `resolve` for every context (D15), and the module never decides for
   itself whether it is active: it registers handlers, renderers and
   services only where the core's `Resolution` says it is. Record each
   identifier's source: the MSC file at a commit, or the spec section.
   An identifier in kyubi's own namespace makes the module
   kyubi-specific: its maturity is `Experimental`, and such a module has
   a switch, `labs.foo`, off by default ([Flag tier](#flag-tier);
   [D23](architecture.md#decision-records)). If the room predicate needs
   a fact `RoomFacts` lacks, add the fact and its conversion rather than
   a module-side check.

4. **Egress review.** This step applies if the module contacts any host
   other than the account's own homeserver, or sends new content or
   metadata off the machine. URL previews fetched by the client, GIF
   search, map tiles, calls, widgets and integration managers all count,
   and so does anything that opens its own socket. Before the module is
   merged it passes the third-party egress review in
   [privacy-and-security.md](privacy-and-security.md)
   ([D16](architecture.md#decision-records)). The review requires that:
   - the module is off until the user turns it on, whatever its maturity
     ([Flag tier](#flag-tier), which also makes that setting
     `tighten-only`);
   - every request goes through `kyubi-net` under the account's network
     policy, on the route `kyubi-core`'s egress decision chooses from
     the network policy, destination class, transport (TCP or UDP), the
     settings in force and the stage, with the destination class and
     transport taken from an entry in `Gate::egress`;
   - over Tor, each request gets its own isolation token;
   - the module states what the third party learns, including the real
     address behind a VPN or Tor (WebRTC ICE candidates, IPv6, DNS,
     UDP), and what content leaves with it (EXIF location, file names,
     text in the UI's language, times that reveal the timezone);
   - the module's paths are added as rows to the egress inventory in
     [privacy-and-security.md](privacy-and-security.md).

   A dependency that brings its own HTTP client, WebSocket or UDP socket
   is part of the review: either its transport is replaced with one
   built on `kyubi-net`, or the module stays out. The LiveKit SDK is the
   known case
   ([research/privacy-third-party-egress.md](research/privacy-third-party-egress.md#findings-that-change-the-design)).
   A transport that cannot be carried over the SOCKS path is declared as
   `MediaOutsideHttp` or `Webview`, which keeps the module inactive on
   `tor` and `tor-external` accounts ([Server tier](#server-tier)).
   Status: **decided** by D16 for the requirements above; the review's
   further checks are in privacy-and-security.md.

5. **Core.** Put every decision the module makes over plain data in a
   `kyubi-core` section of its own, inside `verus!`, with `ensures`
   clauses that state its property (D15): aggregation such as a tally,
   which edit applies, badge and notification rules. The module crate
   converts SDK values into core values, calls the core, and carries out
   the answer. If a proof is hard, leave it open and failing and ask; do
   not move the logic into the module crate.

6. **Sending.** Implement sending per tier. Use
   `RoomSendQueue::send_raw` for custom types, with the type string the
   core chose for the resolved tier and the matching content struct.
   Keep a transaction-ID map for local-echo rendering.

7. **Renderers.** Register renderers for each `EventRole::Item` type and
   each `msgtype`. Parse from the row's latest JSON. Handle parse
   failure by returning `Fallback`. Hide relation-only rows. If the
   module aggregates, add the background service from
   [Limits](#limits-of-the-module-path). Name the events in
   `item_name()`, for the row that stands in their place where the
   module is off. A view that needs `kyubi-ui`'s timeline, composer or
   list components goes in `kyubi-ui`, enabled by the module's gate.

8. **Actions.** Declare actions in the `foo` namespace with doc
   comments, register palette entries, and register handlers only where
   the module is active.

9. **Bindings.** Add default key binding fragments for actions in the
   `foo` namespace, with predicates over the existing key contexts. They
   take effect only where step 8 registered a handler. Prefer leaving a
   binding out to taking a key a core view uses.

10. **Settings.** Decide by the [rule for switches](#flag-tier) whether
    the module is an experiment: support for an MSC that is not final.
    If so, declare `labs.foo` through the flag macro with the maturity
    `Experimental`, a scope its off can be kept at, and a description
    that says what off means, starting "When off". If not, declare none.
    Declare the module's own settings under `foo.` with
    `#[derive(Setting)]`. Give each a description, max scope and merge
    kind. Use `tighten-only` for any module setting that publishes data.
    A module that passed step 4 declares its flag off by default.

11. **Composer.** Add slash commands, if any.

12. **Hooks and services.** Add account hooks and services, if any.
    Clean up the module's files in `on_removed`.

13. **Tests.**
    - Unit: content round-trips for stable and unstable JSON, and the
      module's `Gate` through `kyubi-core`'s `resolve` across all tier
      combinations and all four network policies, as a table-driven
      test. The module's core section is verified; its tests check the
      conversion into it.
    - Egress, for a module that passed step 4: under a `tor` or
      `tor-external` policy no request leaves outside the SOCKS path and
      no UDP socket opens. With the flag at its default, the module
      makes no request at all. Every request the test records matches an
      entry in the module's `Gate::egress`, and every `ThirdParty` entry
      with its switch off makes none.
    - Server tiers: a `#[tokio::test]` per tier against matrix-sdk's
      `MatrixMockServer` (feature `testing`), whose `mock_versions()`
      endpoint takes `.with_versions(..)` and `.with_feature(..)`
      ([test_utils/mocks](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/test_utils/mocks/mod.rs#L1192)).
      Four fakes: one advertising the spec version, one only the
      `.stable` flag, one only the unstable flag, one nothing. Each
      asserts the resolved tier, the identifiers actually sent, and that
      both names are received.
    - Timeline: a custom event reaches the renderer through the composed
      filter as a `TimelineRow`, and the same event renders through the
      generic fallback with the flag off, also under `hide`.
    - Off: with the flag off, nothing of the module is left to press in
      any panel, an open list or dialog of it closes, and its events
      keep a row that says what they are
      (`workspace/view_tests/switches.rs`).
    - Registry: the workspace-wide test that loads every module and
      fails on duplicate IDs, event-type claims, renderer keys, action
      names, slash commands or default bindings.
    - View: renderer and action tests in GPUI's test dispatcher with the
      fake `AccountHandle`.

14. **Docs.** Add the module to the [roadmap](#roadmap) table:
    identifiers, SDK support, phase. A module that passed step 4 also
    gets a row in
    [Modules that reach third parties](#modules-that-reach-third-parties).
    Add a line to [dependencies.md](dependencies.md) for any new ruma or
    matrix-sdk feature, and a `CHANGELOG` entry. List the module's core
    properties in [verification.md](verification.md).

15. **Default set.** Add `feature-foo` to `kyubi`'s default features
    once the module is ready for the release. Being in the default build
    does not turn a third-party module on: its flag stays off until the
    user enables it.

## Removing a module

1. Delete `feature-foo` from `kyubi`'s features and default set, and
   remove its line from `crates/kyubi/src/features.rs`.
2. Delete `crates/kyubi-feature-foo/` and its workspace member entry.
3. Delete the module's section in `kyubi-core`, if it has one, and its
   properties in [verification.md](verification.md). Views `kyubi-ui`
   hosts for the module go too.
4. Remove ruma features the module enabled that nothing else needs. If
   another crate still enables one, leave it (see
   [above](#ruma-unstable-features-versus-runtime-gating)).
5. Update the roadmap row to "not planned" or remove it, and note the
   removal in the changelog. Remove the module's rows from the egress
   inventory in [privacy-and-security.md](privacy-and-security.md), if
   it had any.

What users see afterwards: the module's events render through the
generic fallback. `labs.foo` and `foo.*` in their files become "unknown
setting" diagnostics, not errors. Key bindings to `foo::*` actions are
reported as bindings to unknown actions and ignored
([configuration.md](configuration.md)). Module caches under
`accounts/<acct-id>/` are left behind until the next cache sweep. No
other feature module changes, `kyubi-feature-api` does not change, and
`kyubi-core` and `kyubi-ui` lose only the module's own sections. That is
the test of the "never depend on another module" rule.

## Threads

Module `threads` (crate `kyubi-feature-threads`). Phase: first release.
MSC3440, MSC3771, MSC3773 are in spec v1.4. MSC4306 and MSC4308 are in
review
([research/prior-art.md](research/prior-art.md#part-2-spec-and-msc-landscape)).
The design below is **proposed** unless marked otherwise.

**Client setup.** The actor builds the client with
`ThreadingSupport::Enabled { with_subscriptions }`. `with_subscriptions`
is true when `messages.threads.subscriptions` is on. The SDK still
checks `org.matrix.msc4306` on the server before it uses subscriptions
([research/matrix-sdk.md §3](research/matrix-sdk.md#3-matrix-sdk-ui-building-blocks-verified-source);
[client/mod.rs L4267](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L4267-L4287)).

**Main timeline.** The room timeline uses
`TimelineFocus::Live { hide_threaded_events: true }`. Thread replies
leave the main timeline. Each root item shows its `thread_summary`:
reply count, latest reply sender and snippet, and an unread dot. The
snippet is one line, made as a quote's is
([D1250](architecture.md#decision-records)). Where the server does not
support threads, the focus is `hide_threaded_events: false` and thread
replies appear inline, with a "in thread" link to the root; the root's
reply count is text there and no button. A room opened before the
account knows whether the module is active is built again once it does
(B612). matrix-sdk 0.20.1 stores an event without its summary and makes
none for a thread it reads back, so a root without one shows the replies
the store holds (B611).

**Thread panel.** A thread opens as a panel of view *thread*. The view
is hosted in `kyubi-ui`, because it is a timeline plus a composer, and
the threads module's gate enables it
([Shape of a feature module](#shape-of-a-feature-module)). Its context
is (account, room) plus the thread root, and it is built on
`TimelineFocus::Thread { thread_id }`. Where it opens follows the
timeline's *thread place*, the target link that D17's "threads open
beside their timeline and reuse that place" gives every timeline
([glossary](architecture.md#glossary);
[ui-and-keyboard.md](ui-and-keyboard.md#threads-beside-their-timeline)
has the rules). `messages.threads.open_in` (max scope `profile`, merge
kind `replace`) takes one of two values:

- `split`, the default: with no thread place yet, the thread opens in
  the split that is there, or in a new tab group beside the timeline's
  when the centre is not split. That group becomes the thread place,
  which later threads from the timeline reuse
  ([D615](architecture.md#decision-records)).
- `tab`: the thread opens as a tab in the timeline's own tab group, and
  no thread place is set, because a target link never names its source's
  own tab group.

It is an ordinary layout-tree panel
([D8](architecture.md#decision-records)), so it can be moved, tabbed or
closed by keyboard like any other. Its composer sends with an `m.thread`
relation and the reply fallback the spec requires for unthreaded
clients. Its header shows the room, the root snippet and the sending
account. Key context: `ThreadPanel`, around the panel's `Timeline`
([ui-and-keyboard.md](ui-and-keyboard.md)). Actions:

- `threads::Open` opens the thread of the selected event, or starts one
  on it. On a row the key pool decrypted it asks first, as a reply does
  ([accounts-and-crypto.md](accounts-and-crypto.md#acting-on-a-pooled-message),
  KS-24; built 2026-12-07), since the thread panel replies to that row;
  the actor refuses an unconfirmed reply to a pooled root. A thread
  panel opened another way (the thread list, a move to the next unread
  thread) holds such a reply behind its confirmation dialog, which sends
  it again confirmed (built 2026-12-13).
- `threads::ReplyInThread` focuses the thread composer. Answering one
  message of the thread is `timeline::Reply`, as in a room: what is sent
  then names that message with `is_falling_back` false
  ([D1437](architecture.md#decision-records), built 2027-01-02). Every
  other action on a room's message acts on a thread's too
  ([D1436](architecture.md#decision-records)).
- `threads::Close`.
- `threads::ToggleSubscription`.
- `threads::NextUnread` / `threads::PrevUnread`.

**Thread list.** View *thread list*, context (account, room), key
context `ThreadList`, hosted in `kyubi-ui` and enabled by the threads
module's gate. It is backed by matrix-sdk-ui's
`ThreadListService::new(room)`. `paginate()` loads more, and
`subscribe_to_items_updates()` streams changes. Each item has its root
event, latest event and reply count
([research/matrix-sdk.md §3](research/matrix-sdk.md#3-matrix-sdk-ui-building-blocks-verified-source)).
Rows show who started the thread, the root snippet, the reply count and
the latest reply, last activity, and unread and mention markers (D260);
the subscription state is in the label. A filter toggles "all" or
"subscribed or participated", which without thread subscriptions also
shows the threads the user was mentioned in (TH-10). Enter or a click
opens the thread panel. Pagination runs only while the panel is visible
and only for its own account.

**Threaded receipts.** The SDK picks the receipt's thread from the
timeline's focus: `ReceiptThread::Thread(root)` in a thread timeline,
`Main` in a threaded live timeline
([research/matrix-sdk.md §3](research/matrix-sdk.md#3-matrix-sdk-ui-building-blocks-verified-source)).
kyubi calls `Timeline::mark_as_read` only on the focused panel's
timeline, so reading a thread marks that thread read and never the main
timeline (D11: receipts only from the focused panel's account). Private
read receipts follow the privacy settings in
[privacy-and-security.md](privacy-and-security.md).

**Notifications and unread counts.** The SDK's event cache exposes
per-thread `num_unread_messages`, `num_unread_notifications` and
`num_unread_mentions`
([event_cache/caches/thread/mod.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/event_cache/caches/thread/mod.rs#L170-L200)).
The room list badge is the main timeline's count plus subscribed
threads' counts. Mentions in any thread always count. Desktop
notifications for thread replies follow the room's notification setting,
resolved for (account, room). A thread reply notifies only when the user
is subscribed or mentioned. The badge sum and the notify rule are
`kyubi-core` decisions over the counts, the subscription set and the
resolved setting (D15); the module reads the counts from the SDK and
carries out the answer. They are `kyubi-core::thread_rules`, properties
TH-1 to TH-12 in [verification.md](verification.md#27-thread-rules),
specified on 2026-12-03.

**Subscriptions (MSC4306, MSC4308).** These are tier `Unstable` only:
the flag is `org.matrix.msc4306`, and the endpoint is
`/_matrix/client/unstable/io.element.msc4306/rooms/{roomId}/thread/{eventId}/subscription`.
The SDK API is:

- `Room::subscribe_thread(root, automatic)`,
  `subscribe_thread_if_needed`, `unsubscribe_thread`,
  `fetch_thread_subscription`;
- `Client::fetch_thread_subscriptions`;
- the sliding-sync extension, which `RoomListService` adds when
  subscriptions are enabled.

([research/matrix-sdk.md §3](research/matrix-sdk.md#3-matrix-sdk-ui-building-blocks-verified-source);
[ruma-client-api threads](https://docs.rs/crate/ruma-client-api/0.26.0/source/src/threads/).)
matrix-sdk 0.20 makes the automatic subscriptions itself where
subscriptions are enabled: it calls `subscribe_thread_if_needed` after
an event the user sent in a thread, with that event as the cause, and
when a thread event mentions the user (`event_cache/tasks.rs` in the
locked source, read 2026-12-03). kyubi does not call it.
`threads::ToggleSubscription` subscribes or unsubscribes by hand. Where
the server does not advertise the flag, as on Synapse by default
([research/matrix-sdk.md §4](research/matrix-sdk.md#4-sliding-sync-status)),
subscription UI is hidden. kyubi then treats as subscribed the threads
the user started or replied in and the threads someone mentioned the
user in, at any time and not only in an unread event, for local badges
only. That rule is part of the same core decision (TH-2). The fallback
counts for the badges and the thread list, never for notifications, so
there a reply notifies only if it mentions the user or
`messages.threads.notify` is `all` (TH-8). The owner decided both points
on 2026-12-03: a mention counts as taking part does, and the fallback
raises badges only.

**Settings.** `messages.threads.open_in` (`split` / `tab`, max scope
profile, as
[configuration.md](configuration.md#initial-registry-outline) registers
it), `messages.threads.tab_replaces` (default `true`, max scope profile:
whether a thread opened as a tab replaces the timeline's earlier thread
tab, [D60](architecture.md#decision-records); built 2026-12-04 on the
core's `open_thread_tab`, LT-43), `messages.threads.subscriptions`
(default on, D49; max scope account, read at account start),
`messages.threads.notify` (`subscribed` / `all` / `mentions`, max scope
room).

**As built (2026-12-03).** The crate `kyubi-feature-threads` declares
the gate (spec v1.4, or the stable flag `org.matrix.msc3440.stable`;
MSC4306 is not part of the gate), the flag, the `threads.*` settings,
fourteen `threads::` actions with palette entries and default bindings,
and an account hook that tells the actor whether to hide thread replies
in the room timelines it opens (the module's account-level resolution).
Its action handlers hand a typed request to the views `kyubi-ui` hosts
through `kyubi_feature_api::host` (`ViewHost`, `HostRequest`), which
carries it out for the panel the handler ran on. The SDK glue is
`kyubi_matrix::account::threads`: thread timelines on
`TimelineFocus::Thread`, the thread list on `ThreadListService`,
subscriptions through `Room::subscribe_thread` and `unsubscribe_thread`
where `Client::enabled_thread_subscriptions` holds, threaded receipts
through `Timeline::mark_as_read` on the thread timeline, and the
per-thread counts from `EventCache::thread_info` with the room's own
counts for the room badge. A thread is a `ThreadKey`, interned from the
room and root, which never leave the actor. The SDK keeps unread counts
only, so the actor keeps a *thread memory*: per thread, whether the user
took part and whether a mention was ever seen unread, as a custom value
in the account's SDK state store under a key that names nothing. The
store keeps custom values unencrypted (matrix-sdk-sqlite 0.20.0
`set_custom_value`), so the value is sealed under the account's store
key with purpose `kyubi thread memory v1`
([Kyubi's state files](privacy-and-security.md#kyubis-state-files);
[D58](architecture.md#decision-records), proposed). `kyubi-ui` asks
`kyubi-core::thread_rules` for every badge (`thread_badge`,
`room_badge`), the list filter (`listed`) and the subscription toggle
(`subscription_offered`). `kyubi` reads `messages.threads.subscriptions`
for the window's profile when it builds the account manager and builds
each new client with that `ThreadingSupport`. An account restored at
start takes it as its own context resolves it, its own layer included
(since 2026-12-07; tested 2026-12-07 with an account layer that differs
from its profile's, TODO.md).
**As built (2026-12-04): the main timeline's thread rows.** The actor's
forwarder fills each main-timeline row's `thread`
(`kyubi_matrix::account::threads::Roots`): a root's row carries
matrix-sdk-ui's `ThreadSummary` (`num_replies` and the latest reply,
which the SDK keeps up to date from the event cache and sends as a `Set`
of the root's item; `msg_like.rs` and `state_transaction.rs` in the
locked 0.20.0 source, read 2026-12-04; the event cache keeps thread
summaries whatever the client's threading support, so roots are
summarised with the module off too, tested), and an inline reply its
thread, both by the key the thread list uses. Since 2026-12-22 the
forwarder also counts the replies the account's event cache holds and
takes the larger number, because the SDK's own stays 0 for a thread that
was opened before its replies were read back (B212); a count of 0 is
drawn as "Thread", with no number. Where the timeline hides thread
replies, the forwarder also reads each root's facts, as the thread list
does, and reads them again on the room's event-cache and room-info
updates; the timeline panel asks the core's `thread_badge` for the mark
it draws under the row. With threads off, the "in thread" link under an
inline reply is `timeline::SelectThreadRoot` (`g r`), a core timeline
action because the module's actions are not installed there; it selects
the root when the root is loaded, and opens a root that is not in an
event panel beside the timeline
([D68](architecture.md#decision-records), built 2026-12-07). What is not
built is in [TODO.md](../TODO.md), the threads module item.

## Spaces

Module `spaces` (crate `kyubi-feature-spaces`). Phase: first release.
MSC1772 and MSC2946 are in spec v1.2
([research/prior-art.md](research/prior-art.md#part-2-spec-and-msc-landscape)).
The SDK surface is matrix-sdk-ui's `SpaceService::new(client)` (async in
0.20):

- queries: `top_level_joined_spaces` and its `subscribe_to_` variant,
  `space_filters`, `editable_spaces`, `joined_parents_of_child`,
  `top_level_ancestors_of`;
- edits: `leave_space`; and `add_child_to_space` and
  `remove_child_from_space`, which kyubi does not call, since they also
  write the child's `m.space.parent` (D81);
- `space_room_list(space_id)`, which returns a paginated `SpaceRoomList`
  with `paginate()`, `pagination_state()` and
  `subscribe_to_room_updates()`

([spaces/mod.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/spaces/mod.rs#L156-L544)).
The design below is **proposed**, except what the next paragraph says is
built.

**Built (2026-12-03, M6).** The crate `kyubi-feature-spaces` declares
the module: gate `Tiered` on spec v1.2 with no flag (both MSCs are in
v1.2, and `/hierarchy` has no `unstable_features` flag of its own),
transport `HttpOnly`, egress (`Homeserver`, `Tcp`) and
(`OtherHomeserver`, `Tcp`), no room predicate (a browser's space may be
one the account has not joined, which has no room facts); maturity
`Spec`; and `m.space.child` and `m.space.parent` as hidden state types.
`kyubi` links it behind the default Cargo feature `feature-spaces`. The
space browser is hosted in `kyubi-ui` (`workspace/space_browser.rs`) and
opens only where the core resolves the module active for the account's
account-level context. Its data path is in the account actor
(`kyubi_matrix::account::spaces`): one `SpaceRoomList` per open browser,
built with `SpaceRoomList::new(client, space_id)`, whose `paginate` has
exactly one caller, `Hierarchies::page`, which takes the core's
`HierarchyPermit` by value and refuses a permit for another account or
space than the browser's. `kyubi-ui` asks `hierarchy_permit` with the
panel's context as the layout holds it and the account whose actor holds
the browser, and sends the permit to the actor of the account it names.
"Browse as" asks `browse_as`, replaces the panel with the layout's
`replace_context`, closes the old account's browser and opens the space
on the new account's actor from an opaque `SpaceRef` handle, which the
UI may compare and pass on but never read. Joins use
`Client::join_room_by_id_or_alias` with the child's `via` servers from
its `m.space.child` event. Tests: `kyubi-matrix`'s `spaces` tests
against two `MatrixMockServer`s (pages only under the browser's permit,
the second page carries the server's token, browse-as pages through the
chosen account alone, joins use `via`), the module's gate table across
tiers, flags and the four network policies, and the T1a test
`spaces::kyubi_pages_a_space_joins_a_child_and_browses_as_another_account`
against tuwunel. In-place expansion of subspaces, `AddChild` and
`RemoveChild` are built since 2026-12-05 (below). Filtering rooms by
space is the navigator's space tabs, not a view of this module
([D59](architecture.md#decision-records); below).

**Built (2026-12-04, M6): the actions are the module's.** The module
registers the browser's actions in its own namespace, `spaces::`
(`OpenBrowser`, `SelectNext`, `SelectPrev`, `Open`, `LoadMore`, `Join`,
`ConfirmJoin`, `CancelJoin`, `NextAccount`, `PrevAccount`), with their
default bindings
([ui-and-keyboard.md](ui-and-keyboard.md#spacebrowser)). Each handler
hands its `HostRequest` to the view host (D57), which carries it out for
the panel the handler ran on, with that browser's account and selection.
`kyubi-ui` installs the module's handlers, where the core resolves it
active for the panel's account, on space browsers (every action, through
the browser's account) and on the navigator (the actions whose palette
`when` predicate matches its key context, `spaces::OpenBrowser` alone,
through the browsed account), and never on room panels, so the palette
and the which-key overlay leave them out elsewhere. The earlier
`kyubi-ui` names `space_browser::*` and `workspace::OpenSpaceBrowser`
are gone. The module crate depends on `gpui` for its actions, and on
`kyubi-core` and `kyubi-settings` directly, beside `kyubi-feature-api`,
to name the egress `Transport` and the flag group's type, which
`kyubi-feature-api` does not re-export; it needs no `kyubi-matrix` edge.
Tests: the module's binding, request and placement tests in
`kyubi-feature-spaces`.

**Built (2026-12-04, M6): `Preview` and `Leave`.** `spaces::Preview`
asks the browser's own account's actor (D11) for a summary of the
selected child (`Hierarchies::preview`): for a room the account has
joined, the SDK's `Client::get_room_preview`, which answers from the
store; otherwise `RoomPreview::from_room_summary` alone, the room
summary endpoint (MSC3266, spec v1.15 by ruma-client-api 0.26.0's
`room/get_summary.rs`, or its `im.nheko.summary` unstable path as ruma
picks it) on the account's own homeserver, over the child's `via`
servers. kyubi does not call `get_room_preview` for an unjoined room,
because after a failed summary it falls back to a public directory
search on every `via` server and to `/state` and `/joined_members`; a
failed summary is shown as failed. The summary keeps the name, topic,
member count, join rule, room type, world-readability and the account's
membership, and no avatar, alias or member. `spaces::Leave` asks the
actor for the SDK's `SpaceService::leave_space` handle (matrix-sdk-ui
0.20.0 `spaces/leave.rs`, read 2026-12-04), which lists the space and
the rooms and subspaces under it that the account has joined, deepest
first, each with whether the account is its last owner. The leave
question shows them with only the space chosen;
`spaces::ToggleLeaveRoom` chooses a room or not, the space always stays
chosen, and `spaces::ConfirmLeave` leaves the chosen rooms and then the
space, as a background task (since 2027-01-02,
[D1360](architecture.md#decision-records)): each goes through the core's
rule for leaving a room and not through `LeaveSpaceHandle::leave`, which
could leave other rooms than those shown
([D281](architecture.md#decision-records)). A room that could not be
left stays listed in Tasks with why, and can be tried again there; the
others are left all the same. The room menu's "Leave space" and
`room::LeaveSpace` open this question for the space the navigator shows.
The last owner mark is shown and never acted on. A space the account has
not joined has no question. Both are requests to the account's own
homeserver (egress inventory rows 1 and 29). Tests: `kyubi-matrix`'s
`spaces` tests (the summary is the only request and carries the child's
`via`; the question lists the space last; no unjoined space has a
question), the browser's leave-question and key-context tests in
`kyubi-ui`, and the GUI tier's space browser scenario against tuwunel
([testing-and-automation.md](testing-and-automation.md)). When the space
left was the navigator's browsed tab, the navigator browses its pinned
tab once the account's list of spaces no longer holds it, however the
space was left: the core's `kept_tab_after` (RL-16) decides after each
batch and takes matrix-sdk-ui 0.20.0's `clear` and `append`
(`update_space_state_if_needed`) as one change. The tab's own filter
waits in the same way: the account's actor keeps the space lists it had
until the SDK's replacement is whole (`actor/space_lists.rs`,
2026-12-22; before, a tab could list a space's rooms by a list cleared
and not filled again).

**What is there before the homeserver answers** (2027-01-02,
[D1440](architecture.md#decision-records)). A browser lists at once the
rooms of the space that the account is in, from its own store, and those
of the homeserver's last answer, which is kept sealed. Each page fills
in the rest, and the line below the rows says how many are still to
come. `kyubi_matrix::account::space_list` puts it together, and the core
decides what has a row
([verification.md §248](verification.md#248-the-rooms-a-space-lists)).

**Space browser.** View *space browser*, context (account, space), key
context `SpaceBrowser`, hosted in `kyubi-ui` and enabled by the spaces
module's gate. It shows the space's hierarchy as a tree from
`SpaceRoomList`, which pages `/v1/rooms/{roomId}/hierarchy`. Children
load on expand, and the next page loads when the cursor reaches the end.
As built, each `SpaceRoomList` pages one space's direct children
(`max_depth` 1). Opening a subspace opens a browser of its own for
(account, subspace); expanding it (`spaces::Expand`, built 2026-12-05)
shows its children in place, under it, each subspace paged under a
number of its own on the panel's account's actor and under the core's
`descendant_permit` for the chain of children the browser's pages listed
(SH-5, SH-6). After an add or remove, the browser loads its space from
the first page again (2026-12-05). Rows show name, topic, member count,
join rule, room type (space or room), and whether each local account has
joined. How a row is drawn, and what a click on it does, is D263
([architecture.md](architecture.md#decision-records)). Actions:

- `spaces::Join` joins with a chosen account. The default is the panel's
  account, and the account is always shown before confirming.
- `spaces::Preview` opens a room summary.
- `spaces::OpenRoom`.
- `spaces::AddChild` / `spaces::RemoveChild`, through an account whose
  level in the space allows it. Which local accounts are offered for the
  edit, and the `SpaceEditPermit` the edit call takes, are the core's
  `space_editors` and `space_edit_permit` (RL-7 and RL-15,
  [verification.md §14](verification.md#14-room-list), verified
  2026-12-04). Built 2026-12-05: the actor's side
  (`kyubi_matrix::account::space_edits`), which reports an account's
  facts for a space from local state and makes the edit only under the
  permit. Built 2026-12-05 too
  ([D63](architecture.md#decision-records)): the browser's side. Both
  actions offer the accounts the core names, one at a time
  (`spaces::NextEditor`), and `spaces::ConfirmEdit` sends the edit with
  the permit of the account shown; `AddChild` first opens a room picker
  over that account's joined rooms, ranked like the palette, and
  `RemoveChild` acts on the selected child. The child's `m.space.parent`
  is sent only when the user ticks the add dialog's "Also make this
  space the room's home space" (`x`, `spaces::ToggleHomeSpace`), which
  is offered where the account may send that event in the room (RL-21),
  and the core's permit names it (RL-22;
  [Q146](open-questions.md#for-the-user),
  [D81, D381](architecture.md#decision-records); built 2026-12-22).
  Until then the SDK's `add_child_to_space` wrote it unasked wherever
  the account's level allowed it. The account's actor now sends each
  event itself, after asking the core for the permit again with its own
  reports as they are then: a level that dropped meanwhile sends nothing
  (`SpaceEditError::NotAllowed`, `ParentNotAllowed`). An add that sent
  the first event and not the second says so. A room added again to a
  space that lists it keeps its `order` and `suggested`. A removal is
  refused (`SpaceEditError::NotAChild`) while the account's own state
  holds no `m.space.child` event for the child, as there is nothing to
  take out. That explains the T1a test's failure on Linux CI, where the
  removal followed an addition before the account's sync could bring the
  event back (2026-12-06: read from the SDK source and pinned by a T0
  test; the CI failure did not recur locally).
- Each row's marks of the local accounts that have joined it are the
  core's `joined_by` (SH-7, built 2026-12-05), over each account's
  joined rooms from its own room list.
- `spaces::Leave`, which offers the `LeaveSpaceHandle` choice of which
  children to leave too.

**Filtering rooms by space.** The navigator's space tabs are the space
filter ([D38, D59](architecture.md#decision-records);
[ui-and-keyboard.md](ui-and-keyboard.md#navigator)). Choosing a space's
tab filters the browsed account's room tree to that space's rooms, with
the SDK's `SpaceFilter` on that account's own room list: the account's
actor converts each `SpaceFilter` into the core's `SpaceList` and sets
one room-list filter that asks `kyubi_core::room_list::tab_lists` (RL-11
and RL-12 in [verification.md §14](verification.md#14-room-list)) which
rooms the tab lists. `navigator::NextTab` and `PrevTab` move between the
spaces, and the pinned tab of rooms outside any space clears the filter.
A tab filters one account's rooms by a space that account has joined,
never by a space another account joined, and every entry opens through
the browsed account. `SpaceFilter` covers the first two levels of the
hierarchy. For a top-level space, `descendants` are its direct children;
for a first-level space, all descendants recursively
([spaces/mod.rs L779–L791](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/spaces/mod.rs#L779-L791)).
Deeper filtering waits for the SDK. This module has no space list view
and no filter actions of its own. The owner may later want navigation
views to be configurable, one of them resembling the space list the
design once described; the space filter and the tab order are kept as
core data and functions over one account's lists so that such a view can
be built on them (D59). For D38's proposed "all accounts" rail item,
whether a space two accounts joined is one tab or two is the same
question for spaces as [Q16](open-questions.md#for-the-user) is for
rooms (D59).

**Hierarchy pagination and D11.** A merged space browser could page the
same `/hierarchy` through every account that has joined the space. That
would be a fan-out the homeservers could correlate. Only the panel's own
account pages the hierarchy; which account may page is a `kyubi-core`
decision, as D15 lists for receipts: `kyubi-core::space` issues a
`HierarchyPermit` for the panel's account alone (SH-1 to SH-4 in
[verification.md](verification.md#28-space-hierarchy-paging), specified
on 2026-12-03). Other accounts' membership comes from their local room
lists, with no requests. "Browse as account B" re-targets the panel to
(B, space) and pages through B from then on.

**Room version 12.** Space children's room IDs in v12 rooms have no
server name (MSC4291), so joins use the `via` servers from
`m.space.child`, never a server name parsed from the room ID
([research/prior-art.md](research/prior-art.md#part-2-spec-and-msc-landscape)).

**Space-scoped settings.** A space is a configuration scope between
account and room. Settings set for a space apply to its rooms, under the
trust rules that keep a space administrator from loosening a user's
protections: a space layer the user has not pinned is an
*untrusted layer*, which can only move a setting along its
*safety order* toward the safe end
([glossary](architecture.md#glossary);
[configuration.md](configuration.md#merge-kinds-safety-orders-and-layer-trust)).
The space browser's context menu opens the settings editor at the
(account, space) scope.

**Settings.** The module has none of its own.

## Pinned events

Module `pins` (crate `kyubi-feature-pins`). Phase: first release. A
room's pinned events are the state event `m.room.pinned_events`, a list
of event IDs, in the Client-Server API since spec v1.1
([v1.1, `m.room.pinned_events`](https://spec.matrix.org/v1.1/client-server-api/#mroompinned_events),
read 2026-12-03). The SDK surface, checked in the matrix-sdk 0.20.0 and
matrix-sdk-ui 0.20.0 sources: `Room::pin_event` and `Room::unpin_event`
read the room's list (or load it with `Room::load_pinned_events`), add
or remove the event and send the new state event only when the list
changed, answering whether it did; `TimelineFocus::PinnedEvents` builds
a timeline of the pinned events, which follows the state event and does
not paginate.

**Built (2026-12-03, M6).** The module declares its gate `ClientOnly`
from v1.1 (the server need not know the type), transport `HttpOnly`,
egress (`Homeserver`, `Tcp`), maturity `Spec`, and
`m.room.pinned_events` as a hidden state type. Its room predicate is
`CanSendState("m.room.pinned_events")`: whether the user may pin is the
core's GT-6 over the room's power levels and creators, never a shell
check. Status: **proposed**.

One gate cannot mean both "may read the pinned list" and "may pin": a
room predicate that holds only where the user may pin would hide the
list from everyone else. So the two are split over the resolutions the
gate already has:

- **Pin and unpin** are the module's actions, `pins::Pin` and
  `pins::Unpin`, installed on a timeline panel only where the core
  resolves the module active for that room, which includes the room
  predicate. Their handlers hand `HostRequest::PinSelected` and
  `UnpinSelected` to the host, which sends the actor the row's `RowKey`.
  Pin takes the timeline's selected row; unpin takes the pinned list's
  selected entry while the list is shown with one, else the timeline's
  selected row.
- **The pinned-events list** is a part of `kyubi-ui`'s timeline panel,
  above its rows, opened by the core action `timeline::ShowPinned`. It
  is offered where the module is active for the account as a whole, with
  the power to pin or without. It is `kyubi-ui`'s action and not the
  module's, as the space browser's are, because a module's handlers
  follow the room's resolution.

The actor's side is `kyubi_matrix::account::pins`: `PinCommand::Pin` and
`Unpin` resolve the row to its event in the room's live timeline or the
open list (whose rows are keyed in a space of their own), and call the
SDK; `OpenList` builds the `PinnedEvents` timeline and streams it as
`PinEvent::List`, whole on each change. The list, and the pinned mark on
the live rows, read the room's `m.room.pinned_events` from the room's
info, and simplified sliding sync delivers that state only for a
subscribed room (`DEFAULT_ROOM_SUBSCRIPTION_EXTRA_REQUIRED_STATE` in
matrix-sdk-ui 0.20.0's `room_list_service`, read 2026-12-03). The actor
therefore subscribes the room of every open live timeline, as
[ui-and-keyboard.md](ui-and-keyboard.md#where-an-open-lands) says
opening a room does, in one set with the rooms of running in-room
verifications (built 2026-12-03). When no timeline, thread or
thread-list panel shows the room any more, the UI has the actor close
its live timeline, and the room leaves the set (built 2026-12-13). A
subscription is a request of the one account whose panel opened the
room, to its own homeserver: D11 and D16 are unchanged. A pin or unpin
does not trust the room's info, which may hold a list the store kept
from an earlier session: it reads the list from the homeserver
(`Room::load_pinned_events`) before every change, asks the core's
`pin_edit` for the list to send
([verification.md §40](verification.md#40-pinned-events)), and sends it,
so a pin set elsewhere survives; a failed read sends nothing (built and
tested 2026-12-13). An unpin removes every entry of the event, where
`Room::unpin_event` removes the first alone and an event listed twice
stays pinned ([D380](architecture.md#decision-records), built
2026-12-22). Pinning or unpinning a row the key pool decrypted asks
first, as a reply does ([D56](architecture.md#decision-records)): the
core's `needs_confirmation` (KS-24) has the pin and unpin actions, the
timeline panel's pooled-row confirmation carries them, and the actor
refuses one that needs the confirmation and comes without it (built
2026-12-04). Pinning publishes, to every member of the room, which
events the account pinned; it is a state event of row 1 of the egress
inventory and reaches no third party
([privacy-and-security.md](privacy-and-security.md#the-inventory)).

Tests: the module's gate table across server versions, flags, network
policies and room facts (power reached, not reached, no level listed, an
unlimited creator); `kyubi-matrix`'s `pins` tests against
`MatrixMockServer` (pin sends the list with the event, a no-op sends
nothing, unpin sends the list without it, an unknown row or no open
timeline is refused without a request, a refusal comes back, and the
list arrives as rows keyed apart from the live timeline's and unpins);
and the T1a test `pins::kyubi_pins_lists_and_unpins_against_tuwunel`.
Built 2026-12-06: a pinned event's row is marked "pinned" from the
room's pinned events, and `timeline::GoToPinned` (`g p`) selects the
list's selected entry in the timeline where it is loaded. Built
2026-12-07: an event the timeline has not loaded opens in an event panel
beside it ([D68](architecture.md#decision-records), answering
[Q152](open-questions.md#for-the-user)): the actor's
`kyubi_matrix::account::focused` opens an event-focused timeline
(`TimelineFocus::Event`) on the entry's event, whose rows the panel
draws read-only with the event selected
([ui-and-keyboard.md](ui-and-keyboard.md)). Not planned for the first
release: the MSC4238 pinned read marker ([TODO.md](../TODO.md), Pinned
events).

## Reporting

Module `reporting` (crate `kyubi-feature-reporting`). Phase: first
release, as basic safety. Three endpoints, checked in ruma-client-api
0.26.0's metadata and the MSC texts (read 2026-12-03):

| Kind | Endpoint | Stable from | Unstable path |
|---|---|---|---|
| Event | `POST /rooms/{roomId}/report/{eventId}` | r0 (v3 path from v1.1) | none |
| Room (MSC4151) | `POST /rooms/{roomId}/report` | v1.13 | `/_matrix/client/unstable/org.matrix.msc4151/rooms/{roomId}/report` |
| User (MSC4260) | `POST /users/{userId}/report` | v1.14 | `/_matrix/client/unstable/org.matrix.msc4260/users/{userId}/report` |

MSC4277 (v1.18) aligned the three: servers may answer 200 whether or not
the subject exists and may delay the answer, and the event report's
`score` field is removed. It has no identifier of its own ("Unstable
prefix: None"), and ruma 0.26 sends no `score`, so it changes nothing
kyubi sends. Neither MSC4151 nor MSC4260 names an `unstable_features`
flag; their "Unstable prefix" sections name only the path and ask
clients to note `M_UNRECOGNIZED`
([4151](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4151-report-room.md),
[4260](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4260-report-user.md),
[4277](https://github.com/matrix-org/matrix-spec-proposals/blob/main/proposals/4277-reporting-harmonization.md)).

**Built (2026-12-03, M6).** The gate is `Tiered` on spec v1.1 with no
flags, since event reports are in it; transport `HttpOnly`, egress
(`Homeserver`, `Tcp`), no room predicate (anyone who can see a room may
report it, and the server decides), maturity `Spec`. The members, a
person and the navigator offer reports by the account's resolution. A
gate cannot select the room and user kinds by tier, because no flag
tells whether a server serves their unstable paths. The path is
therefore ruma's choice from the server's advertised versions, as
[Server tier](#server-tier) allows for a module that only calls ruma
endpoints: the stable path from v1.13 or v1.14, else the unstable path
above (`VersionHistory::select_path` in ruma-common 0.21.0 falls back to
the last unstable path). A server with neither answers `M_UNRECOGNIZED`:
the user is told that the homeserver does not take that kind of report,
and the actor reads the server facts again
([When the gate is re-evaluated](#when-the-gate-is-re-evaluated)).
Status: **proposed**.

The actions are the module's: `reporting::ReportRoom`, `ReportEvent`
(the timeline's selected row) and `ReportUser` (the selected row's
sender). Each hands its `HostRequest` to the host, which opens the
report dialog in the timeline panel with a field for the reason; nothing
leaves until the user sends it (`report_dialog::Send`), and the status
line then says whether the homeserver took the report
([ui-and-keyboard.md](ui-and-keyboard.md#timelineevent)). The actor's
side is `kyubi_matrix::account::reporting`: room reports through
`Room::report_room`, event reports through `Room::report_content` (an
empty reason is sent as none, where the field is optional), and user
reports as ruma's `reporting::report_user` on the account's client,
since the SDK has no wrapper. The room, event and user IDs never leave
the actor; the UI names them by `RoomKey` and `RowKey`. Reporting a row
the key pool decrypted, or its sender by it, asks first
([D56](architecture.md#decision-records)): the core's
`needs_confirmation` (KS-24) has the report action, the panel asks
before it opens the report dialog, and the actor refuses a report that
needs the confirmation and comes without it (built 2026-12-04).

Every report goes to the account's own homeserver, never to the reported
user's or room's server. The reason is text the user typed and leaves
the machine for the homeserver's administrators, so the path has its own
row in the egress inventory (row 43 in
[privacy-and-security.md](privacy-and-security.md#the-inventory)); the
reason is never logged, never in an error, and only its length is in a
snapshot.

Tests: the module's gate table across server versions, flags, network
policies and room facts; `kyubi-matrix`'s `reporting` tests against
`MatrixMockServer` (all three kinds on the stable paths from v1.14, room
and user on the unstable paths before, the reason as typed and an empty
one omitted from an event report, `M_UNRECOGNIZED` and `M_NOT_FOUND` as
written-out errors, an unknown row refused without a request, and no
reason in the command's `Debug`); and the T1a test
`reporting::kyubi_reports_a_room_a_user_and_an_event_to_tuwunel`.
*Built (2026-12-06):* `reporting::ReportRoom` also acts in the
navigator, which is the room list in this build: there it opens the
report dialog in the navigator panel for its selected room, sent through
the browsed account (D11). Its handler is installed on the navigator
where the core resolves the module active for that account (the module
has no room predicate) and its palette entry is meant for
`Timeline || Navigator`. Tests: `kyubi-ui`'s
`workspace::view_tests::the_navigator_reports_its_selected_room` and the
T1b step `report_from_navigator`. *Built (2026-12-07):* reporting from
the members view ([ui-and-keyboard.md](ui-and-keyboard.md#views)):
`reporting::ReportUser` there (`space r u` with Vim keys, in
`Members && !Input`) reports the selected member, whom the actor
resolves from its interned key (`Subject::Member`) to
`POST /users/{userId}/report` on the account's own homeserver
([TODO.md](../TODO.md), Reporting).

## Sending to several rooms

Module `broadcast` (crate `kyubi-feature-broadcast`), built 2026-12-22
([D132, D230, D231, D232](architecture.md#decision-records)). It sends
one message to several rooms and open threads, through one account or
several. It defines no event type: every message is an ordinary
`m.room.message`, and nothing marks it as one of several
([D23](architecture.md#decision-records)).

- **The gate** is client-only, with no server flag and no room
  predicate: which rooms the account may write in is asked of each room
  when the picker opens, not of the room the user writes in. Egress is
  the account's own homeserver, as for any message.
- **What the module holds:** the command `/broadcast`, the action
  `broadcast::Open` with its key. The picker, the question and the run
  reach several accounts and stand over the window, so `kyubi-ui` hosts
  them (`workspace/broadcast.rs`), as it hosts the space browser,
  through the view host's `broadcast`.
- **`/broadcast <text>`** opens the picker; `--group` (`-g`), `--shown`
  (`-s`) and `--open` (`-o`) before the text send to what is open
  without it, and `--` ends the flags. They are read as every command's
  are ([Composer slash commands](#composer-slash-commands)).
- **The decisions** are `kyubi_core::broadcast`
  ([verification.md §49](verification.md#49-sending-to-several-rooms)):
  which rooms a relation names, who may receive, what a tick does,
  whether to ask, and which send comes next.
- **A room can be kept out** with `writing.several_rooms.keep_out`
  ([D237](architecture.md#decision-records)): no message, file or
  forward that goes to several rooms reaches it, through any account of
  the profile.
- **The sends** are `kyubi_matrix::account::broadcast`: one message to
  one room or thread through the account's send-as check and
  matrix-sdk's send queue, answered once the server has it or it has
  failed. Each room's own `writing.composer.markdown` applies.
- **Logs** are `broadcast.planned`, `broadcast.step` and
  `broadcast.done`, with counts only. Not even an `acct-id` is in them,
  since two of them in one record would link the accounts.

How it looks and which keys it has is in
[ui-and-keyboard.md](ui-and-keyboard.md#sending-to-several-rooms).

A file goes to several rooms from its review dialog
([D232](architecture.md#decision-records)): processed and reviewed once,
then uploaded for each room by that room's account, with its caption as
the message.

A message is forwarded to several rooms the same way
([D235](architecture.md#decision-records)): the rooms are ticked in the
list it is forwarded from, and the text goes with how it is read, so a
room's `writing.composer.markdown` does not apply to it.

Tests: the module's gate and command, the actor's sends against
`MatrixMockServer` (`account::broadcast`), and the picker and the run
with two fake accounts (`workspace::view_tests::broadcast`,
`forward_several`).

## Roadmap

Phases:

- **core**: part of kyubi's core crates, not a module, needed for the
  first release.
- **first release**: a module in the first public release's default set.
- **later**: designed for, built after the first release.
- **not planned**: no work planned. The row records why.

Spec status is as of 2026-11-28, with what v1.20 of 2026-12-17 took in
([changelog](https://spec.matrix.org/v1.20/changelog/v1.20/), read
2026-12-23; the version after it is the upstream wait
`matrix-spec-next`, and the proposals of thread subscriptions are the
upstream wait `matrix-thread-subscriptions`). It comes from
[research/prior-art.md Part 2](research/prior-art.md#part-2-spec-and-msc-landscape)
and [research/matrix-sdk.md](research/matrix-sdk.md) unless the cell
cites otherwise. "Merged" means accepted with the spec PR merged; it may
not be in a release yet. SDK support names matrix-sdk 0.20 and
matrix-sdk-ui 0.20 API. API names were checked in the 0.20.0 crate
sources except where they come from a research record. Features that
contact a host other than the account's own homeserver are listed again
in
[Modules that reach third parties](#modules-that-reach-third-parties),
with what each one reveals and how each network policy routes it.

| MSC | Topic | Spec status | Stable / unstable identifiers, flags | SDK support (0.20) | Module | Phase | Notes |
|---|---|---|---|---|---|---|---|
| 3440 (+3816, 3856) | Threads | v1.4 | `m.thread`, `GET /v1/rooms/{id}/threads` / `io.element.thread`, flag `org.matrix.msc3440.stable` | `ThreadingSupport`, `TimelineFocus::Thread`, `ThreadListService` | `threads` | first release | [Threads](#threads) |
| 3771 | Threaded receipts | v1.4 | `thread_id` on receipts / flag `org.matrix.msc3771` | `Timeline::mark_as_read` picks `ReceiptThread` from focus | `threads` | first release | Receipts only from the focused panel (D11) |
| 3773 | Thread notifications | v1.4 | `unread_thread_notifications` / flag `org.matrix.msc3773` | event cache per-thread `num_unread_*` | `threads` | first release | |
| 4306 | Thread subscriptions | In review | none / endpoint `…/unstable/io.element.msc4306/…/subscription`, flag `org.matrix.msc4306`, push rules `.io.element.msc4306.rule.(un)subscribed_thread` | `Room::subscribe_thread`, `unsubscribe_thread`, `fetch_thread_subscription`, `Client::enabled_thread_subscriptions` | `threads` | first release | Unstable tier only; off on Synapse by default |
| 4308 | Thread subscriptions in SSS | In review | none / `…/unstable/io.element.msc4308/thread_subscriptions` | `RoomListService` adds the extension; `Client::fetch_thread_subscriptions` | `threads` | first release | ruma `unstable-msc4308` |
| 4362 | Encrypted state events | Open draft | none / state `m.room.encrypted` with the key `<type>:<state key>`, `io.element.msc4362.encrypt_state_events` in `m.room.encryption` | `Room::decrypt_event`; for sending, matrix-sdk's feature `experimental-encrypted-state-events` | core | first release | Reading built 2026-12-26, always on (D1090, D1091): a room's encrypted name, topic and other state count over the plain ones. Sending built the same day (D1092, D1095): in such a room names, topics and pinned messages leave encrypted. Turning it on, for a new room or in Manage, with `labs.encrypted_state` (D1093), and sending it again for new members (D1094), the same day. What an encrypted change changed is said in the timeline since 2027-01-01 (D1098). What is left: [plans/encrypted-state.md](plans/encrypted-state.md) |
| 1772 | Spaces | v1.2 | `m.space.child`, `m.space.parent` / none | `SpaceService` | `spaces` | first release | [Spaces](#spaces); module and space browser built 2026-12-03 |
| 2946 | Space hierarchy | v1.2 | `GET /v1/rooms/{id}/hierarchy` / none | `SpaceRoomList::paginate` | `spaces` | first release | Pages only through the panel's account, under the core's `HierarchyPermit` (built 2026-12-03) |
| 4186 | Simplified sliding sync | FCP done, spec PR missing | none / `…/unstable/org.matrix.simplified_msc3575/sync`, flags `org.matrix.simplified_msc3575`, `org.matrix.simplified_msc3575.stable` | `SyncService`, `RoomListService`, `VersionBuilder::Discover` | core | core | Required ([D13](architecture.md#decision-records), [Q7](open-questions.md#settled-by-a-test-or-prototype)); not a module |
| 3861 (+2964–2967, 3824, 4191, 4312) | OAuth 2.0 API | v1.15; 4312 v1.17; 3824, 4191 v1.18 | `/v1/auth_metadata`, UIA `m.oauth` / none | `Client::oauth()`: `register_client`, `login`, `finish_login`, `refresh_access_token`, `logout` | core | core | No device name of kyubi's own ([D23](architecture.md#decision-records)): clear the name the authorization server derived where the server allows ([Q12](open-questions.md#settled-by-a-test-or-prototype)). Client metadata is the minimum the server accepts, never a `logo_uri`; [accounts-and-crypto.md](accounts-and-crypto.md) |
| 4341 | OAuth device authorization grant | v1.18 | grant `urn:ietf:params:oauth:grant-type:device_code` / none | `OAuth::login_with_device_code`, since 0.21.0 ([oauth/mod.rs L1357](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.21.0/crates/matrix-sdk/src/authentication/oauth/mod.rs#L1357)) | core | later | Lets a user finish login in a browser elsewhere, such as Tor Browser. Not built yet ([Q64](open-questions.md#waiting-on-upstream)) |
| 4108 (+4388) | QR login and E2EE setup | 4108 proposed FCP; 4388 accepted 2026-11-18, spec PR in review | `/v1/rendezvous` / `…/unstable/io.element.msc4388/rendezvous`, QR prefix `IO_ELEMENT_MSC4388`; 2024 variant `org.matrix.msc4108` | `oauth().login_with_qr_code`, `grant_login_with_qr_code`, `msc_4388_rendezvous_server_supported` (feature `unstable-msc4388`) | core | later | OAuth only. Rendezvous uses the account's HTTP client, so it obeys the network policy |
| 3916 | Authenticated media | v1.11 | `/_matrix/client/v1/media/*` / flags `org.matrix.msc3916`, `org.matrix.msc3916.stable` | automatic: `Media::get_media_content` picks the v1 path from the server's versions | core | core | |
| 2676 | Edits | v1.4 | `m.replace` / none | `Timeline::edit`, `edit_revisions` | core | core | Custom-type edits: see [Limits](#limits-of-the-module-path) |
| 2677 | Reactions | v1.7 | `m.reaction`, `m.annotation` / none | `Timeline::toggle_reaction` | core | core | |
| 2781 | Replies without fallbacks | v1.13 | `m.in_reply_to` / none | `Timeline::send_reply` | core | core | Reply fallbacks removed in v1.13 |
| 4142, 4210 | Mentions | `m.mentions` changed in v1.7; 4142 v1.16; 4210 v1.17 | `m.mentions` / none | ruma `RoomMessageEventContent::mentions`; the composer writes it on every message ([D410](architecture.md#decision-records)) | core | core | v1.16: do not copy the replied-to event's mentions. v1.17: body-based mention push rules removed |
| 2867 | Marked unread | v1.12 | `m.marked_unread` / `com.famedly.marked_unread` | `Room::set_unread_flag` (writes the stable type) | core | core | Read both names |
| (not found) | Pinned events | In spec (`m.room.pinned_events`) | `m.room.pinned_events` / none | `Room::pin_event`, `unpin_event`, `load_pinned_events`; `TimelineFocus::PinnedEvents` | `pins` | first release | [Pinned events](#pinned-events); module built 2026-12-03. Origin MSC not found; MSC3088 is room subtyping. MSC4238 (pinned read marker) in review |
| 3381 | Polls | FCP done, spec PR missing | `m.poll.start`, `m.poll.response`, `m.poll.end` / `org.matrix.msc3381.poll.*` with `org.matrix.msc1767.text` | timeline aggregates unstable polls only (`MsgLikeKind::Poll`); stable start lands in `Other` | `polls` | first release | Send unstable until the SDK handles stable ([Q63](open-questions.md#waiting-on-upstream)); read both . Built 2026-12-03: `kyubi-feature-polls`, with the related events kept by the account actor for both names ([Limits](#limits-of-the-module-path)) |
| 2545 | Image packs | v1.19 | `m.room.image_pack`, `m.image_pack.rooms`, `m.sticker`, `data-mx-emoticon` / `im.ponies.room_emotes`, `im.ponies.emote_rooms`, `im.ponies.user_emotes` | `matrix_sdk_ui::image_packs::image_packs`; `Timeline::send` for a sticker | core | core | Built 2026-12-23: custom emoji and stickers are shown and sent, and both forms of the names are read ([D510 to D512](architecture.md#decision-records)). kyubi writes no pack. v1.19 has no per-user pack type, only references to room packs ([spec](https://spec.matrix.org/v1.19/client-server-api/#image-packs)) |
| 4027 | Custom images in reactions | open (2026-12-23, [PR](https://github.com/matrix-org/matrix-spec-proposals/pull/4027)) | an `mxc://` address as the `key` of an `m.annotation`; its `shortcode` / `com.beeper.reaction.shortcode` | `Timeline::toggle_reaction`, which takes the key alone | core | core | Built 2026-12-23: shown and sent, by the address alone. The shortcode is neither sent nor read: the SDK's timeline does not give it out |
| 4391 | Commands of bots | in review ([PR](https://github.com/matrix-org/matrix-spec-proposals/pull/4391), its diff read 2026-12-25) | `m.bot.command_description` / `org.matrix.msc4391.command_description` (state), `org.matrix.msc4391.command` (in a message), `org.matrix.msc4391.command_invocation` | none | `bots` | first release, off by default | Built 2026-12-25: a room's commands are in the `/` menu, and sent under the unstable names ([Commands of bots](#commands-of-bots), [D920](architecture.md#decision-records)). |
| 4604 | Buttons in messages | in review ([PR](https://github.com/matrix-org/matrix-spec-proposals/pull/4604), its diff read 2026-12-25) | `com.beeper.msc4604.*` | none | `bots` | first release, off by default | Built 2026-12-26: buttons stand under their message and a press sends MSC4391's command with `com.beeper.msc4604.button_press` ([Buttons of bots](#buttons-of-bots), [D921](architecture.md#decision-records)); pictures are not fetched |
| 1767 | Extensible events | FCP done, spec PR missing; sub-MSCs in review | `m.text` blocks / prefix `org.matrix.msc1767`, room version `org.matrix.msc1767.10` | none (ruma `unstable-extensible-events`) | fallback renderer | later (read); not planned (send) | The fallback reads `m.text` |
| 3765 | Rich text in topics | v1.15 | `m.topic` in `m.room.topic` / `org.matrix.msc3765.topic` | ruma's `RoomTopicEventContent::html`; `Room::topic` gives the plain `topic` alone | core | core | Built 2026-12-25 ([D950](architecture.md#decision-records)): read by the stable name, written in both forms from Markdown |
| 3489 (+3488) | Live location | In review | `m.beacon_info`, `m.beacon` / `org.matrix.msc3672.beacon_info`, `org.matrix.msc3672.beacon`, `org.matrix.msc3488.*` keys | `Room::start_live_location_share`, `stop_live_location_share`, `send_location_beacon`, `live_locations_observer`; `MsgLikeKind::LiveLocation` | `location` | later | Experimental, off by default, `tighten-only`. Coordinates shown as text; map tiles only on click, after the egress review ([third parties](#modules-that-reach-third-parties)) |
| 4140 | Delayed events | v1.20 | `m.delayed_events` capability / flag `org.matrix.msc4140` (+`.stable`), `…/unstable/org.matrix.msc4140/…` | `SendRawMessageLikeEvent::into_delayed`, `SendRawStateEvent::into_delayed`, `Client::update_delayed_event` | `calls` (infra); `scheduled_send` | later | Capability checked per account |
| 4354 | Sticky events | v1.20 | ruma `StickyObject { duration_ms }`, max 1 h (research records `sticky_duration_ms`; wire key unchecked) / flag `org.matrix.msc4354` | `with_sticky_duration`, `Client::supports_sticky_events` (feature `unstable-msc4354`) | `calls` (infra) | later | |
| 4143, 4195, 4075 | MatrixRTC, LiveKit, RTC notifications | 4143 v1.20; 4195 FCP done; 4075 in review | `m.rtc.slot`, `m.rtc.member`, `m.rtc.encryption_key`, `/v1/rtc/transports`, `m.rtc.notification` / `org.matrix.msc4143.rtc.*`, `io.element.call.encryption_keys`, flags `org.matrix.msc4143`(`.stable`), `org.matrix.msc4195.stable` | `Client::fetch_rtc_transports`, `rtc_livekit_get_token`, `rtc_livekit_delegate_delayed_leave`, `Room::make_decline_call_event`, `TimelineItemContent::RtcNotification` (feature `experimental-widgets` for the widget path) | `calls` | later | **Disabled for `tor` and `tor-external` accounts** (transport `MediaOutsideHttp`, and a derived policy value pins `privacy.third_parties.calls = false`). Elsewhere `privacy.third_parties.calls` is off by default whatever the module's maturity ([Flag tier](#flag-tier)), and ICE is relay-only once tested ([Q77](open-questions.md#settled-by-a-test-or-prototype)); passes the egress review ([third parties](#modules-that-reach-third-parties)). ruma-events 0.36 has no `m.rtc.member` type, so the module defines its own ([Q65](open-questions.md#waiting-on-upstream)). Never offered on `proxy` accounts either ([D48](architecture.md#decision-records)) |
| 4133 (+4175) | Extended profiles, timezone | v1.16 | `m.profile_fields` capability, field `m.tz` / `uk.tcpip.msc4133` | `Account::fetch_profile_field_of`, `set_profile_field`, `delete_profile_field`; `HomeserverCapabilities::extended_profile_fields` | `profiles` | later | Read since 2026-12-22 by the core's [profile view](ui-and-keyboard.md#profile) (D440), which also shows the proposed biography (MSC4440), pronouns (MSC4247), status (MSC4426) and banner (MSC4427) under their stable and unstable names; none is written. Profile fields are public. kyubi never sets `m.tz` by default (R5). Publishing it is opt-in through the core setting `privacy.profile.publish_timezone` (account scope, `replace`); it stays an opt-in, not a fixed "never" ([Q68](open-questions.md#for-the-user), 2026-12-03) |
| 4153 | Invisible crypto | v1.18 (recommendation) | none / none | `CollectStrategy::IdentityBasedStrategy`, `TrustRequirement::CrossSignedOrLegacy` | core | core | SDK defaults are not strict; [accounts-and-crypto.md](accounts-and-crypto.md) |
| 4268 | Key history sharing on invite | v1.19 | `m.room_key_bundle`, `shared_history` / `io.element.msc4268.room_key_bundle`, `org.matrix.msc3061.shared_history` | `with_enable_share_history_on_invite` (default on), `Room::invite_user_by_id` | core | core | [D12](architecture.md#decision-records), kept by [D46](architecture.md#decision-records); a failed share is [Q70](open-questions.md#for-the-user) (answered) |
| 4289, 4291, 4297 | Room version 12 | v1.16 (default version) | room version `12` / `org.matrix.hydra.11` | ruma `RoomVersionId::V12`, `RoomVersionRules` | core | core | See [below](#room-version-12-consequences) |
| 4284 | Policy servers | v1.18 | `m.room.policy`, `/.well-known/matrix/policy_server` / `org.matrix.msc4284.policy` | ruma state type `m.room.policy`; no SDK wrapper | `moderation` | later | Clients only set the state event. Any well-known lookup goes through `kyubi-net` and passes the egress review ([third parties](#modules-that-reach-third-parties)) |
| 4151, 4260, 4277 | Reporting rooms, users, content | v1.13, v1.14, v1.18 | `POST /v3/rooms/{id}/report`, `POST /v3/users/{id}/report`, `POST /v3/rooms/{id}/report/{eventId}` / `…/unstable/org.matrix.msc4151/rooms/{id}/report`, `…/unstable/org.matrix.msc4260/users/{id}/report`; no flag | `Room::report_room`, `Room::report_content`; user report only as ruma `reporting::report_user` | `reporting` | first release | Basic safety; on by default. [Reporting](#reporting); module built 2026-12-03. MSC4277 changes nothing kyubi sends |
| 4380 | Invite blocking | v1.18 | `m.invite_permission_config` / `org.matrix.msc4380.invite_permission_config`, flag `org.matrix.msc4380` | `Account::set_invite_permission_config`, `fetch_`, `get_`, `observe_invite_permission_config` | core | core | An account setting ([privacy-and-security.md](privacy-and-security.md)) |
| 4278 | Media preview config | v1.20 (released 2026-12-17, [release notes](https://github.com/matrix-org/matrix-spec/releases/tag/v1.20), read 2026-12-18) | `m.media_preview_config` / `io.element.msc4278.media_preview_config` | `Account::observe_media_preview_config`, `set_media_previews_display_policy`, `set_invite_avatars_display_policy` | core | core | Homeserver-stored settings `privacy.media.homeserver_previews` and `privacy.media.homeserver_invite_avatars`, with no file layers; they limit `privacy.media.autoload` ([configuration.md](configuration.md#mmedia_preview_config)) |
| 3480 | Private device names | In review | not checked | none | none | not planned | [D23](architecture.md#decision-records) sends no device name by default, which covers most of the risk now. A name the user types is still public, so the rename dialog shows the spec's warning first. Revisit when merged |
| 3814 | Dehydrated devices | WIP | not checked; ruma `unstable-msc3814` | `Encryption::dehydrated_devices()`: `create`, `rehydrate`, `start`, `delete` | core | later | Kyubi gives the dehydrated device no name of its own ([D23](architecture.md#decision-records); [accounts-and-crypto.md](accounts-and-crypto.md#dehydrated-devices)) |

Sources for SDK cells checked in source: `Room` methods in
[room/mod.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs),
`Account` methods in
[account.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/account.rs),
`Client` methods in
[client/mod.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs),
delayed and sticky sends in
[room/futures.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/futures.rs),
and endpoints in
[ruma-client-api 0.26.0](https://docs.rs/crate/ruma-client-api/0.26.0/source/src/).

### Modules that reach third parties

Each feature below contacts a host other than the account's own
homeserver. Each must pass the third-party egress review in
[privacy-and-security.md](privacy-and-security.md) before it is merged
([D16](architecture.md#decision-records);
[Adding a module](#adding-a-module), step 4), and each is off by default
whatever its maturity. Whether a request may leave, and by which route,
is `kyubi-core`'s egress decision; `kyubi-net` carries it out. Status:
**decided** by D16 for the review and the off default. The routes and
triggers in the table are **proposed**. They follow the
[egress research record](research/privacy-third-party-egress.md), which
is the source for the table's facts unless a cell says otherwise.

| Feature | Third party, and what it learns | `tor`, `tor-external` | `proxy` | `direct` | Default and trigger | Phase |
|---|---|---|---|---|---|---|
| URL previews fetched by the client (`privacy.url_previews.client_fetch`, a core setting) | The linked site, and an oEmbed provider if one is used: IP or Tor exit, the full URL, and when it was fetched | SOCKS, a fresh isolation token per destination | through the proxy | direct | Off. If built, a fetch happens only when the sender asks for a preview in the composer, and the result is bundled into the event (MSC4095), so recipients never fetch. Never on receive | not in the first release |
| GIF search (no module or MSC yet) | The GIF provider: the query, IP or exit, view and send timing, and an app key every kyubi user would share. Tenor stopped accepting new API clients in January 2026; Giphy asks clients to report each view, click and send with a per-user ID (search snippet only) | SOCKS, a token per destination | through the proxy | direct | Off. Searches only on explicit input; the chosen GIF is re-uploaded as `mxc://`, so recipients never contact the provider. A media proxy on the homeserver is preferred to a direct provider | later |
| Map tiles for `location` | The tile server named by the homeserver's `m.tile_server` well-known (`map_style_url`), and any host its style names: the shown location to within tens of metres at high zoom, and IP or exit | SOCKS, a token per request | through the proxy | direct | Off. Coordinates show as text; "Show map" fetches tiles only on click, and only from `m.tile_server`, never from a key built into kyubi (`Client::tile_server()` in matrix-sdk 0.20) | later |
| `calls` (MatrixRTC with LiveKit) | The SFU and TURN operators, who may belong to another user's homeserver: the real IP, the call's JWT identity, host candidates (LAN and IPv6 addresses) unless ICE is relay-only, and LiveKit's OS, OS version and device-model fields unless they are removed ([Q80](open-questions.md#waiting-on-upstream)) | inactive: transport `MediaOutsideHttp`, and the derived policy value `privacy.third_parties.calls = false` | off by default; enabling shows that WebRTC media bypasses the proxy ([Q19](open-questions.md#for-the-user)) | off by default; LiveKit's signalling and HTTP transports are replaced with `kyubi-net` ones; the SFU's server is named before joining | `privacy.third_parties.calls` off, whatever the module's maturity. Relay-only ICE (`ice_transport_type` `Relay`) on `proxy` and `direct` accounts, once a test shows it works against LiveKit's built-in TURN and settles what it still exposes under split tunnelling ([Q77](open-questions.md#settled-by-a-test-or-prototype)) | later |
| Widgets and integration managers | An integration manager receives an OpenID token and so learns the MXID; a webview has its own network stack, DNS, WebRTC and cookies | inactive: transport `Webview` | not loaded | not loaded | Never loaded in the first release, and no module exists. A future module would be switched by `privacy.third_parties.widgets` and `privacy.third_parties.integration_manager`, each off by default and `tighten-only`, like every switch of a third-party path. Widget state renders as a notice that names the widget type and loads nothing ([privacy-and-security.md](privacy-and-security.md#matrix-leak-controls)) | not planned |

Three paths that look similar reach no third party and are not in the
table: homeserver-made previews through `/preview_url`
(`privacy.url_previews.server`, never requested in encrypted rooms),
rendering previews the sender bundled, and authenticated media, which
the homeserver fetches. One path outside the table does need the review:
the `moderation` module's policy-server well-known lookup. The policy
server is usually run by another homeserver, but kyubi contacts it
directly rather than through the account's homeserver, so inventory row
14 classes it as a third party ([Egress needs](#egress-needs)).

Relay-only ICE limits what a call reveals but does not make it
anonymous. With an SFU, candidates go to the SFU rather than to peers,
so relay mode hides LAN and IPv6 addresses from the SFU operator and
nothing more. libwebrtc as the LiveKit Rust SDK ships it still
enumerates every network adapter, so a TURN operator may see the ISP
address behind a split-tunnel VPN; that is the open part of
[Q77](open-questions.md#settled-by-a-test-or-prototype).

### Room version 12 consequences

Room version 12 is the default room version from spec v1.16, and every
client meets it
([research/prior-art.md](research/prior-art.md#part-2-spec-and-msc-landscape)).
kyubi's code must follow these rules:

- **Room IDs have no server name (MSC4291).** The room ID is derived
  from the create event's hash. `kyubi-core`'s identifier parser accepts
  room IDs without a domain. Nothing derives a server name from a room
  ID. Joins and links use `via` parameters, and `matrix:` URIs carry
  `via`.
- **Creators have unlimited power (MSC4289).** Creators are the
  `m.room.create` sender plus `additional_creators`. They hold power
  above every number, and `m.room.power_levels` does not list them. The
  member list shows them as "creator". Moderation UI never offers to
  demote or kick a creator (built 2026-12-22, MO-2 of
  [verification.md §115](verification.md#115-moderation)). `kyubi-core`
  computes "can send", for room-tier predicates and for moderation UI
  alike, from the room version's rules and the creator set, not from the
  power-levels event alone.
- **State resolution 2.1 (MSC4297)** is server-side. The client only
  renders the resulting state.
- **Upgrades.** Room upgrades to v12 produce a tombstone and a successor
  room. A bar over the composer of the old room leads to the new one,
  and "About this room" to either; "Manage room" upgrades a room, and
  can make others creators of the new one (built 2027-01-02,
  [D1266](architecture.md#decision-records)). Not built: settings bound
  to the old room ID are offered for copy to the new one
  ([configuration.md](configuration.md)).
