// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Renderer choice: which renderer key a timeline row is looked up by,
//! whether the renderer that holds it draws the row, and which row of the
//! generic fallback's table draws it otherwise.
//!
//! Component 31 of [verification.md](../../../docs/verification.md),
//! properties RN-1 to RN-11, RN-12, RN-14 and RN-15 in its `text`
//! submodule and RN-13 in its `source` submodule. The renderer registry in
//! `kyubi-feature-api`
//! maps keys to renderers
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#renderer-registry)).
//! For each row it asks here (D15):
//!
//! - [`renderer_key`]: the key the row is looked up by, from the shape of
//!   its content: the content kind for content the SDK understands, the
//!   event type for an event that has only its type, the `msgtype` for an
//!   `m.room.message` whose `msgtype` the SDK does not know;
//! - [`render_with`]: whether the holder of that key draws the row, or the
//!   generic fallback does, because no renderer holds the key, its module is
//!   inactive for the row's context, or it could not parse the row;
//! - [`fallback_row`]: which row of the fallback's table applies, from what
//!   the shell extracted of the event and from
//!   `messages.timeline.unsupported_events`;
//! - [`fallback_kind`]: what the timeline's selection makes of that row: a
//!   row nothing draws when the table hides it, else a fallback row.
//!
//! Extracting `body`, `m.text` and `m.relates_to` from an event's JSON is
//! parsing, and stays in the shell. Nothing here holds message content: the
//! facts are flags, and a key's name is a content kind, an event type or a
//! `msgtype`.
use crate::key_pool::RowKind;
use crate::registry::RendererSlot;
use vstd::prelude::*;

mod source;
mod text;

pub use source::{MirrorRow, SourceShown, source_shown};
pub use text::{
    FormattedText, ParsedText, RowDrawer, SpoilerText, TextKind, formatted_text, spoiler_text,
    toggle_taken,
};

verus! {

/// RN-1. The slot a row's key is in, by the shape of its content.
pub closed spec fn spec_renderer_slot(shape: RowShape) -> RendererSlot {
    match shape {
        RowShape::Typed => RendererSlot::Content,
        RowShape::OtherMessageLike | RowShape::OtherState => RendererSlot::EventType,
        RowShape::UnknownMsgType => RendererSlot::MsgType,
    }
}

/// RN-1. The name of a row's key: the row's own string for the key's slot,
/// unchanged.
pub closed spec fn spec_key_name(
    shape: RowShape,
    content_kind: Seq<char>,
    event_type: Seq<char>,
    msgtype: Seq<char>,
) -> Seq<char> {
    match spec_renderer_slot(shape) {
        RendererSlot::Content => content_kind,
        RendererSlot::EventType => event_type,
        RendererSlot::MsgType => msgtype,
    }
}

/// RN-2, RN-3. What draws a row: the fallback when no renderer holds the
/// row's key; the fallback when the holder is a module that is inactive for
/// the row's context; the fallback when the holder could not parse the row;
/// and otherwise the holder.
pub closed spec fn spec_render_with(holder: Holder, parse_failed: bool) -> Rendering {
    match holder {
        Holder::None => Rendering::Fallback(FallbackReason::NoRenderer),
        Holder::Module { active: false } => Rendering::Fallback(FallbackReason::Inactive),
        Holder::Core | Holder::Module { active: true } => if parse_failed {
            Rendering::Fallback(FallbackReason::ParseFailed)
        } else {
            Rendering::Renderer
        },
    }
}

/// RN-6. Whether `i` is the representation of an `m.text` that the fallback
/// shows: the first `text/plain` one, or the first one when none is
/// `text/plain`. `plain[k]` says whether representation `k` is `text/plain`.
pub closed spec fn spec_text_choice(plain: Seq<bool>, i: int) -> bool {
    &&& 0 <= i < plain.len()
    &&& {
        ||| plain[i] && forall|j: int| 0 <= j < i ==> !#[trigger] plain[j]
        ||| i == 0 && forall|j: int| 0 <= j < plain.len() ==> !#[trigger] plain[j]
    }
}

/// RN-4 to RN-7. Whether `row` is the row of the fallback's table that
/// applies. An unknown state event is a stub. An event that replaces another
/// is hidden. Any other event follows `messages.timeline.unsupported_events`: hidden
/// under `hide`, a stub under `stub`, and under `show` its `body`, or else
/// its `m.text`, or else a stub.
pub closed spec fn spec_fallback_row(
    facts: FallbackFacts,
    setting: UnsupportedEvents,
    row: FallbackRow,
) -> bool {
    if facts.state {
        row is StateStub
    } else if facts.replaces {
        row is Hidden
    } else {
        match setting {
            UnsupportedEvents::Hide => row is Hidden,
            UnsupportedEvents::Stub => row is MessageStub,
            UnsupportedEvents::Show => if facts.has_body {
                row is Body
            } else if facts.text@.len() > 0 {
                row is Text && spec_text_choice(facts.text@, row->Text_0 as int)
            } else {
                row is MessageStub
            },
        }
    }
}

/// The shape of a row's content, as the account actor converted it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowShape {
    /// Content the SDK already understands, of some content kind.
    Typed,
    /// A message-like event with no case of its own, which keeps only its
    /// event type (the SDK's `MsgLikeKind::Other`).
    OtherMessageLike,
    /// A state event with no case of its own, which keeps only its event
    /// type (the SDK's `OtherState`).
    OtherState,
    /// An `m.room.message` whose `msgtype` the SDK does not know.
    UnknownMsgType,
}

/// The key a row's renderer is looked up by.
#[derive(Clone, Copy)]
pub struct RendererKey<'a> {
    /// What the key is looked up by.
    pub slot: RendererSlot,
    /// The content kind, the event type or the `msgtype`.
    pub name: &'a str,
}

/// Who holds a renderer key in the registry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// No renderer holds the key.
    None,
    /// A renderer of the core timeline, which draws in every context.
    Core,
    /// A feature module's renderer.
    Module {
        /// Whether the module's gate is active for the row's context.
        active: bool,
    },
}

/// Why a row goes to the generic fallback.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    /// No renderer holds the row's key.
    NoRenderer,
    /// The renderer's module is inactive for the row's context.
    Inactive,
    /// The renderer could not parse the row. The fallback adds a "could not
    /// parse" note.
    ParseFailed,
}

/// What draws a row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Rendering {
    /// The renderer that holds the row's key.
    Renderer,
    /// The generic fallback, and why.
    Fallback(FallbackReason),
}

/// The resolved `messages.timeline.unsupported_events`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedEvents {
    /// `show`: the fallback's table.
    Show,
    /// `stub`: a one-line stub for every row the setting governs.
    Stub,
    /// `hide`: a zero-height row.
    Hide,
}

/// What the shell extracted of an event that goes to the fallback.
pub struct FallbackFacts {
    /// Whether it is a state event (the SDK's `OtherState`).
    pub state: bool,
    /// Whether its `m.relates_to` says it replaces another event
    /// (`rel_type` `m.replace`): an edit of a custom event.
    pub replaces: bool,
    /// Whether its content has a string `body`.
    pub has_body: bool,
    /// The representations of its `m.text` or `org.matrix.msc1767.text`, in
    /// their order: for each, whether it is `text/plain`. A string counts as
    /// one `text/plain` representation. Empty when the content has neither
    /// key, or an empty list.
    pub text: Vec<bool>,
}

/// RN-10. What the selection makes of a row of the fallback's table: the
/// hidden row is drawn by nothing, and every other row is a fallback row.
pub closed spec fn spec_fallback_kind(row: FallbackRow) -> RowKind {
    if row is Hidden {
        RowKind::Undrawn
    } else {
        RowKind::Fallback
    }
}

/// RN-11. The setting one scope's read stands for: `stub` and `hide` as they
/// were read, and `show`, the default, for anything else.
pub closed spec fn spec_read_setting(read: UnsupportedRead) -> UnsupportedEvents {
    match read {
        UnsupportedRead::Stub => UnsupportedEvents::Stub,
        UnsupportedRead::Hide => UnsupportedEvents::Hide,
        _ => UnsupportedEvents::Show,
    }
}

/// RN-11. The `messages.timeline.unsupported_events` of a timeline: what was read for
/// its room when something was, and otherwise what was read for its account.
pub closed spec fn spec_unsupported_events(
    room: UnsupportedRead,
    account: UnsupportedRead,
) -> UnsupportedEvents {
    if room is Nothing {
        spec_read_setting(account)
    } else {
        spec_read_setting(room)
    }
}

/// What reading `messages.timeline.unsupported_events` at one scope gave: the room's
/// value as its account actor resolved it (D54), or the account's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedRead {
    /// Nothing was read: the scope's values have not arrived, the read
    /// failed, or the values hold no text for the setting.
    Nothing,
    /// The text `show`.
    Show,
    /// The text `stub`.
    Stub,
    /// The text `hide`.
    Hide,
    /// A text that is none of the three.
    Unknown,
}

/// The row of the fallback's table that draws an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FallbackRow {
    /// The sender line and `body` as plain text, with the "unsupported"
    /// tag.
    Body,
    /// The sender line and the representation at this position, sanitized
    /// like a formatted message, with the same tag.
    Text(usize),
    /// The one-line stub of a message-like event.
    MessageStub,
    /// The one-line stub of an unknown state event.
    StateStub,
    /// A zero-height row.
    Hidden,
}

/// Decides the key a row's renderer is looked up by, from the shape of its
/// content and the row's own strings: its content kind, its event type and
/// its `msgtype`. A string the row does not have is given empty.
///
/// RN-1: content the SDK understands is looked up by its content kind; an
/// event that keeps only its type, message-like or state, by that type; an
/// `m.room.message` with an unknown `msgtype` by the `msgtype`. The name is
/// the row's own string, unchanged. The function has no precondition and
/// never panics.
pub fn renderer_key<'a>(
    shape: RowShape,
    content_kind: &'a str,
    event_type: &'a str,
    msgtype: &'a str,
) -> (key: RendererKey<'a>)
    ensures
        key.slot == spec_renderer_slot(shape),
        key.name@ == spec_key_name(shape, content_kind@, event_type@, msgtype@),
        // RN-1. One slot for each shape, and the row's own string.
        shape is Typed <==> key.slot is Content,
        shape is OtherMessageLike || shape is OtherState <==> key.slot is EventType,
        shape is UnknownMsgType <==> key.slot is MsgType,
        key.slot is Content ==> key.name@ == content_kind@,
        key.slot is EventType ==> key.name@ == event_type@,
        key.slot is MsgType ==> key.name@ == msgtype@,
{
    match shape {
        RowShape::Typed => RendererKey { slot: RendererSlot::Content, name: content_kind },
        RowShape::OtherMessageLike | RowShape::OtherState => RendererKey {
            slot: RendererSlot::EventType,
            name: event_type,
        },
        RowShape::UnknownMsgType => RendererKey { slot: RendererSlot::MsgType, name: msgtype },
    }
}

/// Decides what draws a row, from who holds the row's key and whether the
/// holder reported that it could not parse the row. The registry asks with
/// `parse_failed` unset before it calls a renderer, and again with it set
/// when the renderer reports a parse failure.
///
/// - RN-2: the holder draws the row exactly when a renderer holds the key,
///   it is a core renderer or its module is active for the row's context,
///   and it parsed the row. A module that is inactive for the context never
///   draws.
/// - RN-3: otherwise the fallback draws it, and the reason is the first
///   that applies: no renderer, an inactive module, a failed parse.
/// - RN-9: the function has no precondition and never panics.
pub fn render_with(holder: Holder, parse_failed: bool) -> (r: Rendering)
    ensures
        r == spec_render_with(holder, parse_failed),
        // RN-2. The holder draws only when it may and it parsed the row.
        r is Renderer <==> (holder is Core || holder == (Holder::Module { active: true }))
            && !parse_failed,
        holder == (Holder::Module { active: false }) ==> r == Rendering::Fallback(
            FallbackReason::Inactive,
        ),
        // RN-3. The reason is the first that applies.
        holder is None <==> r == Rendering::Fallback(FallbackReason::NoRenderer),
        r == Rendering::Fallback(FallbackReason::ParseFailed) ==> parse_failed && !(holder is None)
            && holder != (Holder::Module { active: false }),
{
    match holder {
        Holder::None => Rendering::Fallback(FallbackReason::NoRenderer),
        Holder::Core => parsed_or_fallback(parse_failed),
        Holder::Module { active } => {
            if active {
                parsed_or_fallback(parse_failed)
            } else {
                Rendering::Fallback(FallbackReason::Inactive)
            }
        },
    }
}

/// What draws a row whose key's holder may draw it (RN-2, RN-3).
fn parsed_or_fallback(parse_failed: bool) -> (r: Rendering)
    ensures
        r == if parse_failed {
            Rendering::Fallback(FallbackReason::ParseFailed)
        } else {
            Rendering::Renderer
        },
{
    if parse_failed {
        Rendering::Fallback(FallbackReason::ParseFailed)
    } else {
        Rendering::Renderer
    }
}

/// The representation of an `m.text` that the fallback shows (RN-6).
fn text_choice(plain: &[bool]) -> (i: usize)
    requires
        plain@.len() > 0,
    ensures
        spec_text_choice(plain@, i as int),
{
    let mut at: usize = 0;
    while at < plain.len()
        invariant
            at <= plain@.len(),
            forall|j: int| 0 <= j < at ==> !#[trigger] plain@[j],
        decreases plain@.len() - at,
    {
        if plain[at] {
            return at;
        }
        at += 1;
    }
    0
}

/// Decides which row of the generic fallback's table draws an event, from
/// what the shell extracted of it and the resolved
/// `messages.timeline.unsupported_events`.
///
/// - RN-4: an unknown state event is a one-line stub, whatever the setting
///   says and whatever else was extracted.
/// - RN-5: any other event that replaces another is hidden, whatever the
///   setting says.
/// - RN-6: under `show` any other event shows its `body` when it has one;
///   otherwise the `text/plain` representation of its `m.text`, or the
///   first representation when none is `text/plain`; otherwise a stub. An
///   empty list of representations counts as none.
/// - RN-7: under `stub` it is a stub and under `hide` it is hidden. The
///   setting governs nothing else.
/// - RN-8: one row applies to every event.
/// - RN-9: the function has no precondition and never panics.
pub fn fallback_row(facts: &FallbackFacts, setting: UnsupportedEvents) -> (row: FallbackRow)
    ensures
        spec_fallback_row(*facts, setting, row),
        // RN-4. State events ignore the setting.
        facts.state <==> row is StateStub,
        // RN-5. An event that replaces another is hidden.
        !facts.state && facts.replaces ==> row is Hidden,
        // RN-7. The setting.
        !facts.state && !facts.replaces && setting is Hide ==> row is Hidden,
        !facts.state && !facts.replaces && setting is Stub ==> row is MessageStub,
        row is Hidden ==> !facts.state && (facts.replaces || setting is Hide),
        // RN-6. Content is shown only under `show`: `body` first, then
        // `m.text`.
        row is Body <==> !facts.state && !facts.replaces && setting is Show && facts.has_body,
        row is Text <==> !facts.state && !facts.replaces && setting is Show && !facts.has_body
            && facts.text@.len() > 0,
        row matches FallbackRow::Text(i) ==> spec_text_choice(facts.text@, i as int),
{
    if facts.state {
        return FallbackRow::StateStub;
    }
    if facts.replaces {
        return FallbackRow::Hidden;
    }
    match setting {
        UnsupportedEvents::Hide => FallbackRow::Hidden,
        UnsupportedEvents::Stub => FallbackRow::MessageStub,
        UnsupportedEvents::Show => {
            let text = facts.text.as_slice();
            let representations = text.len();
            if facts.has_body {
                FallbackRow::Body
            } else if representations > 0 {
                FallbackRow::Text(text_choice(text))
            } else {
                FallbackRow::MessageStub
            }
        },
    }
}

/// Decides what the timeline's selection makes of a row the generic
/// fallback draws, from the row of the fallback's table that
/// [`fallback_row`] gave it. `kyubi-ui` passes the answer to
/// [`selectable`](crate::key_pool::selectable).
///
/// RN-10: the hidden row is a row that nothing draws, and every other row
/// of the table is a fallback row. So the selection rests on a fallback row
/// exactly when the table draws something for it (KS-35, D55). The function
/// has no precondition and never panics.
pub fn fallback_kind(row: FallbackRow) -> (kind: RowKind)
    ensures
        kind == spec_fallback_kind(row),
        row is Hidden <==> kind is Undrawn,
        !(row is Hidden) <==> kind is Fallback,
        crate::key_pool::spec_selectable(kind) <==> !(row is Hidden),
{
    let kind = match row {
        FallbackRow::Hidden => RowKind::Undrawn,
        FallbackRow::Body
        | FallbackRow::Text(_)
        | FallbackRow::MessageStub
        | FallbackRow::StateStub => RowKind::Fallback,
    };
    proof {
        crate::key_pool::lemma_ks35_the_selection_rests_on_the_rows_that_are_drawn(kind);
    }
    kind
}

/// Decides the `messages.timeline.unsupported_events` a timeline panel draws its
/// fallback rows by, from what reading the setting gave for the panel's room
/// and for its account.
///
/// RN-11: the room's read decides whenever something was read for the room,
/// and the account's read otherwise. A read stands for `stub` or `hide`
/// only when it is that text; a text that is neither, and nothing read at
/// either scope, is `show`, the default. The setting governs only how an
/// unsupported event looks, so a read that failed never hides one. No
/// precondition and no panic.
pub fn unsupported_events(room: UnsupportedRead, account: UnsupportedRead) -> (setting:
    UnsupportedEvents)
    ensures
        setting == spec_unsupported_events(room, account),
        // The room's read decides when there is one.
        !(room is Nothing) ==> (setting is Stub <==> room is Stub) && (setting is Hide
            <==> room is Hide),
        // Otherwise the account's does.
        room is Nothing ==> (setting is Stub <==> account is Stub) && (setting is Hide
            <==> account is Hide),
        // Nothing read at either scope is the default.
        room is Nothing && account is Nothing ==> setting is Show,
{
    let read = match room {
        UnsupportedRead::Nothing => account,
        _ => room,
    };
    match read {
        UnsupportedRead::Stub => UnsupportedEvents::Stub,
        UnsupportedRead::Hide => UnsupportedEvents::Hide,
        UnsupportedRead::Nothing | UnsupportedRead::Show | UnsupportedRead::Unknown => {
            UnsupportedEvents::Show
        },
    }
}

/// RN-1. The key: one slot for each shape of content, and the name is the
/// row's own string for that slot. A row that keeps only its event type is
/// looked up by that type whether it is message-like or a state event.
pub proof fn lemma_rn1_key_from_shape(
    shape: RowShape,
    content_kind: Seq<char>,
    event_type: Seq<char>,
    msgtype: Seq<char>,
)
    ensures
        spec_renderer_slot(RowShape::Typed) is Content,
        spec_renderer_slot(RowShape::OtherMessageLike) is EventType,
        spec_renderer_slot(RowShape::OtherState) is EventType,
        spec_renderer_slot(RowShape::UnknownMsgType) is MsgType,
        spec_key_name(RowShape::Typed, content_kind, event_type, msgtype) == content_kind,
        spec_key_name(RowShape::OtherMessageLike, content_kind, event_type, msgtype) == event_type,
        spec_key_name(RowShape::OtherState, content_kind, event_type, msgtype) == event_type,
        spec_key_name(RowShape::UnknownMsgType, content_kind, event_type, msgtype) == msgtype,
{
}

/// RN-2, RN-3. What draws a row: the holder exactly when it is a core
/// renderer or an active module's and it parsed the row; otherwise the
/// fallback, for the first reason that applies. An inactive module's
/// renderer never draws, whether or not it could parse.
pub proof fn lemma_rn2_renderer_or_fallback(holder: Holder, parse_failed: bool)
    ensures
        spec_render_with(holder, parse_failed) is Renderer <==> (holder is Core || holder == (
        Holder::Module { active: true })) && !parse_failed,
        spec_render_with(Holder::None, parse_failed) == Rendering::Fallback(
            FallbackReason::NoRenderer,
        ),
        spec_render_with(Holder::Module { active: false }, parse_failed) == Rendering::Fallback(
            FallbackReason::Inactive,
        ),
        spec_render_with(Holder::Core, true) == Rendering::Fallback(FallbackReason::ParseFailed),
        spec_render_with(Holder::Module { active: true }, true) == Rendering::Fallback(
            FallbackReason::ParseFailed,
        ),
        spec_render_with(Holder::Core, false) is Renderer,
        spec_render_with(Holder::Module { active: true }, false) is Renderer,
{
}

/// RN-4, RN-5, RN-7. The rows the setting does not govern, and the setting:
/// an unknown state event is always a stub; any other event that replaces
/// another is always hidden; and of the rest, `hide` hides every one and
/// `stub` makes every one a stub.
pub proof fn lemma_rn4_rows_and_the_setting(
    facts: FallbackFacts,
    setting: UnsupportedEvents,
    row: FallbackRow,
)
    requires
        spec_fallback_row(facts, setting, row),
    ensures
        facts.state <==> row is StateStub,
        !facts.state && facts.replaces ==> row is Hidden,
        !facts.state && !facts.replaces && setting is Hide ==> row is Hidden,
        !facts.state && !facts.replaces && setting is Stub ==> row is MessageStub,
        row is Hidden <==> !facts.state && (facts.replaces || setting is Hide),
        row is Body || row is Text ==> setting is Show && !facts.state && !facts.replaces,
{
}

/// RN-6. Under `show`: `body` comes before `m.text`, and an event with
/// neither is a stub. Of an `m.text`'s representations the fallback shows
/// the first `text/plain` one, and the first one when none is `text/plain`.
pub proof fn lemma_rn6_body_then_text(facts: FallbackFacts, row: FallbackRow, i: int)
    requires
        !facts.state,
        !facts.replaces,
        spec_fallback_row(facts, UnsupportedEvents::Show, row),
    ensures
        facts.has_body <==> row is Body,
        !facts.has_body && facts.text@.len() > 0 <==> row is Text,
        !facts.has_body && facts.text@.len() == 0 <==> row is MessageStub,
        row matches FallbackRow::Text(shown) ==> shown < facts.text@.len() && spec_text_choice(
            facts.text@,
            shown as int,
        ),
        spec_text_choice(facts.text@, i) <==> 0 <= i < facts.text@.len() && ((facts.text@[i]
            && forall|j: int| 0 <= j < i ==> !#[trigger] facts.text@[j]) || (i == 0 && forall|
            j: int,
        |
            0 <= j < facts.text@.len() ==> !#[trigger] facts.text@[j])),
{
}

/// RN-8. One row: the table gives every event exactly one row, so two
/// answers for the same facts and setting are the same row.
pub proof fn lemma_rn8_one_row(
    facts: FallbackFacts,
    setting: UnsupportedEvents,
    a: FallbackRow,
    b: FallbackRow,
)
    requires
        spec_fallback_row(facts, setting, a),
        spec_fallback_row(facts, setting, b),
    ensures
        a == b,
{
}

/// RN-10. The selection and the fallback: a row the table hides is drawn by
/// nothing and is never selected, and every row the table draws is a
/// fallback row, which the selection may rest on (KS-35, D55). So under
/// `messages.timeline.unsupported_events = hide` no unsupported message-like event is
/// selected, and an unknown state event's stub always may be.
pub proof fn lemma_rn10_the_selection_rests_on_what_the_fallback_draws(
    facts: FallbackFacts,
    setting: UnsupportedEvents,
    row: FallbackRow,
)
    requires
        spec_fallback_row(facts, setting, row),
    ensures
        spec_fallback_kind(row) is Undrawn <==> row is Hidden,
        spec_fallback_kind(row) is Fallback <==> !(row is Hidden),
        crate::key_pool::spec_selectable(spec_fallback_kind(row)) <==> !(row is Hidden),
        !facts.state && (facts.replaces || setting is Hide) ==> !crate::key_pool::spec_selectable(
            spec_fallback_kind(row),
        ),
        facts.state ==> crate::key_pool::spec_selectable(spec_fallback_kind(row)),
{
    crate::key_pool::lemma_ks35_the_selection_rests_on_the_rows_that_are_drawn(
        spec_fallback_kind(row),
    );
}

/// RN-11. The room's value, else the account's: what was read for the room
/// decides whenever something was, whatever the account's read; with nothing
/// read for the room the account's read decides; and only a read of `stub`
/// or `hide` at the deciding scope gives that setting, so an unknown text
/// and nothing at all are `show`.
pub proof fn lemma_rn11_the_rooms_value_else_the_accounts(
    room: UnsupportedRead,
    account: UnsupportedRead,
    other: UnsupportedRead,
)
    ensures
        !(room is Nothing) ==> spec_unsupported_events(room, account) == spec_unsupported_events(
            room,
            other,
        ),
        spec_unsupported_events(UnsupportedRead::Nothing, account) == spec_read_setting(account),
        spec_read_setting(room) is Stub <==> room is Stub,
        spec_read_setting(room) is Hide <==> room is Hide,
        spec_read_setting(room) is Show <==> room is Show || room is Unknown || room is Nothing,
        spec_unsupported_events(UnsupportedRead::Nothing, UnsupportedRead::Nothing) is Show,
{
}

} // verus!
