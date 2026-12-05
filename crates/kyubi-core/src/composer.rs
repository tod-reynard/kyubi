// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The composer's draft: whether a text is a message, an escaped message or
//! a slash command, and where the command's name and arguments are.
//!
//! Component 32 of [verification.md](../../../docs/verification.md),
//! properties SL-1 to SL-5
//! ([features-and-mscs.md](../../../docs/features-and-mscs.md#composer-slash-commands)).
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

} // verus!
