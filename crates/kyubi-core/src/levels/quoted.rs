// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a reply the push rules are asked about (D509): its own text, and
//! not the lines of the answered message that an older client puts before it.
//!
//! Component 117 of [verification.md](../../../../docs/verification.md),
//! properties NL-13 and NL-14; the levels themselves are [`super`].
//!
//! - [`asked_from`]: where in the body of a message the text begins that the
//!   rules are asked about;
//! - [`counted_as`] and [`less_quoted`]: how many of the mentions matrix-sdk
//!   counts are there for such lines alone.
use super::everyone::Verdict;
#[cfg(verus_only)]
use super::{Matched, everyone::spec_counted_for_everyone};
use vstd::prelude::*;

verus! {

/// What is known of a reply apart from its text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    /// Whether it says itself whom it mentions (`m.mentions`).
    pub named: bool,
    /// Whether the message it answers is the account's own; `None` where that
    /// message is not known here.
    pub to_own: Option<bool>,
}

/// What a message is in matrix-sdk's count of mentions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Counted {
    /// Not in it.
    Not,
    /// In it for the lines it quotes alone.
    Quote,
    /// In it for `@room` alone.
    Everyone,
    /// In it for what it says to the user, or for a keyword.
    Own,
}

/// Whether a body begins as the quote of an older client does: with
/// `> <`, or `> * <` where the answered message is an emote.
pub open spec fn spec_opens(body: Seq<char>) -> bool {
    ||| body.len() >= 3 && body[0] == '>' && body[1] == ' ' && body[2] == '<'
    ||| body.len() >= 5 && body[0] == '>' && body[1] == ' ' && body[2] == '*' && body[3] == ' '
        && body[4] == '<'
}

/// Whether a line begins at `at`.
pub open spec fn spec_line_starts(body: Seq<char>, at: int) -> bool {
    at == 0 || 0 < at <= body.len() && body[at - 1] == '\n'
}

/// Whether what stands at `at` is the prefix of a quoted line.
pub open spec fn spec_quotes(body: Seq<char>, at: int) -> bool {
    0 <= at && at + 1 < body.len() && body[at] == '>' && body[at + 1] == ' '
}

/// Where the line after the one of `at` begins, or the body ends.
pub closed spec fn spec_next_line(body: Seq<char>, at: int) -> int
    decreases body.len() - at,
{
    if at < 0 || at >= body.len() {
        body.len() as int
    } else if body[at] == '\n' {
        at + 1
    } else {
        spec_next_line(body, at + 1)
    }
}

/// Where the first line from `at` on begins that is not quoted.
pub closed spec fn spec_lines_end(body: Seq<char>, at: int) -> int
    decreases body.len() - at,
{
    // The next line always begins later; saying so ends the recursion.
    if spec_quotes(body, at) && at < spec_next_line(body, at) <= body.len() {
        spec_lines_end(body, spec_next_line(body, at))
    } else {
        at
    }
}

/// NL-13. Where the reply's own text begins: after the quoted lines and an
/// empty one, and at the front where there are none.
pub closed spec fn spec_quote_end(body: Seq<char>) -> int {
    if spec_opens(body) && body.contains('\n') {
        let end = spec_lines_end(body, 0);
        if end < body.len() && body[end] == '\n' {
            end + 1
        } else {
            end
        }
    } else {
        0
    }
}

/// Where the name begins that the quote gives for who wrote the answered
/// message.
pub open spec fn spec_name_from(body: Seq<char>) -> int {
    if body[2] == '<' {
        3
    } else {
        5
    }
}

/// Where the name that begins at `from` ends; the end of the body where
/// nothing closes it.
pub closed spec fn spec_name_to(body: Seq<char>, from: int) -> int
    decreases body.len() - from,
{
    if from < 0 || from >= body.len() {
        body.len() as int
    } else if body[from] == '>' {
        from
    } else {
        spec_name_to(body, from + 1)
    }
}

/// NL-13. Whether the quote says that somebody else wrote the answered
/// message: it gives a user ID, and that is not `own`.
pub closed spec fn spec_names_another(body: Seq<char>, own: Seq<char>) -> bool {
    let from = spec_name_from(body);
    let to = spec_name_to(body, from);
    spec_opens(body) && to < body.len() && from < to && body[from] == '@' && body.subrange(from, to)
        != own
}

/// NL-13. Whether the quoted lines are left out.
pub closed spec fn spec_leaves_out(body: Seq<char>, reply: Reply, own: Seq<char>) -> bool {
    reply.named || match reply.to_own {
        Some(to_own) => !to_own,
        None => spec_names_another(body, own),
    }
}

/// NL-13. Where the text begins that the push rules are asked about.
pub closed spec fn spec_asked_from(body: Seq<char>, reply: Option<Reply>, own: Seq<char>) -> int {
    match reply {
        Some(reply) if spec_leaves_out(body, reply, own) => spec_quote_end(body),
        _ => 0,
    }
}

/// NL-14. What a message is in matrix-sdk's count.
pub closed spec fn spec_counted_as(
    counted: bool,
    cut: bool,
    all: Verdict,
    to_everyone: bool,
    without: Verdict,
) -> Counted {
    if !counted {
        Counted::Not
    } else if cut && !all.highlight {
        Counted::Quote
    } else if spec_counted_for_everyone(counted, to_everyone, without) {
        Counted::Everyone
    } else {
        Counted::Own
    }
}

/// Finds where the text begins that the push rules are asked about, in the
/// plain `body` of a message. `reply` is `None` for a message that answers
/// none, and `own` is the account's user ID.
///
/// NL-13: the whole body, but for a reply that begins with lines quoted by its
/// client. These are left out where the reply says itself whom it mentions,
/// and where the message it answers is somebody else's; a client that does not
/// say whom it mentions tells the user of an answer by their ID in the quote,
/// so for an answer to the account the body stays whole. Where the answered
/// message is not known, the ID in the quote stands for it. The function has
/// no precondition and never panics.
pub fn asked_from(body: &[char], reply: Option<Reply>, own: &[char]) -> (from: usize)
    ensures
        from == spec_asked_from(body@, reply, own@),
        from <= body@.len(),
        // NL-13, literally. Nothing is left out of a message that is no
        // reply, nor of one whose body begins in another way, nor of an
        // answer to the account that says nothing of mentions.
        reply is None ==> from == 0,
        !spec_opens(body@) ==> from == 0,
        reply matches Some(r) && !r.named && r.to_own == Some(true) ==> from == 0,
        // What is left out are quoted lines, and one empty line after them.
        from > 0 ==> exists|end: int| #[trigger]
            spec_is_quote(body@, end) && (from == end && !(end < body@.len() && body@[end] == '\n')
                || from == end + 1 && body@[end] == '\n'),
        // All of them, wherever the reply says whom it mentions or answers
        // somebody else.
        reply matches Some(r) && (r.named || r.to_own == Some(false)) && spec_opens(body@)
            && body@.contains('\n') ==> from > 0,
{
    0
}

/// Whether the body up to `end` is quoted lines, and what follows is none:
/// there is one such place.
pub open spec fn spec_is_quote(body: Seq<char>, end: int) -> bool {
    &&& 0 < end <= body.len()
    &&& spec_line_starts(body, end) || end == body.len()
    &&& !spec_quotes(body, end)
    &&& forall|at: int|
        0 <= at < end && #[trigger] spec_line_starts(body, at) ==> spec_quotes(body, at)
}

/// Decides what a message is in matrix-sdk's count of a room's mentions.
/// `counted` says that it is in that count, by the push actions the SDK stored
/// with it, which it asked for with the whole body. `cut` says that quoted
/// lines were left out ([`asked_from`]) when the rules gave `all`,
/// `to_everyone` and `without`, which are as [`super::everyone::weigh`] takes
/// them.
///
/// NL-14: one that was cut and does not highlight without the quote is there
/// for the quote alone. Any other is what NL-11 says of it. The function has
/// no precondition and never panics.
pub fn counted_as(
    counted: bool,
    cut: bool,
    all: Verdict,
    to_everyone: bool,
    without: Verdict,
) -> (r: Counted)
    ensures
        r == spec_counted_as(counted, cut, all, to_everyone, without),
        r is Not <==> !counted,
        r is Quote <==> counted && cut && !all.highlight,
        r is Everyone <==> counted && !(cut && !all.highlight) && to_everyone && !without.highlight,
{
    Counted::Not
}

/// Decides how many mentions a room has without those counted for a quote
/// alone: `mentions` is matrix-sdk's count and `quoted` how many of it are
/// [`Counted::Quote`].
///
/// NL-14: the others. The two are read one after the other, so `quoted` may be
/// the larger for a moment: 0 then. The function has no precondition and
/// never panics.
pub fn less_quoted(mentions: u64, quoted: u64) -> (left: u64)
    ensures
        quoted <= mentions ==> left + quoted == mentions,
        quoted >= mentions ==> left == 0,
{
    0
}

/// NL-13 in values, on the specification's own example (1.12, "Fallback for
/// m.text") with a quoted line more, asked for the author `@bo:a`, for
/// somebody else and for one whose answered message is not known.
pub proof fn lemma_nl13_an_answer_in_values()
    ensures
        ({
            let body = "> <@bo:a> hi\n> bo\n\nbo?\n> bo"@;
            let bare = "> <@bo:a> hi"@;
            let typed = "> bo said\n\nno"@;
            let from = |body: Seq<char>, named: bool, to_own: Option<bool>, own: Seq<char>|
                spec_asked_from(body, Some(Reply { named, to_own }), own);
            // The reply's own text, with the line its author quoted by hand.
            &&& from(body, false, Some(false), "@bo:b"@) == 19
            &&& from(body, false, None, "@bo:b"@) == 19
            &&& from(body, true, Some(true), "@bo:a"@) == 19
            &&& from(body, true, None, "@bo:a"@)
                == 19
            // An answer to the account, known or by the ID in the quote.
            &&& from(body, false, Some(true), "@bo:a"@) == 0
            &&& from(body, false, None, "@bo:a"@)
                == 0
            // What is known goes before what the quote says.
            &&& from(body, false, Some(true), "@bo:b"@) == 0
            &&& from(body, false, Some(false), "@bo:a"@)
                == 19
            // One line that is all there is, and a quote typed by hand.
            &&& from(bare, false, Some(false), "@bo:b"@) == 0
            &&& from(typed, false, Some(false), "@bo:b"@) == 0
            &&& spec_asked_from(body, None, "@bo:b"@) == 0
        }),
{
}

/// NL-13. What the reply says itself is always asked about, whatever it is:
/// after a quote and its empty line, all of `text` is left.
pub proof fn lemma_nl13_the_own_text_stays(quote: Seq<char>, text: Seq<char>)
    requires
        spec_opens(quote),
        quote.last() == '\n',
        spec_is_quote(quote, quote.len() as int),
    ensures
        spec_quote_end(quote + seq!['\n'] + text) == quote.len() + 1,
{
}

/// NL-14 with NL-11. Over the messages matrix-sdk counted, what is left without
/// those for a quote is the number of those that highlight by what they say.
pub proof fn lemma_nl14_the_number_is_of_what_is_said(asked: Seq<(bool, Verdict)>)
    ensures
        asked.filter(
            |a: (bool, Verdict)| spec_counted_as(true, a.0, a.1, false, a.1) is Quote,
        ).len() + asked.filter(|a: (bool, Verdict)| !a.0 || a.1.highlight).len() == asked.len(),
{
}

} // verus!
