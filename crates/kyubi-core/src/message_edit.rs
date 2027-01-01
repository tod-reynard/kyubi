// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing and deleting messages: which message may be edited, which one
//! `up` in an empty composer edits, which text an edit starts from, what
//! becomes of the draft it puts aside, what sending the edit does, whether
//! a message may be deleted and how; what holds back a room's sends; and
//! what of a message is forwarded, and what becomes of it in the room it is
//! forwarded to.
//!
//! Component 93 of [verification.md](../../../docs/verification.md),
//! properties ME-1 to ME-9 (D250), ME-10 (D251), ME-11 and ME-12 (D252),
//! and ME-13 (D794). The shell reads the plain facts off the timeline's row, the
//! room's power levels, its send queue and the panel's composer, and asks:
//!
//! - [`may_edit`] for a row's menu entry and for `e`, and [`last_editable`]
//!   for `up` in an empty composer;
//! - [`edit_draft`] for the text the edit starts from, then [`begin_edit`]
//!   to put the composer's draft aside and [`end_edit`] to bring it back,
//!   once the edit was sent or cancelled;
//! - [`submit_edit`] when the user sends the edit;
//! - [`deletion`] for a row's menu entry, for `shift-d`, and when an edit
//!   emptied of its text asks to delete the message;
//! - [`held_by`] for the bar over the composer, whenever a room's send queue
//!   changes; with it [`on_its_way`], and [`still_tried`] for the same bar
//!   where nothing has failed and the first request takes long;
//! - [`forwarded_as`] for what a row's message is forwarded as, then
//!   [`edit_draft`] for its text or its caption, and [`place_forward`] when
//!   that is put into the chosen room's panel. None of them sends anything:
//!   the user does, from that panel.
//!
//! While an edit is open, [`submit_edit`] takes the place of
//! [`composer::split_draft`](crate::composer::split_draft): a leading slash
//! is text (D250).
//!
//! That a deletion always asks, and what the dialog says, is the shell's;
//! whether it adds the warning of a pooled row is
//! [`key_pool::needs_confirmation`](crate::key_pool::needs_confirmation)'s
//! (KS-24), and [`key_pool::asks_first`](crate::key_pool::asks_first)'s
//! (KS-41) once the shell reads `key_pool.confirm`.
use vstd::prelude::*;

verus! {

/// ME-1. Whether a message may be edited: the account sent it, the
/// account's own client reads it, it is a text message, an emote or a file,
/// image, audio or video, and it did not fail to send. A message still on
/// its way may be.
pub closed spec fn spec_may_edit(
    own: bool,
    readable: bool,
    kind: MessageKind,
    standing: Standing,
) -> bool {
    own && readable && !(kind is Other) && !(standing is Failed)
}

/// ME-2. The place of the last row that may be edited, looked for from the
/// end.
pub closed spec fn spec_last_editable(editable: Seq<bool>) -> Option<int>
    decreases editable.len(),
{
    if editable.len() == 0 {
        None
    } else if editable.last() {
        Some(editable.len() - 1)
    } else {
        spec_last_editable(editable.drop_last())
    }
}

/// ME-3 and ME-4. The text an edit starts from: `body` where sending it
/// gives the message's formatting again, else the rebuilt Markdown where
/// that does, else `body` for a message that hides nothing. A message that
/// hides text and that neither draft gives again is not opened.
pub closed spec fn spec_edit_draft(hides: bool, body_same: bool, rebuilt_same: bool) -> EditDraft {
    if body_same {
        EditDraft::Body
    } else if rebuilt_same {
        EditDraft::Rebuilt
    } else if hides {
        EditDraft::Refused
    } else {
        EditDraft::Body
    }
}

/// ME-5. The composer once an edit of `row` has begun while it held
/// `draft`: the draft is put aside when the composer wrote a message, and
/// dropped, being an unfinished edit, when it edited one already.
pub closed spec fn spec_begin_edit<D>(mode: Mode<D>, row: u64, draft: D) -> Mode<D> {
    match mode {
        Mode::Message => Mode::Edit { row, held: draft },
        Mode::Edit { held, .. } => Mode::Edit { row, held },
    }
}

/// ME-5. The composer after a run of edits begun one after another, each
/// given as its row and the draft the composer held when it began.
pub closed spec fn spec_begin_all<D>(mode: Mode<D>, begun: Seq<(u64, D)>) -> Mode<D>
    decreases begun.len(),
{
    if begun.len() == 0 {
        mode
    } else {
        spec_begin_edit(spec_begin_all(mode, begun.drop_last()), begun.last().0, begun.last().1)
    }
}

/// ME-6. The composer once its edit has ended, and the draft that comes
/// back: the one put aside, or none when no edit was open.
pub closed spec fn spec_end_edit<D>(mode: Mode<D>) -> (Mode<D>, Option<D>) {
    match mode {
        Mode::Message => (Mode::Message, None),
        Mode::Edit { held, .. } => (Mode::Message, Some(held)),
    }
}

/// ME-7. What sending an edit does: nothing goes out when it changes
/// nothing; a text message or an emote emptied of its text asks to delete
/// the message; an emptied caption is sent, which takes the caption away;
/// and anything else is sent.
pub closed spec fn spec_submit_edit(kind: MessageKind, blank: bool, unchanged: bool) -> Submit {
    if unchanged {
        Submit::Leave
    } else {
        match kind {
            MessageKind::Text | MessageKind::Emote => if blank {
                Submit::AskDelete
            } else {
                Submit::Send
            },
            MessageKind::Media => Submit::Send,
            MessageKind::Other => Submit::Leave,
        }
    }
}

/// ME-8. Whether a message may be deleted, and how: the homeserver redacts
/// one it has, by the right that fits its sender, and the send queue drops
/// one of the account's own that has not reached it.
pub closed spec fn spec_deletion(
    own: bool,
    deletable: bool,
    standing: Standing,
    may_redact_own: bool,
    may_redact_others: bool,
) -> Deletion {
    let right = if own {
        may_redact_own
    } else {
        may_redact_others
    };
    if !deletable {
        Deletion::No
    } else {
        match standing {
            Standing::Held => if right {
                Deletion::Redact
            } else {
                Deletion::No
            },
            Standing::Sending | Standing::Failed => if own {
                Deletion::Discard
            } else {
                Deletion::No
            },
        }
    }
}

/// ME-10. The place of the first request the homeserver refused for good,
/// looked for from the start.
pub closed spec fn spec_first_refused(refused: Seq<bool>) -> Option<int>
    decreases refused.len(),
{
    if refused.len() == 0 {
        None
    } else if refused[0] {
        Some(0)
    } else {
        match spec_first_refused(refused.drop_first()) {
            Some(i) => Some(i + 1),
            None => None,
        }
    }
}

/// ME-10. What holds back a room's sends: the first request that was refused
/// for good, whether the queue is on or off; without one, nothing while the
/// queue is on or nothing waits; and with the queue off the request that
/// failed last, where it is known and still in the list. Which one it is is
/// never guessed from the order of the list. The cast loses nothing: a list
/// the shell can hand over is no longer than a `usize` counts.
pub closed spec fn spec_held_by(refused: Seq<bool>, failed: Option<usize>, on: bool) -> Holding {
    match spec_first_refused(refused) {
        Some(i) => Holding::Request(i as usize),
        None => if on || refused.len() == 0 {
            Holding::Nothing
        } else {
            match failed {
                Some(f) => if f < refused.len() {
                    Holding::Request(f)
                } else {
                    Holding::Unknown
                },
                None => Holding::Unknown,
            }
        },
    }
}

/// ME-13. Since when a room's first request is on its way after `look`, where
/// `since` was the answer before it: not at all while something holds the
/// room back or nothing waits; as before while the same request is the first;
/// and from now on for another one, unless a file waits, whose upload may be
/// what goes out before it.
pub open spec fn spec_on_its_way(since: Option<u64>, look: Look) -> Option<u64> {
    if !(look.held is Nothing) || !look.waits {
        None
    } else if look.same && since is Some {
        since
    } else if look.uploads {
        None
    } else {
        Some(look.now)
    }
}

/// ME-13. The answer after every one of `looks`, from a room not looked at.
pub open spec fn spec_on_its_way_after(looks: Seq<Look>) -> Option<u64>
    decreases looks.len(),
{
    if looks.len() == 0 {
        None
    } else {
        spec_on_its_way(spec_on_its_way_after(looks.drop_last()), looks.last())
    }
}

/// ME-13. Whether a request on its way since `since` is said to be at `now`.
pub open spec fn spec_still_tried(since: Option<u64>, now: u64) -> bool {
    match since {
        Some(since) => now - since >= 15,
        None => false,
    }
}

/// ME-11. What of a message is forwarded: nothing of a row that shows no
/// message; of one that is read with another account's key, that it is
/// forwarded from there; else the file of a message that holds one, with its
/// text only where that is a caption, and the text of any other message.
pub closed spec fn spec_forwarded_as(
    message: bool,
    file: bool,
    captioned: bool,
    pooled: bool,
) -> Forwarded {
    if !message {
        Forwarded::Nothing
    } else if pooled {
        Forwarded::Elsewhere
    } else if file {
        Forwarded::File { caption: captioned }
    } else {
        Forwarded::Text
    }
}

/// ME-12. What becomes of a forward in the chosen room's panel: a text is a
/// draft unless the composer holds an edit, which is named first, or a
/// message from it waits; a file is reviewed unless a review is open; and
/// what is not forwarded from here is not placed.
pub closed spec fn spec_place_forward(
    what: Forwarded,
    editing: bool,
    waits: bool,
    reviewing: bool,
) -> Placed {
    match what {
        Forwarded::File { .. } => if reviewing {
            Placed::Reviewing
        } else {
            Placed::Review
        },
        Forwarded::Text => if editing {
            Placed::Editing
        } else if waits {
            Placed::Waits
        } else {
            Placed::Draft
        },
        Forwarded::Elsewhere | Forwarded::Nothing => Placed::Nothing,
    }
}

/// What a timeline row holds, as far as an edit is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// A text message.
    Text,
    /// An emote.
    Emote,
    /// A file, an image, an audio or a video: an edit changes its caption.
    Media,
    /// Anything whose content an edit does not replace: a notice, a poll, a
    /// sticker, a location, a state event, a message that is deleted already
    /// or one no key opens.
    Other,
}

/// Where a message of the timeline stands on its way to the homeserver.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The homeserver has it.
    Held,
    /// It waits in the send queue or is being sent.
    Sending,
    /// It failed to send and stays in the send queue.
    Failed,
}

/// The text an edit starts from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditDraft {
    /// The message's `body`.
    Body,
    /// The Markdown written from the message's formatting.
    Rebuilt,
    /// None: the message hides text and no draft would hide it again, so it
    /// is not edited.
    Refused,
}

/// What the composer writes. `D` is what the shell puts aside: the draft
/// with its reply target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode<D> {
    /// A message of its own.
    Message,
    /// An edit of a message.
    Edit {
        /// The shell's number for the row that is edited.
        row: u64,
        /// The draft the composer held before the first edit began.
        held: D,
    },
}

/// What sending an edit does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Submit {
    /// The edit ends and nothing is sent.
    Leave,
    /// The user is asked whether to delete the message.
    AskDelete,
    /// The edit is sent.
    Send,
}

/// Whether a message may be deleted, and how.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Deletion {
    /// It may not.
    No,
    /// It is dropped from the send queue. One that is being sent at that
    /// moment is redacted once it is out, which needs the right to redact.
    Discard,
    /// The homeserver is asked to redact it.
    Redact,
}

/// What holds back the other requests of a room's send queue.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Holding {
    /// Nothing does.
    Nothing,
    /// The request at this place of the list, which has failed: it can be
    /// sent again or dropped.
    Request(usize),
    /// Something does, and it is not known which request it is, so none is
    /// offered to be dropped.
    Unknown,
}

/// What a look at a room's send queue finds.
#[derive(Clone, Copy)]
pub struct Look {
    /// The time in seconds, by a clock that never goes back.
    pub now: u64,
    /// [`held_by`]'s answer for the list.
    pub held: Holding,
    /// Whether any request waits.
    pub waits: bool,
    /// Whether the first request is the one that was first at the look before.
    pub same: bool,
    /// Whether a file waits. The SDK lists it after the messages, though its
    /// upload may go out before them.
    pub uploads: bool,
}

/// What of a message is forwarded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Forwarded {
    /// Its file.
    File {
        /// Whether the message's text goes with it, as its caption. Where it
        /// does not, that text is the file's name.
        caption: bool,
    },
    /// Its text.
    Text,
    /// Nothing from here: another account of the window reads the message,
    /// and it is forwarded from that account's room.
    Elsewhere,
    /// Nothing: the row shows no message.
    Nothing,
}

/// What becomes of a forward in the chosen room's panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// The text goes into the composer, behind the draft that is there.
    Draft,
    /// The file opens in the panel's attachment review.
    Review,
    /// Not placed: the composer holds an edit, and the text would become
    /// part of the edited message.
    Editing,
    /// Not placed: a message from the composer is not sent yet, and its text
    /// is still there.
    Waits,
    /// Not placed: an attachment review is open, and another would take its
    /// place.
    Reviewing,
    /// There is nothing to place: nothing is forwarded, or not from here.
    Nothing,
}

/// Decides whether a message may be edited.
///
/// `own` says that the panel's account sent it, and `readable` that this
/// account's own client reads it, not another account's keys through the key
/// pool. ME-1: all of these hold: it is the account's own, it is readable,
/// it is a text message, an emote or media, and it did not fail to send.
/// ME-9: no precondition and no panic.
pub fn may_edit(own: bool, readable: bool, kind: MessageKind, standing: Standing) -> (r: bool)
    ensures
        r == spec_may_edit(own, readable, kind, standing),
        // ME-1. The rule by the values that allow it.
        r <==> own && readable && (kind is Text || kind is Emote || kind is Media) && (
        standing is Held || standing is Sending),
{
    match kind {
        MessageKind::Text | MessageKind::Emote | MessageKind::Media => match standing {
            Standing::Held | Standing::Sending => own && readable,
            Standing::Failed => false,
        },
        MessageKind::Other => false,
    }
}

/// Says which row `up` in an empty composer edits. `editable` has one entry
/// for each loaded row, the oldest first: [`may_edit`]'s answer for it, and
/// `false` for a row that is no message.
///
/// ME-2: the last row that may be edited, and none exactly when none of them
/// may be. ME-9: no precondition and no panic.
pub fn last_editable(editable: &[bool]) -> (r: Option<usize>)
    ensures
        r matches Some(i) ==> spec_last_editable(editable@) == Some(i as int),
        r is None ==> spec_last_editable(editable@) is None,
        // ME-2. The row may be edited and none after it may.
        r matches Some(i) ==> i < editable@.len() && editable@[i as int] && forall|j: int|
            i < j < editable@.len() ==> !editable@[j],
        r is None <==> forall|j: int| 0 <= j < editable@.len() ==> !editable@[j],
{
    let mut at: usize = editable.len();
    assert(editable@.take(at as int) =~= editable@);
    while at > 0
        invariant
            at <= editable@.len(),
            spec_last_editable(editable@) == spec_last_editable(editable@.take(at as int)),
            forall|j: int| at <= j < editable@.len() ==> !editable@[j],
        decreases at,
    {
        assert(editable@.take(at as int).drop_last() =~= editable@.take(at - 1));
        at -= 1;
        if editable[at] {
            return Some(at);
        }
    }
    None
}

/// Decides which text an edit starts from.
///
/// `hides` says that the message hides text (a spoiler). `body_same` says
/// that sending the message's `body` as typed text would give the
/// formatting the message has, and `rebuilt_same` the same of the Markdown
/// written from its formatting.
///
/// - ME-3: `body` where it gives the message again; else the rebuilt
///   Markdown where that does; else `body` when nothing is hidden.
/// - ME-4: a message that hides text never starts from a draft that would
///   not give it again. Where neither would, the edit is refused, and it is
///   refused nowhere else.
/// - ME-9: no precondition and no panic.
pub fn edit_draft(hides: bool, body_same: bool, rebuilt_same: bool) -> (r: EditDraft)
    ensures
        r == spec_edit_draft(hides, body_same, rebuilt_same),
        // ME-3. Each answer exactly when.
        r is Body <==> body_same || !rebuilt_same && !hides,
        r is Rebuilt <==> !body_same && rebuilt_same,
        r is Refused <==> !body_same && !rebuilt_same && hides,
        // ME-4. What hides text starts from a draft that gives it again.
        hides && r is Body ==> body_same,
        hides && r is Rebuilt ==> rebuilt_same,
{
    match (body_same, rebuilt_same, hides) {
        (true, _, _) | (false, false, false) => EditDraft::Body,
        (false, true, _) => EditDraft::Rebuilt,
        (false, false, true) => EditDraft::Refused,
    }
}

/// Begins an edit of `row` in a composer that is in `mode` and holds
/// `draft`.
///
/// ME-5: the composer edits `row`. The draft put aside is `draft` when the
/// composer wrote a message; when it was editing already, it is the one put
/// aside before, and `draft`, the unfinished edit, is dropped. ME-9: no
/// precondition and no panic.
pub fn begin_edit<D>(mode: Mode<D>, row: u64, draft: D) -> (r: Mode<D>)
    ensures
        r == spec_begin_edit(mode, row, draft),
        // ME-5. The row given is the one edited, whatever came before.
        r matches Mode::Edit { row: edited, .. } && edited == row,
        // ME-5. From a message, its draft is put aside.
        mode is Message ==> r == (Mode::Edit { row, held: draft }),
        // ME-5. From another edit, the draft put aside first stays.
        mode matches Mode::Edit { held: first, .. } ==> r == (Mode::Edit { row, held: first }),
{
    match mode {
        Mode::Message => Mode::Edit { row, held: draft },
        Mode::Edit { held, .. } => Mode::Edit { row, held },
    }
}

/// Ends the composer's edit, sent or cancelled, and gives back the draft it
/// put aside.
///
/// ME-6: the composer writes a message again, and the draft put aside comes
/// back; there is none exactly when no edit was open, so ending twice gives
/// it once. ME-9: no precondition and no panic.
pub fn end_edit<D>(mode: Mode<D>) -> (r: (Mode<D>, Option<D>))
    ensures
        r == spec_end_edit(mode),
        // ME-6. No edit is open afterwards.
        r.0 is Message,
        // ME-6. The draft put aside comes back, and nothing else does.
        mode is Message ==> r.1 is None,
        mode matches Mode::Edit { held, .. } ==> r.1 == Some(held),
{
    match mode {
        Mode::Message => (Mode::Message, None),
        Mode::Edit { held, .. } => (Mode::Message, Some(held)),
    }
}

/// Decides what sending an edit does.
///
/// `kind` is what the edited message holds, `blank` says that the edit's
/// text is empty or white space alone, and `unchanged` that it is the text
/// the edit started from.
///
/// ME-7: an unchanged edit ends without a send. A changed one that is blank
/// asks to delete a text message or an emote, and is sent for media, which
/// takes the caption away; any other changed edit is sent. What may not be
/// edited (`Other`) is never sent. ME-9: no precondition and no panic.
pub fn submit_edit(kind: MessageKind, blank: bool, unchanged: bool) -> (r: Submit)
    ensures
        r == spec_submit_edit(kind, blank, unchanged),
        // ME-7. Each answer exactly when.
        r is Leave <==> unchanged || kind is Other,
        r is AskDelete <==> !unchanged && blank && (kind is Text || kind is Emote),
        r is Send <==> !unchanged && (kind is Media || !blank && (kind is Text || kind is Emote)),
{
    if unchanged {
        return Submit::Leave;
    }
    match kind {
        MessageKind::Text | MessageKind::Emote => if blank {
            Submit::AskDelete
        } else {
            Submit::Send
        },
        MessageKind::Media => Submit::Send,
        MessageKind::Other => Submit::Leave,
    }
}

/// Decides whether a message may be deleted, and how.
///
/// `own` says that the panel's account sent it; `deletable` that it is a
/// message-like event that is not deleted already; `may_redact_own` and
/// `may_redact_others` that the room lets the account redact its own
/// messages, and other people's.
///
/// ME-8: a message the homeserver has is redacted where the right that fits
/// its sender is there; one of the account's own that has not reached the
/// homeserver is dropped from the send queue, whatever the rights; nothing
/// else is deleted. ME-9: no precondition and no panic.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the message or one right in the room"
)]
pub fn deletion(
    own: bool,
    deletable: bool,
    standing: Standing,
    may_redact_own: bool,
    may_redact_others: bool,
) -> (r: Deletion)
    ensures
        r == spec_deletion(own, deletable, standing, may_redact_own, may_redact_others),
        // ME-8. Each answer exactly when.
        r is Discard <==> deletable && own && (standing is Sending || standing is Failed),
        r is Redact <==> deletable && standing is Held && (own && may_redact_own || !own
            && may_redact_others),
        // ME-8. Nothing that is no message, or is deleted already.
        !deletable ==> r is No,
{
    if !deletable {
        return Deletion::No;
    }
    let right = if own {
        may_redact_own
    } else {
        may_redact_others
    };
    match standing {
        Standing::Held => if right {
            Deletion::Redact
        } else {
            Deletion::No
        },
        Standing::Sending | Standing::Failed => if own {
            Deletion::Discard
        } else {
            Deletion::No
        },
    }
}

/// Says what holds back a room's sends.
///
/// `refused` has one entry for each request that waits, in the order the SDK
/// lists them, which is not always the order they go out in: whether the
/// homeserver refused it for good. `failed` is the place in that list of the
/// request that failed last, where that is known and it is still listed, and
/// `on` says that the room's queue is on; a failure on the way switches it
/// off.
///
/// ME-10: the first request that was refused; without one, nothing exactly
/// when the queue is on or nothing waits; else the one that failed last; and
/// where that is not known, or is no place of the list, that something does
/// and not which. A request that never failed is never named. ME-9: no
/// precondition and no panic.
pub fn held_by(refused: &[bool], failed: Option<usize>, on: bool) -> (r: Holding)
    ensures
        r == spec_held_by(refused@, failed, on),
        // ME-10. Each answer exactly when.
        r is Nothing <==> (on || refused@.len() == 0) && forall|j: int|
            0 <= j < refused@.len() ==> !refused@[j],
        r is Request <==> (exists|j: int| 0 <= j < refused@.len() && refused@[j]) || !on && (
        failed matches Some(f) && f < refused@.len()),
        r is Unknown <==> !on && refused@.len() > 0 && !(failed matches Some(f) && f
            < refused@.len()) && forall|j: int| 0 <= j < refused@.len() ==> !refused@[j],
        // ME-10. The request named is in the list. If it was refused, none
        // before it was; if not, none was at all, the queue is off, and it
        // is the one that failed last.
        r matches Holding::Request(i) ==> i < refused@.len(),
        r matches Holding::Request(i) ==> refused@[i as int] ==> forall|j: int|
            0 <= j < i ==> !refused@[j],
        r matches Holding::Request(i) ==> !refused@[i as int] ==> !on && failed == Some(i),
        r matches Holding::Request(i) ==> !refused@[i as int] ==> forall|j: int|
            0 <= j < refused@.len() ==> !refused@[j],
{
    let mut i: usize = 0;
    assert(refused@.skip(0) =~= refused@);
    while i < refused.len()
        invariant
            i <= refused@.len(),
            spec_first_refused(refused@) == match spec_first_refused(refused@.skip(i as int)) {
                Some(k) => Some(k + i),
                None => None,
            },
            forall|j: int| 0 <= j < i ==> !refused@[j],
        decreases refused.len() - i,
    {
        assert(refused@.skip(i as int).drop_first() =~= refused@.skip(i + 1));
        if refused[i] {
            return Holding::Request(i);
        }
        i += 1;
    }
    if on || refused.is_empty() {
        return Holding::Nothing;
    }
    match failed {
        Some(f) if f < refused.len() => Holding::Request(f),
        _ => Holding::Unknown,
    }
}

/// ME-13. How many seconds a room's first request may take before the user is
/// told that it is still on its way.
pub const SLOW_SECS: u64 = 15;

/// Says since when a room's first request is on its way, after `look` at its
/// send queue; `since` is the answer of the look before, and none for a room
/// not looked at yet.
///
/// ME-13: nothing is on its way while something holds the room back, which is
/// said in its place, or while nothing waits. The time stands while the same
/// request is the first, also when a file joins it, which cannot go out
/// before it. Another request counts from now, but not while a file waits:
/// its upload is not in the list and may be what goes out first. ME-9: no
/// precondition and no panic.
pub fn on_its_way(since: Option<u64>, look: Look) -> (r: Option<u64>)
    ensures
        r == spec_on_its_way(since, look),
        // ME-13. Each answer exactly when.
        r is None <==> !(look.held is Nothing) || !look.waits || look.uploads && !(look.same
            && since is Some),
        r is Some && look.same && since is Some ==> r == since,
        r is Some && !(look.same && since is Some) ==> r == Some(look.now),
{
    if !matches!(look.held, Holding::Nothing) || !look.waits {
        None
    } else if look.same && since.is_some() {
        since
    } else if look.uploads {
        None
    } else {
        Some(look.now)
    }
}

/// Says whether the user is told that the request on its way since `since`
/// still is, at `now`.
///
/// ME-13: exactly when it has been for at least [`SLOW_SECS`]. ME-9: no
/// precondition and no panic.
pub fn still_tried(since: Option<u64>, now: u64) -> (r: bool)
    ensures
        r == spec_still_tried(since, now),
        // ME-13. Exactly when.
        r <==> (since matches Some(since) && since + SLOW_SECS <= now),
{
    match since {
        Some(since) => since <= now && now - since >= SLOW_SECS,
        None => false,
    }
}

/// Says what of a row's message is forwarded.
///
/// `message` says that the row shows a message's text: no undecryptable one,
/// no poll and no state event. `file` says that it holds a file, and
/// `captioned` that its text is a caption and not the file's name. `pooled`
/// says that the row shows it with another local account's key (D46) and not
/// as this account's own client reads it; such a row says neither whether it
/// holds a file nor whether its text hides something.
///
/// ME-11: a row that shows no message gives nothing, whatever else is said of
/// it; a pooled one is forwarded from the account that reads it and not from
/// here; a message with a file goes as the file, with its text exactly when
/// that is a caption, so a file's name goes neither as a caption nor as a
/// text; and a message without one goes as its text. ME-9: no precondition
/// and no panic.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "each flag is one fact of the row"
)]
pub fn forwarded_as(message: bool, file: bool, captioned: bool, pooled: bool) -> (r: Forwarded)
    ensures
        r == spec_forwarded_as(message, file, captioned, pooled),
        // ME-11. Each answer exactly when.
        r == (Forwarded::File { caption: true }) <==> message && !pooled && file && captioned,
        r == (Forwarded::File { caption: false }) <==> message && !pooled && file && !captioned,
        r is Text <==> message && !pooled && !file,
        r is Elsewhere <==> message && pooled,
        r is Nothing <==> !message,
{
    if !message {
        Forwarded::Nothing
    } else if pooled {
        Forwarded::Elsewhere
    } else if file {
        Forwarded::File { caption: captioned }
    } else {
        Forwarded::Text
    }
}

/// Says what becomes of a forward in the chosen room's panel.
///
/// `editing` says that the panel's composer holds an edit; `waits` that a
/// text from it is on its way to the account's actor, or that such a text,
/// and nothing else, waits for the send-as question; and `reviewing` that
/// another attachment review is open in the panel. Each as it is when the
/// function is asked: for a text, when it is put there; for a file, before it
/// is fetched and once more right before its review opens.
///
/// ME-12: a text becomes a draft exactly where the composer holds no edit and
/// no text of it waits, whatever is under review; where both stand in the
/// way, the edit is named. A file opens a review exactly where none is open,
/// whatever the composer holds. What is not forwarded from here places
/// nothing. ME-9: no precondition and no panic.
pub fn place_forward(what: Forwarded, editing: bool, waits: bool, reviewing: bool) -> (r: Placed)
    ensures
        r == spec_place_forward(what, editing, waits, reviewing),
        // ME-12. Each answer exactly when.
        r is Draft <==> what is Text && !editing && !waits,
        r is Editing <==> what is Text && editing,
        r is Waits <==> what is Text && !editing && waits,
        r is Review <==> what is File && !reviewing,
        r is Reviewing <==> what is File && reviewing,
        r is Nothing <==> what is Elsewhere || what is Nothing,
{
    match what {
        Forwarded::File { .. } if reviewing => Placed::Reviewing,
        Forwarded::File { .. } => Placed::Review,
        Forwarded::Text if editing => Placed::Editing,
        Forwarded::Text if waits => Placed::Waits,
        Forwarded::Text => Placed::Draft,
        Forwarded::Elsewhere | Forwarded::Nothing => Placed::Nothing,
    }
}

/// ME-1 and ME-7. The kinds that may be edited are the ones an edit is sent
/// for: a changed text of the account's own message goes out exactly when
/// the message's kind may be edited at all.
pub proof fn lemma_me1_what_may_be_edited_can_be_sent(kind: MessageKind)
    ensures
        spec_may_edit(true, true, kind, Standing::Held) <==> spec_submit_edit(
            kind,
            false,
            false,
        ) is Send,
        spec_may_edit(true, true, kind, Standing::Held) == spec_may_edit(
            true,
            true,
            kind,
            Standing::Sending,
        ),
{
}

/// ME-2, in values: no rows; none that may be edited; one, before others
/// that may not; the last of several; and the very last row.
pub proof fn lemma_me2_in_values()
    ensures
        spec_last_editable(seq![]) is None,
        spec_last_editable(seq![false, false]) is None,
        spec_last_editable(seq![true, false, false]) == Some(0int),
        spec_last_editable(seq![true, true, false]) == Some(1int),
        spec_last_editable(seq![true, false, true]) == Some(2int),
{
    reveal_with_fuel(spec_last_editable, 4);
}

/// ME-3 and ME-4, in values: the three answers for a message that hides
/// text and for one that does not, for each pair of what the two drafts
/// would give.
pub proof fn lemma_me3_in_values()
    ensures
        spec_edit_draft(false, true, true) is Body,
        spec_edit_draft(false, true, false) is Body,
        spec_edit_draft(false, false, true) is Rebuilt,
        spec_edit_draft(false, false, false) is Body,
        spec_edit_draft(true, true, true) is Body,
        spec_edit_draft(true, true, false) is Body,
        spec_edit_draft(true, false, true) is Rebuilt,
        spec_edit_draft(true, false, false) is Refused,
{
}

/// ME-5 and ME-6. The first draft waits. However many edits begin one after
/// another, one end gives back the draft the composer held before the first
/// of them, and a second end gives nothing. An edit already open keeps its
/// draft through any run of further ones, and the row edited is the last
/// one's.
pub proof fn lemma_me5_the_first_draft_comes_back<D>(row: u64, held: D, begun: Seq<(u64, D)>)
    ensures
        begun.len() > 0 ==> spec_end_edit(spec_begin_all(Mode::<D>::Message, begun)) == (
            Mode::<D>::Message,
            Some(begun[0].1),
        ),
        begun.len() > 0 ==> spec_begin_all(Mode::<D>::Message, begun) == (Mode::Edit {
            row: begun.last().0,
            held: begun[0].1,
        }),
        spec_end_edit(spec_begin_all(Mode::Edit { row, held }, begun)) == (
            Mode::<D>::Message,
            Some(held),
        ),
        spec_end_edit(spec_end_edit(spec_begin_all(Mode::<D>::Message, begun)).0) == (
            Mode::<D>::Message,
            None::<D>,
        ),
    decreases begun.len(),
{
    if begun.len() > 0 {
        lemma_me5_the_first_draft_comes_back(row, held, begun.drop_last());
    }
}

/// ME-7. A blank text never goes out as an edit but for a caption, and an
/// edit that is not sent leaves or asks: in values, for each kind, blank and
/// not.
pub proof fn lemma_me7_in_values()
    ensures
        spec_submit_edit(MessageKind::Text, true, false) is AskDelete,
        spec_submit_edit(MessageKind::Emote, true, false) is AskDelete,
        spec_submit_edit(MessageKind::Media, true, false) is Send,
        spec_submit_edit(MessageKind::Other, true, false) is Leave,
        spec_submit_edit(MessageKind::Text, false, false) is Send,
        spec_submit_edit(MessageKind::Emote, false, false) is Send,
        spec_submit_edit(MessageKind::Media, false, false) is Send,
        spec_submit_edit(MessageKind::Other, false, false) is Leave,
        // Unchanged, blank or not: a caption that was and stays empty too.
        spec_submit_edit(MessageKind::Text, false, true) is Leave,
        spec_submit_edit(MessageKind::Media, true, true) is Leave,
{
}

/// ME-8. Each right counts for its own messages alone: the right over other
/// people's changes nothing for the account's own, and the other way round;
/// no right counts for a message the homeserver does not have. And one of
/// the account's own on its way can be dropped, so where the shell counts
/// every message that may be edited as deletable, an edit that empties one
/// on its way can be carried out.
pub proof fn lemma_me8_each_right_counts_for_its_own(
    deletable: bool,
    standing: Standing,
    right: bool,
    a: bool,
    b: bool,
    readable: bool,
    kind: MessageKind,
)
    ensures
        spec_deletion(true, deletable, standing, right, a) == spec_deletion(
            true,
            deletable,
            standing,
            right,
            b,
        ),
        spec_deletion(false, deletable, standing, a, right) == spec_deletion(
            false,
            deletable,
            standing,
            b,
            right,
        ),
        !(standing is Held) ==> spec_deletion(true, deletable, standing, right, a) == spec_deletion(
            true,
            deletable,
            standing,
            b,
            a,
        ),
        spec_may_edit(true, readable, kind, Standing::Sending) ==> spec_deletion(
            true,
            true,
            Standing::Sending,
            a,
            b,
        ) is Discard,
{
}

/// ME-10, in values. With the queue off and none refused it is the request
/// that failed, also where another stands before it; where that is not known,
/// or its place is past the end, it is never the first by default. One that
/// was refused goes before one that failed, and holds the room back with the
/// queue on too; of several it is the first. Without a refusal nothing holds
/// back a queue that is on, or one that holds nothing.
pub proof fn lemma_me10_in_values()
    ensures
        spec_held_by(seq![false, false], Some(1), false) == Holding::Request(1),
        spec_held_by(seq![false, false], None, false) is Unknown,
        spec_held_by(seq![false, false], Some(2), false) is Unknown,
        spec_held_by(seq![false, false], Some(0), false) == Holding::Request(0),
        spec_held_by(seq![false, true, true], Some(0), false) == Holding::Request(1),
        spec_held_by(seq![false, false, true], None, true) == Holding::Request(2),
        spec_held_by(seq![true, false], Some(1), true) == Holding::Request(0),
        spec_held_by(seq![false, false], Some(1), true) is Nothing,
        spec_held_by(seq![], None, false) is Nothing,
        spec_held_by(seq![], Some(0), false) is Nothing,
{
    reveal_with_fuel(spec_first_refused, 3);
}

/// ME-13, in values. A request that goes out alone is said after 15 seconds
/// and not before. One that waits behind an upload counts from when the file
/// is gone, however long that took. One that was first before a file came
/// goes on counting. A failure ends the count, and so does an empty queue.
pub proof fn lemma_me13_in_values()
    ensures
        ({
            let look = |now: u64, same: bool, uploads: bool|
                Look { now, held: Holding::Nothing, waits: true, same, uploads };
            let failed = |now: u64| Look { held: Holding::Request(0), ..look(now, true, false) };
            let empty = |now: u64| Look { waits: false, ..look(now, false, false) };
            let after = |looks: Seq<Look>| spec_on_its_way_after(looks);
            &&& after(seq![look(5, false, false)]) == Some(5u64)
            &&& !spec_still_tried(Some(5), 19) && spec_still_tried(Some(5), 20)
            &&& after(seq![look(5, false, true), look(60, true, false)]) == Some(60u64)
            &&& after(seq![look(5, false, false), look(9, true, true)]) == Some(5u64)
            &&& after(seq![look(5, false, false), look(30, false, false)]) == Some(30u64)
            &&& after(seq![look(5, false, false), failed(6), look(9, true, false)]) == Some(9u64)
            &&& after(seq![look(5, false, false), empty(6)]) is None
        }),
{
    reveal_with_fuel(spec_on_its_way_after, 4);
    let look = |now: u64, same: bool, uploads: bool|
        Look { now, held: Holding::Nothing, waits: true, same, uploads };
    let failed = |now: u64| Look { held: Holding::Request(0), ..look(now, true, false) };
    let empty = |now: u64| Look { waits: false, ..look(now, false, false) };
    let first = seq![look(5, false, false)];
    assert(seq![look(5, false, true), look(60, true, false)].drop_last() =~= seq![
        look(5, false, true),
    ]);
    assert(seq![look(5, false, false), look(9, true, true)].drop_last() =~= first);
    assert(seq![look(5, false, false), look(30, false, false)].drop_last() =~= first);
    assert(seq![look(5, false, false), empty(6)].drop_last() =~= first);
    let two = seq![look(5, false, false), failed(6)];
    assert(two.drop_last() =~= first);
    assert(seq![look(5, false, false), failed(6), look(9, true, false)].drop_last() =~= two);
}

/// ME-13, over every run of looks: a request that is on its way since `since`
/// was seen first at a look at that time, with no file waiting; and at every
/// look after it the same one was first and nothing held the room back. So
/// what is said to take long is one request that was first all the time.
pub proof fn lemma_me13_one_request_all_the_time(looks: Seq<Look>)
    ensures
        spec_on_its_way_after(looks) matches Some(since) ==> exists|from: int|
            0 <= from < looks.len() && #[trigger] looks[from].now == since && !looks[from].uploads
                && forall|k: int|
                from <= k < looks.len() ==> {
                    &&& (#[trigger] looks[k]).held is Nothing
                    &&& looks[k].waits
                    &&& k > from ==> looks[k].same
                },
    decreases looks.len(),
{
    if looks.len() > 0 {
        let before = looks.drop_last();
        lemma_me13_one_request_all_the_time(before);
        let n = looks.len() - 1;
        if let Some(since) = spec_on_its_way_after(looks) {
            if looks.last().same && spec_on_its_way_after(before) is Some {
                let from = choose|from: int|
                    0 <= from < before.len() && #[trigger] before[from].now == since
                        && !before[from].uploads && forall|k: int|
                        from <= k < before.len() ==> {
                            &&& (#[trigger] before[k]).held is Nothing
                            &&& before[k].waits
                            &&& k > from ==> before[k].same
                        };
                assert(looks[from] == before[from]);
                assert forall|k: int| from <= k < looks.len() implies {
                    &&& (#[trigger] looks[k]).held is Nothing
                    &&& looks[k].waits
                    &&& k > from ==> looks[k].same
                } by {
                    if k < n {
                        assert(looks[k] == before[k]);
                    }
                }
            } else {
                assert(looks[n].now == since);
            }
        }
    }
}

/// ME-11, in values, all sixteen inputs: a text; a file under its name alone;
/// a file with a caption; a row read with another account's key, whatever it
/// says of a file; and no message, whatever else is said of the row.
pub proof fn lemma_me11_in_values()
    ensures
        spec_forwarded_as(true, false, false, false) is Text,
        spec_forwarded_as(true, false, true, false) is Text,
        spec_forwarded_as(true, true, false, false) == (Forwarded::File { caption: false }),
        spec_forwarded_as(true, true, true, false) == (Forwarded::File { caption: true }),
        spec_forwarded_as(true, false, false, true) is Elsewhere,
        spec_forwarded_as(true, false, true, true) is Elsewhere,
        spec_forwarded_as(true, true, false, true) is Elsewhere,
        spec_forwarded_as(true, true, true, true) is Elsewhere,
        spec_forwarded_as(false, false, false, false) is Nothing,
        spec_forwarded_as(false, false, true, false) is Nothing,
        spec_forwarded_as(false, true, false, false) is Nothing,
        spec_forwarded_as(false, true, true, false) is Nothing,
        spec_forwarded_as(false, false, false, true) is Nothing,
        spec_forwarded_as(false, false, true, true) is Nothing,
        spec_forwarded_as(false, true, false, true) is Nothing,
        spec_forwarded_as(false, true, true, true) is Nothing,
{
}

/// ME-12, in values. A text in a panel at rest, beside an open review, in an
/// edit, behind a message that waits, and with both in the way; a file in a
/// panel at rest, beside an edit and a message that waits, and with a review
/// open; and a message forwarded from elsewhere, and nothing, each in a panel
/// at rest and in one where all three hold.
pub proof fn lemma_me12_in_values()
    ensures
        spec_place_forward(Forwarded::Text, false, false, false) is Draft,
        spec_place_forward(Forwarded::Text, false, false, true) is Draft,
        spec_place_forward(Forwarded::Text, true, false, false) is Editing,
        spec_place_forward(Forwarded::Text, false, true, false) is Waits,
        spec_place_forward(Forwarded::Text, true, true, false) is Editing,
        spec_place_forward(Forwarded::File { caption: true }, false, false, false) is Review,
        spec_place_forward(Forwarded::File { caption: false }, false, false, false) is Review,
        spec_place_forward(Forwarded::File { caption: true }, true, true, false) is Review,
        spec_place_forward(Forwarded::File { caption: false }, false, false, true) is Reviewing,
        spec_place_forward(Forwarded::File { caption: true }, true, true, true) is Reviewing,
        spec_place_forward(Forwarded::Elsewhere, false, false, false) is Nothing,
        spec_place_forward(Forwarded::Elsewhere, true, true, true) is Nothing,
        spec_place_forward(Forwarded::Nothing, false, false, false) is Nothing,
        spec_place_forward(Forwarded::Nothing, true, true, true) is Nothing,
{
}

/// ME-11 and ME-12 together. A message with a file reaches the review and
/// never the composer, so its name is never put there as a text; a message
/// without one reaches the composer and never the review. The state of the
/// one says nothing about a forward to the other: an open review changes no
/// answer for a text, an edit or a message that waits none for a file. A row
/// read with another account's key reaches neither, in any panel, whatever is
/// said of a file.
pub proof fn lemma_me12_a_file_never_reaches_the_composer(
    file: bool,
    captioned: bool,
    editing: bool,
    waits: bool,
    reviewing: bool,
    a: bool,
    b: bool,
)
    ensures
        ({
            let file = spec_forwarded_as(true, true, captioned, false);
            let placed = spec_place_forward(file, editing, waits, reviewing);
            &&& placed is Review || placed is Reviewing
            &&& placed == spec_place_forward(file, a, b, reviewing)
        }),
        ({
            let text = spec_forwarded_as(true, false, captioned, false);
            let placed = spec_place_forward(text, editing, waits, reviewing);
            &&& placed is Draft || placed is Editing || placed is Waits
            &&& placed == spec_place_forward(text, editing, waits, a)
        }),
        spec_place_forward(
            spec_forwarded_as(true, file, captioned, true),
            editing,
            waits,
            reviewing,
        ) is Nothing,
{
}

} // verus!
