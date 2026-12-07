// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The composer's draft: whether a text is a message, an escaped message or
//! a slash command, and where the command's name and arguments are; what an
//! edit does to the draft's mentions; and what `escape` does.
//!
//! Component 32 of [verification.md](../../../docs/verification.md),
//! properties SL-1 to SL-5
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#composer-slash-commands))
//! and SL-6 to SL-11
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! A mention is an atomic range of the draft: [`edit_mentions`] takes the
//! draft's length, its mentions and one edit, all in UTF-8 bytes, and
//! answers the edit to carry out on the text and the mentions afterwards.
//! [`escape_step`] takes what is open in the composer and answers the one
//! thing a press of `escape` does. Neither reads the draft's text.
//!
//! The composer passes the draft's bytes to [`split_draft`] before it sends
//! anything (D15):
//!
//! - a text that does not start with a slash is a message, sent as it is;
//! - a text that starts with two slashes is a message too, sent literally
//!   with the first slash removed, so a message can begin with a slash;
//! - any other text that starts with a slash is a command, and is never
//!   sent as a message. Its name is what follows the slash, up to the first
//!   space, tab, line feed or carriage return, and its arguments are what
//!   follows that one separator.
//!
//! The answer gives byte offsets into the draft. They fall between
//! characters of a UTF-8 text, because a slash and the four separators are
//! single bytes that never occur inside a longer character. Looking the
//! name up among the registered commands, calling the command's `parse` and
//! dispatching its action are the shell's. The draft's text is the user's:
//! nothing here is written to a log.
use vstd::prelude::*;

verus! {

/// The byte of a slash.
pub open spec fn slash() -> u8 {
    0x2fu8
}

/// SL-3. Whether a byte ends a command's name: a space, a tab, a line feed
/// or a carriage return.
pub closed spec fn spec_separator(byte: u8) -> bool {
    byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte == 0x0du8
}

/// SL-1. Whether a draft is an ordinary message: it does not start with a
/// slash. The empty draft is one.
pub closed spec fn spec_is_message(text: Seq<u8>) -> bool {
    text.len() == 0 || text[0] != slash()
}

/// SL-2. Whether a draft is an escaped message: it starts with two slashes.
pub closed spec fn spec_is_escaped(text: Seq<u8>) -> bool {
    text.len() >= 2 && text[0] == slash() && text[1] == slash()
}

/// SL-3. Whether a draft is a command: it starts with one slash that no
/// second slash follows.
pub closed spec fn spec_is_command(text: Seq<u8>) -> bool {
    text.len() >= 1 && text[0] == slash() && !(text.len() >= 2 && text[1] == slash())
}

/// SL-3. Where a command's name ends: at the first separator after the
/// slash, or at the end of the draft when there is none.
pub closed spec fn spec_name_end(text: Seq<u8>, end: int) -> bool {
    &&& 1 <= end <= text.len()
    &&& forall|i: int| 1 <= i < end ==> !spec_separator(#[trigger] text[i])
    &&& end < text.len() ==> spec_separator(text[end])
}

/// What a draft is, with byte offsets into it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Draft {
    /// An ordinary message: the whole draft is sent.
    Message,
    /// A message that starts with a slash: the draft is sent from its
    /// second byte on, so one slash is removed.
    Escaped,
    /// A slash command. It is never sent as a message.
    Command {
        /// The name is the bytes from 1 up to this offset.
        name_end: usize,
        /// The arguments are the bytes from this offset on.
        rest: usize,
    },
}

/// Whether a byte ends a command's name.
fn separator(byte: u8) -> (r: bool)
    ensures
        r == spec_separator(byte),
{
    byte == 0x20 || byte == 0x09 || byte == 0x0a || byte == 0x0d
}

/// Decides what the composer's draft is, from its bytes.
///
/// - SL-1: a draft that does not start with a slash, the empty one
///   included, is a message.
/// - SL-2: a draft that starts with two slashes is an escaped message: it
///   is sent from its second byte on.
/// - SL-3: any other draft is a command. Its name runs from byte 1 to the
///   first space, tab, line feed or carriage return, or to the end, and
///   holds none of the four; its arguments start one byte after the name's
///   end, or are empty when the name ends the draft. A lone slash is a
///   command with an empty name.
/// - SL-4: exactly one of the three applies to every draft.
/// - SL-5: the function has no precondition and never panics.
pub fn split_draft(text: &[u8]) -> (draft: Draft)
    ensures
        draft is Message <==> spec_is_message(text@),
        draft is Escaped <==> spec_is_escaped(text@),
        draft is Command <==> spec_is_command(text@),
        draft matches Draft::Command { name_end, rest } ==> {
            &&& spec_name_end(text@, name_end as int)
            &&& name_end < text@.len() ==> rest == name_end + 1
            &&& name_end == text@.len() ==> rest == name_end
            &&& rest <= text@.len()
        },
{
    let n = text.len();
    if n == 0 || text[0] != 0x2f {
        return Draft::Message;
    }
    if n >= 2 && text[1] == 0x2f {
        return Draft::Escaped;
    }
    let mut i: usize = 1;
    while i < n
        invariant
            n == text@.len(),
            1 <= i <= n,
            text@[0] == slash(),
            !(n >= 2 && text@[1] == slash()),
            forall|j: int| 1 <= j < i ==> !spec_separator(#[trigger] text@[j]),
        decreases n - i,
    {
        if separator(text[i]) {
            return Draft::Command { name_end: i, rest: i + 1 };
        }
        i += 1;
    }
    Draft::Command { name_end: n, rest: n }
}

/// SL-1 to SL-4. One of three: every draft is a message, an escaped message
/// or a command, and never two of them. A draft is a message exactly when
/// it does not start with a slash, escaped exactly when it starts with two,
/// and a command exactly when it starts with one that no second follows.
pub proof fn lemma_sl4_every_draft_is_one_of_three(text: Seq<u8>)
    ensures
        spec_is_message(text) || spec_is_escaped(text) || spec_is_command(text),
        !(spec_is_message(text) && spec_is_escaped(text)),
        !(spec_is_message(text) && spec_is_command(text)),
        !(spec_is_escaped(text) && spec_is_command(text)),
        spec_is_message(text) <==> text.len() == 0 || text[0] != slash(),
        spec_is_escaped(text) <==> text.len() >= 2 && text[0] == slash() && text[1] == slash(),
        spec_is_command(text) <==> text.len() >= 1 && text[0] == slash() && !(text.len() >= 2
            && text[1] == slash()),
        spec_is_message(Seq::empty()),
        spec_is_command(seq![slash()]),
{
}

/// SL-3. A command's name ends in one place: two offsets that both end the
/// name are the same, the name holds no separator, and the byte at its end,
/// if there is one, is a separator. The four separators are a space, a tab,
/// a line feed and a carriage return, each a single byte below `0x80`, as
/// the slash is.
pub proof fn lemma_sl3_a_commands_name_ends_in_one_place(text: Seq<u8>, a: int, b: int, byte: u8)
    ensures
        spec_name_end(text, a) && spec_name_end(text, b) ==> a == b,
        spec_name_end(text, a) ==> 1 <= a <= text.len() && (a < text.len() ==> spec_separator(
            text[a],
        )),
        spec_separator(byte) <==> byte == 0x20u8 || byte == 0x09u8 || byte == 0x0au8 || byte
            == 0x0du8,
        spec_separator(byte) ==> byte < 0x80u8,
        slash() < 0x80u8,
        !spec_separator(slash()),
{
    if spec_name_end(text, a) && spec_name_end(text, b) {
        if a < b {
            assert(!spec_separator(text[a]));
        }
        if b < a {
            assert(!spec_separator(text[b]));
        }
    }
}

/// SL-6. Whether `mentions` is the mention list of a draft of `len` bytes:
/// no mention is empty, none ends past the draft's end, and each ends where
/// the next one starts or before it, so no two share a byte and the list is
/// in the draft's order.
pub closed spec fn spec_mentions_ok(len: int, mentions: Seq<Mention>) -> bool {
    &&& forall|i: int|
        0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end
            && mentions[i].end <= len
    &&& forall|i: int, j: int|
        0 <= i < j < mentions.len() ==> (#[trigger] mentions[i]).end <= (
        #[trigger] mentions[j]).start
}

/// SL-7. Whether an offset lies strictly inside a mention: after its first
/// byte and before its end. An offset at either end of a mention is not
/// inside it.
pub closed spec fn spec_inside(mention: Mention, at: int) -> bool {
    mention.start < at < mention.end
}

/// SL-7. The start of the first mention from place `from` on that holds
/// `at` strictly inside, and `at` itself when none does.
pub closed spec fn spec_snap_start(mentions: Seq<Mention>, at: int, from: int) -> int
    decreases mentions.len() - from,
{
    if from < 0 || from >= mentions.len() {
        at
    } else if spec_inside(mentions[from], at) {
        mentions[from].start as int
    } else {
        spec_snap_start(mentions, at, from + 1)
    }
}

/// SL-7. The end of the first mention from place `from` on that holds `at`
/// strictly inside, and `at` itself when none does.
pub closed spec fn spec_snap_end(mentions: Seq<Mention>, at: int, from: int) -> int
    decreases mentions.len() - from,
{
    if from < 0 || from >= mentions.len() {
        at
    } else if spec_inside(mentions[from], at) {
        mentions[from].end as int
    } else {
        spec_snap_end(mentions, at, from + 1)
    }
}

/// SL-7. Where the edit that is carried out starts. A replacement or a
/// deletion that starts inside a mention starts at that mention's start. An
/// insertion inside a mention is made at that mention's end.
pub closed spec fn spec_carried_start(mentions: Seq<Mention>, edit: DraftEdit) -> int {
    if edit.start == edit.end {
        spec_snap_end(mentions, edit.start as int, 0)
    } else {
        spec_snap_start(mentions, edit.start as int, 0)
    }
}

/// SL-7. Where the edit that is carried out ends: at the end of the mention
/// the given end lies inside, and at the given end when it lies in none.
pub closed spec fn spec_carried_end(mentions: Seq<Mention>, edit: DraftEdit) -> int {
    spec_snap_end(mentions, edit.end as int, 0)
}

/// SL-8. By how many bytes the text behind the carried edit moves: the bytes
/// put in less the bytes taken out.
pub closed spec fn spec_edit_delta(mentions: Seq<Mention>, edit: DraftEdit) -> int {
    edit.inserted - (spec_carried_end(mentions, edit) - spec_carried_start(mentions, edit))
}

/// SL-6. The draft's length after the edit is carried out.
pub closed spec fn spec_len_after(len: int, mentions: Seq<Mention>, edit: DraftEdit) -> int {
    len + spec_edit_delta(mentions, edit)
}

/// SL-8. Those of the first `upto` mentions that end at or before `start`,
/// as they are and in their order.
pub closed spec fn spec_before(mentions: Seq<Mention>, start: int, upto: int) -> Seq<Mention>
    decreases upto,
{
    if upto <= 0 || upto > mentions.len() {
        Seq::empty()
    } else if mentions[upto - 1].end <= start {
        spec_before(mentions, start, upto - 1).push(mentions[upto - 1])
    } else {
        spec_before(mentions, start, upto - 1)
    }
}

/// SL-8. A mention moved by `delta` bytes.
pub closed spec fn spec_shifted(mention: Mention, delta: int) -> Mention {
    Mention { start: (mention.start + delta) as usize, end: (mention.end + delta) as usize }
}

/// SL-8. Those of the first `upto` mentions that start at or after `end`,
/// each moved by `delta` bytes, in their order.
pub closed spec fn spec_behind(mentions: Seq<Mention>, end: int, delta: int, upto: int) -> Seq<
    Mention,
>
    decreases upto,
{
    if upto <= 0 || upto > mentions.len() {
        Seq::empty()
    } else if mentions[upto - 1].start >= end {
        spec_behind(mentions, end, delta, upto - 1).push(spec_shifted(mentions[upto - 1], delta))
    } else {
        spec_behind(mentions, end, delta, upto - 1)
    }
}

/// SL-8. The mention the new text makes, when the edit says it is one: it
/// starts where the carried edit starts and covers the bytes put in.
pub closed spec fn spec_new_mention(mentions: Seq<Mention>, edit: DraftEdit) -> Mention {
    Mention {
        start: spec_carried_start(mentions, edit) as usize,
        end: (spec_carried_start(mentions, edit) + edit.inserted) as usize,
    }
}

/// SL-8. The mention list after the edit: the mentions before the carried
/// edit as they are, then the new text when it is a mention, then the
/// mentions behind the carried edit, moved with their text.
pub closed spec fn spec_mentions_after(mentions: Seq<Mention>, edit: DraftEdit) -> Seq<Mention> {
    let before = spec_before(mentions, spec_carried_start(mentions, edit), mentions.len() as int);
    let behind = spec_behind(
        mentions,
        spec_carried_end(mentions, edit),
        spec_edit_delta(mentions, edit),
        mentions.len() as int,
    );
    if edit.mention {
        before.push(spec_new_mention(mentions, edit)) + behind
    } else {
        before + behind
    }
}

/// SL-6. Why an edit is not carried out, and `None` when it is: the first
/// of the faults that holds, in the order of [`EditFault`]'s variants.
pub closed spec fn spec_edit_fault(len: int, mentions: Seq<Mention>, edit: DraftEdit) -> Option<
    EditFault,
> {
    if !spec_mentions_ok(len, mentions) {
        Some(EditFault::Mentions)
    } else if !(edit.start <= edit.end && edit.end <= len) {
        Some(EditFault::Range)
    } else if edit.mention && edit.inserted == 0 {
        Some(EditFault::EmptyMention)
    } else if spec_len_after(len, mentions, edit) > usize::MAX {
        Some(EditFault::TooLong)
    } else {
        None
    }
}

/// SL-10. What one press of `escape` in the composer does: the first of
/// closing the completion menu, cancelling the edit, cancelling the reply
/// and leaving the composer that there is something for.
pub closed spec fn spec_escape_step(state: ComposerState) -> EscapeStep {
    if state.completing {
        EscapeStep::CloseMenu
    } else if state.editing {
        EscapeStep::CancelEdit
    } else if state.replying {
        EscapeStep::CancelReply
    } else {
        EscapeStep::Leave
    }
}

/// SL-11. What carrying a step out leaves of the composer's state: the
/// thing the step names is closed or cancelled, and nothing that comes
/// before it in the order is open afterwards. What comes after it in the
/// order may be anything: a cancelled edit puts the earlier draft back, and
/// that draft may have a reply target. Leaving changes nothing.
pub closed spec fn spec_escape_carried(before: ComposerState, after: ComposerState) -> bool {
    match spec_escape_step(before) {
        EscapeStep::CloseMenu => !after.completing,
        EscapeStep::CancelEdit => !after.completing && !after.editing,
        EscapeStep::CancelReply => !after.completing && !after.editing && !after.replying,
        EscapeStep::Leave => after == before,
    }
}

/// A mention in the draft: the bytes from `start` up to `end` of the
/// draft's UTF-8 text. A mention is atomic: an edit takes it whole or
/// leaves it whole (SL-7).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mention {
    /// The offset of the mention's first byte.
    pub start: usize,
    /// The offset after the mention's last byte.
    pub end: usize,
}

/// One edit of the draft, as the text field makes it: the bytes from
/// `start` up to `end` are replaced by `inserted` bytes of new text. An
/// insertion has `start` equal to `end`, and a deletion puts nothing in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DraftEdit {
    /// The offset of the first byte replaced.
    pub start: usize,
    /// The offset after the last byte replaced.
    pub end: usize,
    /// How many bytes of new text are put in.
    pub inserted: usize,
    /// Whether the new text is one mention, as when a completion is chosen.
    pub mention: bool,
}

/// Why an edit is not carried out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditFault {
    /// The mentions given are not the mention list of the draft: one is
    /// empty or ends past the draft's end, or two overlap or are out of
    /// order.
    Mentions,
    /// The edit does not lie in the draft: it ends before it starts, or
    /// past the draft's end.
    Range,
    /// The new text is said to be a mention and is empty.
    EmptyMention,
    /// The draft after the edit would be longer than a `usize` counts.
    TooLong,
}

/// What an edit of the draft comes to (SL-6 to SL-9).
pub struct Edited {
    /// Where the edit to carry out on the text starts.
    pub start: usize,
    /// Where it ends: the bytes from `start` up to `end` are replaced by
    /// the new text.
    pub end: usize,
    /// The draft's length after the edit.
    pub len: usize,
    /// The mentions after the edit, in the draft's order.
    pub mentions: Vec<Mention>,
}

/// What `escape` in the composer finds (SL-10).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ComposerState {
    /// Whether a completion menu is open.
    pub completing: bool,
    /// Whether the draft is in edit mode: it holds the text of an event
    /// being edited, and the draft that was there before waits.
    pub editing: bool,
    /// Whether the draft has a reply target.
    pub replying: bool,
}

/// What one press of `escape` in the composer does (SL-10).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EscapeStep {
    /// Close the completion menu.
    CloseMenu,
    /// Cancel the edit and put the earlier draft back.
    CancelEdit,
    /// Clear the reply target.
    CancelReply,
    /// Leave the composer: focus goes to the selected event.
    Leave,
}

/// Whether `mentions` is the mention list of a draft of `len` bytes.
fn mentions_ok(len: usize, mentions: &[Mention]) -> (ok: bool)
    ensures
        ok == spec_mentions_ok(len as int, mentions@),
{
    let mut floor: usize = 0;
    let mut i: usize = 0;
    while i < mentions.len()
        decreases mentions.len() - i,
    {
        let mention = mentions[i];
        if mention.start < floor || mention.start >= mention.end || mention.end > len {
            return false;
        }
        floor = mention.end;
        i += 1;
    }
    true
}

/// The start of the first mention that holds `at` strictly inside, or `at`.
fn snap_start(mentions: &[Mention], at: usize) -> (snapped: usize)
    ensures
        snapped == spec_snap_start(mentions@, at as int, 0),
{
    let mut i: usize = 0;
    while i < mentions.len()
        decreases mentions.len() - i,
    {
        let mention = mentions[i];
        if mention.start < at && at < mention.end {
            return mention.start;
        }
        i += 1;
    }
    at
}

/// The end of the first mention that holds `at` strictly inside, or `at`.
fn snap_end(mentions: &[Mention], at: usize) -> (snapped: usize)
    ensures
        snapped == spec_snap_end(mentions@, at as int, 0),
{
    let mut i: usize = 0;
    while i < mentions.len()
        decreases mentions.len() - i,
    {
        let mention = mentions[i];
        if mention.start < at && at < mention.end {
            return mention.end;
        }
        i += 1;
    }
    at
}

/// The mention list after an edit carried out from `start` up to `end`, of
/// a draft whose length after it is known to fit.
fn mentions_after(mentions: &[Mention], edit: DraftEdit, start: usize, end: usize) -> (after: Vec<
    Mention,
>)
    requires
        start == spec_carried_start(mentions@, edit),
        end == spec_carried_end(mentions@, edit),
        exists|len: int| spec_edit_fault(len, mentions@, edit) is None,
    ensures
        after@ == spec_mentions_after(mentions@, edit),
{
    let mut after: Vec<Mention> = Vec::new();
    let mut i: usize = 0;
    while i < mentions.len()
        decreases mentions.len() - i,
    {
        let mention = mentions[i];
        if mention.end <= start {
            after.push(mention);
        }
        i += 1;
    }
    if edit.mention {
        after.push(Mention { start, end: start + edit.inserted });
    }
    let mut j: usize = 0;
    while j < mentions.len()
        decreases mentions.len() - j,
    {
        let mention = mentions[j];
        if mention.start >= end {
            after.push(
                Mention {
                    start: mention.start - (end - start) + edit.inserted,
                    end: mention.end - (end - start) + edit.inserted,
                },
            );
        }
        j += 1;
    }
    after
}

/// Carries out an edit whose mentions and range were found in order.
fn carry(len: usize, mentions: &[Mention], edit: DraftEdit) -> (r: Result<Edited, EditFault>)
    requires
        spec_mentions_ok(len as int, mentions@),
        edit.start <= edit.end,
        edit.end <= len,
        !(edit.mention && edit.inserted == 0),
    ensures
        r matches Err(fault) ==> spec_edit_fault(len as int, mentions@, edit) == Some(fault),
        r matches Ok(done) ==> {
            &&& spec_edit_fault(len as int, mentions@, edit) is None
            &&& done.start == spec_carried_start(mentions@, edit)
            &&& done.end == spec_carried_end(mentions@, edit)
            &&& done.len == spec_len_after(len as int, mentions@, edit)
            &&& done.mentions@ == spec_mentions_after(mentions@, edit)
        },
{
    let end = snap_end(mentions, edit.end);
    let start = if edit.start == edit.end {
        end
    } else {
        snap_start(mentions, edit.start)
    };
    let kept = len - (end - start);
    match kept.checked_add(edit.inserted) {
        None => Err(EditFault::TooLong),
        Some(after) => Ok(
            Edited { start, end, len: after, mentions: mentions_after(mentions, edit, start, end) },
        ),
    }
}

/// Decides what an edit of the composer's draft does to its mentions, and
/// which edit is carried out on the text. `len` is the draft's length in
/// bytes before the edit and `mentions` its mention list.
///
/// - SL-6: the answer is `Ok` exactly when the mentions are the mention
///   list of a draft of `len` bytes, the edit lies in the draft, new text
///   said to be a mention is not empty, and the draft after the edit is no
///   longer than a `usize` counts. Otherwise it is the first of those that
///   fails. The mentions after the edit are the mention list of the draft
///   after it.
/// - SL-7: a mention is atomic. The edit carried out is the given one with
///   each end that lies inside a mention moved to that mention's bound, so
///   it takes every mention it touches whole; an insertion inside a
///   mention is made at the mention's end.
/// - SL-8: a mention before the carried edit keeps its range, a mention
///   behind it moves with its text, a mention the carried edit covers is
///   gone, and new text that is a mention is one.
/// - SL-9: an edit neither of whose ends lies inside a mention is carried
///   out as it was given.
/// - SL-5: the function has no precondition and never panics.
///
/// # Errors
///
/// SL-6: why the edit is not carried out, the first fault that holds in the
/// order of [`EditFault`]'s variants.
pub fn edit_mentions(len: usize, mentions: &[Mention], edit: DraftEdit) -> (r: Result<
    Edited,
    EditFault,
>)
    ensures
// SL-6. `Ok` exactly for an edit without a fault, and otherwise the
// first fault.

        r matches Err(fault) ==> spec_edit_fault(len as int, mentions@, edit) == Some(fault),
        r matches Ok(done) ==> {
            &&& spec_edit_fault(
                len as int,
                mentions@,
                edit,
            ) is None
            // SL-7. The edit carried out.
            &&& done.start == spec_carried_start(mentions@, edit)
            &&& done.end == spec_carried_end(mentions@, edit)
            &&& done.start <= done.end
                <= len
            // SL-6. The draft after it, and its mention list.
            &&& done.len == spec_len_after(len as int, mentions@, edit)
            &&& done.len == len - (done.end - done.start) + edit.inserted
            &&& done.mentions@ == spec_mentions_after(mentions@, edit)
            &&& spec_mentions_ok(done.len as int, done.mentions@)
        },
{
    if !mentions_ok(len, mentions) {
        Err(EditFault::Mentions)
    } else if edit.start > edit.end || edit.end > len {
        Err(EditFault::Range)
    } else if edit.mention && edit.inserted == 0 {
        Err(EditFault::EmptyMention)
    } else {
        carry(len, mentions, edit)
    }
}

/// Decides what one press of `escape` in the composer does, from what is
/// open there. The shell asks on each press, with the state as it is then,
/// and carries the one step out.
///
/// - SL-10: the answer is the first of four that there is something for:
///   close the completion menu, cancel the edit, cancel the reply, leave
///   the composer. One press does one of them, and the composer is left
///   only when no menu is open and neither an edit nor a reply is pending.
/// - SL-5: the function has no precondition and never panics.
pub fn escape_step(state: ComposerState) -> (step: EscapeStep)
    ensures
        step == spec_escape_step(state),
        // SL-10. The design's order.
        step is CloseMenu <==> state.completing,
        step is CancelEdit <==> !state.completing && state.editing,
        step is CancelReply <==> !state.completing && !state.editing && state.replying,
        step is Leave <==> !state.completing && !state.editing && !state.replying,
{
    if state.completing {
        EscapeStep::CloseMenu
    } else if state.editing {
        EscapeStep::CancelEdit
    } else if state.replying {
        EscapeStep::CancelReply
    } else {
        EscapeStep::Leave
    }
}

/// SL-6. When an edit is carried out, and what stands afterwards. An edit
/// has no fault exactly when the mentions are the mention list of the
/// draft, the edit lies in the draft, new text said to be a mention is not
/// empty and the draft after the edit fits a `usize`. Then the carried edit
/// lies in the draft, and the mentions after it are the mention list of the
/// draft after it: none empty, none past the end, none sharing a byte with
/// another, in the draft's order.
pub proof fn lemma_sl6_an_edit_leaves_a_mention_list(
    len: int,
    mentions: Seq<Mention>,
    edit: DraftEdit,
)
    ensures
        spec_edit_fault(len, mentions, edit) is None <==> spec_mentions_ok(len, mentions)
            && edit.start <= edit.end && edit.end <= len && !(edit.mention && edit.inserted == 0)
            && len - (spec_carried_end(mentions, edit) - spec_carried_start(mentions, edit))
            + edit.inserted <= usize::MAX,
        spec_edit_fault(len, mentions, edit) is None ==> {
            &&& 0 <= spec_carried_start(mentions, edit) <= spec_carried_end(mentions, edit) <= len
            &&& spec_len_after(len, mentions, edit) == len - (spec_carried_end(mentions, edit)
                - spec_carried_start(mentions, edit)) + edit.inserted
            &&& spec_mentions_ok(
                spec_len_after(len, mentions, edit),
                spec_mentions_after(mentions, edit),
            )
        },
        // What a mention list is.
        spec_mentions_ok(len, mentions) <==> (forall|i: int|
            0 <= i < mentions.len() ==> (#[trigger] mentions[i]).start < mentions[i].end
                && mentions[i].end <= len) && (forall|i: int, j: int|
            0 <= i < j < mentions.len() ==> (#[trigger] mentions[i]).end <= (
            #[trigger] mentions[j]).start),
{
}

/// SL-7. A mention is atomic: of an edit that is carried out, every mention
/// lies wholly before it, wholly behind it or wholly within it, and only a
/// replacement or a deletion has a mention within it. So no edit cuts a
/// mention.
pub proof fn lemma_sl7_no_edit_cuts_a_mention(
    len: int,
    mentions: Seq<Mention>,
    edit: DraftEdit,
    i: int,
)
    requires
        spec_edit_fault(len, mentions, edit) is None,
        0 <= i < mentions.len(),
    ensures
        ({
            let start = spec_carried_start(mentions, edit);
            let end = spec_carried_end(mentions, edit);
            ||| mentions[i].end <= start
            ||| end <= mentions[i].start
            ||| (start <= mentions[i].start && mentions[i].end <= end && start < end)
        }),
{
}

/// SL-7 and SL-9. Where the carried edit lies. A replacement or a deletion
/// covers the bytes it was given, and each of its ends is the given end or
/// the bound of a mention that held the given end inside. An insertion
/// stays an insertion, at the given place or at the end of the mention that
/// held the place inside. An edit neither of whose ends lies inside a
/// mention is carried out as it was given.
pub proof fn lemma_sl7_the_carried_edit_takes_whole_mentions(
    len: int,
    mentions: Seq<Mention>,
    edit: DraftEdit,
)
    requires
        spec_edit_fault(len, mentions, edit) is None,
    ensures
        ({
            let start = spec_carried_start(mentions, edit);
            let end = spec_carried_end(mentions, edit);
            // A replacement or a deletion covers what it was given.
            &&& edit.start < edit.end ==> start <= edit.start && edit.end <= end
            &&& edit.start < edit.end ==> start == edit.start || exists|i: int|
                0 <= i < mentions.len() && spec_inside(#[trigger] mentions[i], edit.start as int)
                    && start == mentions[i].start
            &&& end == edit.end || exists|i: int|
                0 <= i < mentions.len() && spec_inside(#[trigger] mentions[i], edit.end as int)
                    && end == mentions[i].end
            // An insertion stays one.
            &&& edit.start == edit.end ==> start
                == end
            // SL-9. No end inside a mention: carried out as given.
            &&& (forall|i: int|
                0 <= i < mentions.len() ==> !spec_inside(#[trigger] mentions[i], edit.start as int)
                    && !spec_inside(mentions[i], edit.end as int)) ==> start == edit.start && end
                == edit.end
        }),
        // What inside means: an offset at a mention's bound is not inside it.
        forall|mention: Mention, at: int| #[trigger]
            spec_inside(mention, at) <==> mention.start < at < mention.end,
{
}

/// SL-8. An untouched mention is kept with its text: a mention before the
/// carried edit is in the list after it with the range it had, and a
/// mention behind the carried edit is there moved by the bytes put in less
/// the bytes taken out, which is how far its text moved.
pub proof fn lemma_sl8_an_untouched_mention_keeps_its_text(
    len: int,
    mentions: Seq<Mention>,
    edit: DraftEdit,
    i: int,
)
    requires
        spec_edit_fault(len, mentions, edit) is None,
        0 <= i < mentions.len(),
    ensures
        ({
            let start = spec_carried_start(mentions, edit);
            let end = spec_carried_end(mentions, edit);
            let delta = edit.inserted - (end - start);
            let after = spec_mentions_after(mentions, edit);
            &&& mentions[i].end <= start ==> after.contains(mentions[i])
            &&& end <= mentions[i].start ==> exists|k: int|
                0 <= k < after.len() && (#[trigger] after[k]).start == mentions[i].start + delta
                    && after[k].end == mentions[i].end + delta
        }),
{
}

/// SL-8. Nothing else is a mention afterwards: every mention of the list
/// after an edit is a mention from before the carried edit as it was, or
/// one from behind it moved with its text, or the new text when the edit
/// says that is a mention. So a mention the carried edit covers is gone,
/// and an edit makes no mention but the one it is told of.
pub proof fn lemma_sl8_every_mention_afterwards_is_an_old_one_or_the_new_one(
    len: int,
    mentions: Seq<Mention>,
    edit: DraftEdit,
    k: int,
)
    requires
        spec_edit_fault(len, mentions, edit) is None,
        0 <= k < spec_mentions_after(mentions, edit).len(),
    ensures
        ({
            let start = spec_carried_start(mentions, edit);
            let end = spec_carried_end(mentions, edit);
            let delta = edit.inserted - (end - start);
            let after = spec_mentions_after(mentions, edit);
            ||| exists|i: int|
                0 <= i < mentions.len() && (#[trigger] mentions[i]).end <= start && after[k]
                    == mentions[i]
            ||| exists|i: int|
                0 <= i < mentions.len() && end <= (#[trigger] mentions[i]).start && after[k].start
                    == mentions[i].start + delta && after[k].end == mentions[i].end + delta
            ||| (edit.mention && after[k].start == start && after[k].end == start + edit.inserted)
        }),
        // New text that is a mention is one, and covers exactly that text.
        edit.mention ==> exists|n: int|
            0 <= n < spec_mentions_after(mentions, edit).len() && (#[trigger] spec_mentions_after(
                mentions,
                edit,
            )[n]).start == spec_carried_start(mentions, edit) && spec_mentions_after(
                mentions,
                edit,
            )[n].end == spec_carried_start(mentions, edit) + edit.inserted,
{
}

/// SL-10. One thing a press, in the design's order: the menu is closed
/// first, then the edit is cancelled, then the reply, and the composer is
/// left only when none of the three is there.
pub proof fn lemma_sl10_escape_unwinds_in_order(state: ComposerState)
    ensures
        spec_escape_step(state) is CloseMenu <==> state.completing,
        spec_escape_step(state) is CancelEdit <==> !state.completing && state.editing,
        spec_escape_step(state) is CancelReply <==> !state.completing && !state.editing
            && state.replying,
        spec_escape_step(state) is Leave <==> !state.completing && !state.editing
            && !state.replying,
{
}

/// SL-11. The composer is never a trap: when each step is carried out, the
/// fourth press of `escape` at the latest leaves the composer, whatever was
/// open at the first. Carrying a step out closes or cancels what the step
/// names and opens nothing that comes before it in the order.
pub proof fn lemma_sl11_four_presses_leave_the_composer(
    first: ComposerState,
    second: ComposerState,
    third: ComposerState,
    fourth: ComposerState,
)
    requires
        spec_escape_carried(first, second),
        spec_escape_carried(second, third),
        spec_escape_carried(third, fourth),
    ensures
        spec_escape_step(first) is Leave || spec_escape_step(second) is Leave || spec_escape_step(
            third,
        ) is Leave || spec_escape_step(fourth) is Leave,
        // What carrying a step out leaves.
        spec_escape_step(first) is CloseMenu ==> !second.completing,
        spec_escape_step(first) is CancelEdit ==> !second.completing && !second.editing,
        spec_escape_step(first) is CancelReply ==> !second.completing && !second.editing
            && !second.replying,
        spec_escape_step(first) is Leave ==> second == first,
{
}

} // verus!
