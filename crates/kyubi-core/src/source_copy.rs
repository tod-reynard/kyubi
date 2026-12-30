// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a redacted copy of an event's source shows (D1120).
//!
//! Component 188 of [verification.md](../../../docs/verification.md),
//! properties RC-1 to RC-12. The shell parses the JSON, looks keys and
//! constants up in its lists of known names, collects the names to hide and
//! numbers the stand-ins. What is decided here:
//!
//! - [`treat_field`]: how the values of a field are treated;
//! - [`show_value`]: what is shown of one value, or of an object or an array;
//! - [`pieces`]: how a text is cut, so that nothing in it is copied by accident;
//! - [`stays`]: which pieces are copied and which get a stand-in;
//! - [`text_stays`]: whether the real text stays at all;
//! - [`distance`]: how a time is told from the event's own.
//!
//! A text is not searched for what has to go. It is cut whole, and only what is
//! on a list of public texts, or is no word at all, stays. So an ID that nobody
//! recognised is replaced word by word.
//!
//! The rule for a text is written twice, on purpose. `spec_pieces` cuts it from
//! the left. The clauses of [`pieces`] say of the finished answer what each
//! piece is and what it is not, by `spec_occurs` and without the cut.
#![expect(
    clippy::manual_range_contains,
    reason = "the comparisons are the spec functions' ranges, written as they write them"
)]

use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::{
    is_char_boundary, is_char_boundary_iff_not_is_continuation_byte,
    is_char_boundary_start_end_of_seq, pop_first_scalar, valid_utf8, valid_utf8_split,
};

verus! {

/// How the values of a field are treated.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Treat {
    /// A constant of the specification (`type`, `msgtype`, `membership`,
    /// `algorithm`): kept if it is a known one.
    Constant,
    /// Text that people write back: a body, a caption, a topic, a reason.
    Text,
    /// The same, as HTML (`formatted_body`).
    Html,
    /// Any other known field: IDs, names, and containers such as `content`. Its
    /// words are never kept, also not with the real text.
    Other,
    /// A number that names nobody and tells no file from another, such as a power
    /// level.
    Count,
    /// A time in milliseconds.
    Time,
    /// Keys, hashes, ciphertext, session IDs: nothing of them stays, at any depth.
    Removed,
    /// A field that nobody knows: only the kind of each value, at any depth.
    Unknown,
}

/// What the shell knows of an object's key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// It is on the list of known fields, which treats it so.
    Known(Treat),
    /// It is a Matrix ID, as in the `users` of the power levels.
    Id,
    /// Neither.
    Unlisted,
}

/// A value of JSON, by its kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool,
    /// Any number.
    Number,
    /// A string without a character.
    EmptyString,
    /// Any other string.
    String {
        /// Whether it is on the list of constants.
        known: bool,
    },
    /// An object or an array, also an empty one.
    Container,
}

/// What is shown of a value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// The value itself.
    AsIs,
    /// Only what kind it is: `[string]`, `[number]` or `[boolean]`.
    Kind,
    /// `[removed]`.
    Removed,
    /// The time since the event's own.
    Elapsed,
    /// One stand-in for the whole value.
    StandIn,
    /// The text, piece by piece ([`pieces`]).
    Pieces {
        /// Whether it is HTML.
        html: bool,
    },
    /// The items of an object or an array, each by its own treatment
    /// ([`treat_field`]).
    Inside,
}

/// How a time is told from the event's own.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Distance {
    /// Less than a second before or after it, or the same.
    Same,
    /// After it, by this many whole seconds.
    After {
        /// How many: from 1 to 31,622,400, which are 366 days.
        seconds: u64,
    },
    /// Before it, by this many whole seconds.
    Before {
        /// How many: from 1 to 31,622,400, which are 366 days.
        seconds: u64,
    },
    /// More than 366 days after it.
    LongAfter,
    /// More than 366 days before it.
    LongBefore,
}

/// What a piece of a text is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// One byte of ASCII that belongs to no word: a space, a line break, a
    /// punctuation mark, a control character.
    Shape,
    /// An entry of the fixed texts, such as `https://matrix.to/#/` and `@room`.
    Fixed,
    /// The name of a tag or an attribute that is on the list.
    Markup,
    /// A name to hide.
    Name {
        /// Its place in the list of names.
        index: usize,
    },
    /// Any other word that stands in no tag, or a part of one that stands before a
    /// name.
    Word,
    /// The same in a tag of HTML: a word of its name, of an attribute's name or of an
    /// attribute's value. Whoever reads the message does not see it.
    InTag,
}

/// A piece of a text, by its bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// Where it starts.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
    /// What it is.
    pub what: What,
}

/// RC-1. How a field is treated: as its parent is if that is removed or unknown, so
/// that nothing comes back out of either; else by its own treatment if it is known,
/// by its parent's if its key is an ID, and as unknown if it is neither.
pub closed spec fn spec_treat_field(parent: Treat, key: Key) -> Treat {
    match (parent, key) {
        (Treat::Removed, _) => Treat::Removed,
        (Treat::Unknown, _) => Treat::Unknown,
        (_, Key::Id) => parent,
        (_, Key::Unlisted) => Treat::Unknown,
        (_, Key::Known(own)) => own,
    }
}

/// RC-1. How a value is treated that is reached from a field treated as `from`
/// over these keys, the outermost first.
pub closed spec fn spec_treat_path(from: Treat, keys: Seq<Key>) -> Treat
    decreases keys.len(),
{
    if keys.len() == 0 {
        from
    } else {
        spec_treat_field(spec_treat_path(from, keys.drop_last()), keys.last())
    }
}

/// RC-2. What is shown of a value, by how its field is treated.
pub closed spec fn spec_show_value(treat: Treat, value: Value) -> Shown {
    match (treat, value) {
        (Treat::Removed, _) => Shown::Removed,
        (_, Value::Container) => Shown::Inside,
        (_, Value::Null) => Shown::AsIs,
        (_, Value::EmptyString) => Shown::AsIs,
        (Treat::Unknown, _) => Shown::Kind,
        (_, Value::Bool) => Shown::AsIs,
        (Treat::Count, Value::Number) => Shown::AsIs,
        (Treat::Time, Value::Number) => Shown::Elapsed,
        (_, Value::Number) => Shown::Kind,
        (Treat::Constant, Value::String { known: true }) => Shown::AsIs,
        (Treat::Constant, Value::String { known: false }) => Shown::StandIn,
        (Treat::Text, _) => Shown::Pieces { html: false },
        (Treat::Other, _) => Shown::Pieces { html: false },
        (Treat::Html, _) => Shown::Pieces { html: true },
        (_, _) => Shown::Kind,
    }
}

/// RC-8. Whether a piece is copied as it is.
pub closed spec fn spec_stays(what: What, treat: Treat, real_text: bool) -> bool {
    match what {
        What::Shape | What::Fixed | What::Markup => true,
        What::Name { .. } => false,
        What::Word => real_text && (treat == Treat::Text || treat == Treat::Html),
        What::InTag => false,
    }
}

/// RC-11. How far a time may be from the event's own and still get a number: 366
/// days, in milliseconds.
pub closed spec fn spec_farthest() -> nat {
    366 * 24 * 60 * 60 * 1000
}

/// RC-11. How a time is told from the event's own, both in milliseconds: by the
/// whole seconds between them, or only as long before or after where more than 366
/// days are.
pub closed spec fn spec_distance(base: int, time: int) -> Distance {
    let apart = if time < base {
        base - time
    } else {
        time - base
    };
    if apart / 1000 == 0 {
        Distance::Same
    } else if apart > spec_farthest() {
        if time < base {
            Distance::LongBefore
        } else {
            Distance::LongAfter
        }
    } else if time < base {
        Distance::Before { seconds: (apart / 1000) as u64 }
    } else {
        Distance::After { seconds: (apart / 1000) as u64 }
    }
}

/// RC-12. Whether the real text stays: if the user asked for it, unless a name to
/// hide was not listed.
pub closed spec fn spec_text_stays(asked: bool, all_listed: bool) -> bool {
    if all_listed {
        asked
    } else {
        false
    }
}

/// RC-4. Whether a byte is an ASCII letter, a digit of ASCII or `_`.
pub closed spec fn spec_ascii_word(byte: u8) -> bool {
    ||| b'a' <= byte <= b'z'
    ||| b'A' <= byte <= b'Z'
    ||| b'0' <= byte <= b'9'
    ||| byte == b'_'
}

/// RC-6. Whether a byte belongs to a word: one of those, or a part of a character
/// outside ASCII.
pub closed spec fn spec_word_byte(byte: u8) -> bool {
    spec_ascii_word(byte) || byte >= 0x80u8
}

/// RC-4. A byte with an ASCII capital letter made small.
pub closed spec fn spec_small(byte: u8) -> u8 {
    if b'A' <= byte <= b'Z' {
        (byte + 0x20) as u8
    } else {
        byte
    }
}

/// RC-4. Whether a byte is a digit of a hexadecimal number.
pub closed spec fn spec_hex(byte: u8) -> bool {
    ||| b'0' <= byte <= b'9'
    ||| b'a' <= spec_small(byte) <= b'f'
}

/// RC-4. Whether a percent escape, such as the `%3A` of a link, ends right
/// before `at`.
pub closed spec fn spec_escape_before(text: Seq<u8>, at: int) -> bool {
    &&& 3 <= at <= text.len()
    &&& text[at - 3] == b'%'
    &&& spec_hex(text[at - 2])
    &&& spec_hex(text[at - 1])
}

/// RC-4. Whether a cut at `at` would divide an ASCII word: a byte of one stands
/// on both sides, and the one before is not the end of a percent escape.
pub closed spec fn spec_inside_word(text: Seq<u8>, at: int) -> bool {
    &&& 0 < at < text.len()
    &&& spec_ascii_word(text[at - 1])
    &&& spec_ascii_word(text[at])
    &&& !spec_escape_before(text, at)
}

/// RC-4. Whether the first `count` bytes of an entry are those at `at`, but for the
/// case of ASCII letters.
pub closed spec fn spec_same(text: Seq<u8>, entry: Seq<u8>, at: int, count: int) -> bool
    decreases count,
{
    count <= 0 || (spec_small(text[at + count - 1]) == spec_small(entry[count - 1]) && spec_same(
        text,
        entry,
        at,
        count - 1,
    ))
}

/// RC-4. Whether an entry of a list stands at `at`: it is not empty, the bytes
/// there equal it but for the case of ASCII letters, and neither of its edges
/// divides an ASCII word.
pub closed spec fn spec_stands(text: Seq<u8>, entry: Seq<u8>, at: int) -> bool {
    &&& entry.len() > 0
    &&& 0 <= at
    &&& at + entry.len() <= text.len()
    &&& spec_same(text, entry, at, entry.len() as int)
    &&& !spec_inside_word(text, at)
    &&& !spec_inside_word(text, at + entry.len())
}

/// RC-5. Which entry of a list stands at `at`: the longest, and the first among
/// equals.
pub closed spec fn spec_best(text: Seq<u8>, list: Seq<Seq<u8>>, at: int) -> Option<int>
    decreases list.len(),
{
    if list.len() == 0 {
        None
    } else {
        let before = spec_best(text, list.drop_last(), at);
        if spec_stands(text, list.last(), at) && (before matches Some(k) ==> list[k].len()
            < list.last().len()) {
            Some(list.len() - 1)
        } else {
            before
        }
    }
}

/// RC-5. Whether a name starts among the bytes from `at` up to and without `end`, and
/// ends behind them.
pub closed spec fn spec_name_leaves(text: Seq<u8>, names: Seq<Seq<u8>>, at: int, end: int) -> bool
    decreases end - at,
{
    at < end && ((spec_best(text, names, at) matches Some(k) && at + names[k].len() > end)
        || spec_name_leaves(text, names, at + 1, end))
}

/// RC-5. Which public text a piece at `at` takes: the longest entry of the list that
/// stands there and that no name leaves, and the first among equals.
pub closed spec fn spec_best_public(
    text: Seq<u8>,
    list: Seq<Seq<u8>>,
    names: Seq<Seq<u8>>,
    at: int,
) -> Option<int>
    decreases list.len(),
{
    if list.len() == 0 {
        None
    } else {
        let before = spec_best_public(text, list.drop_last(), names, at);
        if spec_stands(text, list.last(), at) && !spec_name_leaves(
            text,
            names,
            at,
            at + list.last().len(),
        ) && (before matches Some(k) ==> list[k].len() < list.last().len()) {
            Some(list.len() - 1)
        } else {
            before
        }
    }
}

/// RC-7. Where in HTML a place is, right before a byte.
#[derive(PartialEq, Eq)]
pub ghost enum Place {
    /// In text.
    Text,
    /// Right behind a `<`.
    Open,
    /// Right behind a `</`.
    Closing,
    /// In a tag behind the first letter of its name, outside every value.
    Tag,
    /// Behind an `=` in a tag, before the value.
    Equals,
    /// In a value that goes on until this quotation mark.
    Quoted {
        /// The mark.
        mark: u8,
    },
    /// In a value without quotation marks.
    Bare,
}

/// RC-7. Whether a byte is white space of ASCII.
pub closed spec fn spec_space(byte: u8) -> bool {
    byte == b' ' || byte == b'\t' || byte == b'\n' || byte == 0x0Cu8 || byte == b'\r'
}

/// RC-7. Whether a byte is an ASCII letter.
pub closed spec fn spec_letter(byte: u8) -> bool {
    b'a' <= spec_small(byte) <= b'z'
}

/// RC-7. Where a place is behind a byte, by where it was before it.
pub closed spec fn spec_behind(before: Place, byte: u8) -> Place {
    match before {
        Place::Text => if byte == b'<' {
            Place::Open
        } else {
            Place::Text
        },
        Place::Open | Place::Closing => if spec_letter(byte) {
            Place::Tag
        } else if byte == b'<' {
            Place::Open
        } else if byte == b'/' && before == Place::Open {
            Place::Closing
        } else {
            Place::Text
        },
        Place::Tag => if byte == b'>' {
            Place::Text
        } else if byte == b'=' {
            Place::Equals
        } else {
            Place::Tag
        },
        Place::Equals => if byte == b'>' {
            Place::Text
        } else if spec_space(byte) {
            Place::Equals
        } else if byte == b'"' || byte == b'\'' {
            Place::Quoted { mark: byte }
        } else {
            Place::Bare
        },
        Place::Quoted { mark } => if byte == mark {
            Place::Tag
        } else {
            before
        },
        Place::Bare => if byte == b'>' {
            Place::Text
        } else if spec_space(byte) {
            Place::Tag
        } else {
            Place::Bare
        },
    }
}

/// RC-7. Where the place `at` of an HTML text is.
pub closed spec fn spec_place(text: Seq<u8>, at: int) -> Place
    decreases at,
{
    if 0 < at <= text.len() {
        spec_behind(spec_place(text, at - 1), text[at - 1])
    } else {
        Place::Text
    }
}

/// RC-7. Whether the name of a tag or an attribute may stand at `at`.
pub closed spec fn spec_name_place(text: Seq<u8>, at: int) -> bool {
    let place = spec_place(text, at);
    place == Place::Open || place == Place::Closing || place == Place::Tag
}

/// RC-7. Whether the byte at `at` of an HTML text lies in a tag: behind it the tag is
/// not over. A `<` that starts none does not count.
pub closed spec fn spec_in_tag(text: Seq<u8>, at: int) -> bool {
    spec_place(text, at + 1) != Place::Text
}

/// The three lists of [`pieces`], as spec values.
pub ghost struct Lists {
    /// Texts that stay.
    pub fixed: Seq<Seq<u8>>,
    /// Names to hide.
    pub names: Seq<Seq<u8>>,
    /// Names of tags and attributes that stay.
    pub markup: Seq<Seq<u8>>,
}

/// The bytes of each entry of a list.
pub open spec fn spec_entries(list: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    Seq::new(list.len(), |k: int| list[k]@)
}

/// RC-6. Where a word that goes on at `at` ends: at the first place with no byte
/// of a word, or where a fixed text that no name leaves, or a name, stands.
pub closed spec fn spec_word_end(text: Seq<u8>, lists: Lists, at: int) -> int
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_word_byte(text[at]) && spec_best_public(
        text,
        lists.fixed,
        lists.names,
        at,
    ) is None && spec_best(text, lists.names, at) is None {
        spec_word_end(text, lists, at + 1)
    } else {
        at
    }
}

/// RC-5 to RC-7. Where the piece that starts at `at` ends, and what it is, by the
/// first that applies: a fixed text, the name of a tag or an attribute, a name, a
/// word, one byte.
pub closed spec fn spec_piece(text: Seq<u8>, html: bool, lists: Lists, at: int) -> (int, What) {
    let fixed = spec_best_public(text, lists.fixed, lists.names, at);
    let markup = spec_best_public(text, lists.markup, lists.names, at);
    if let Some(k) = fixed {
        (at + lists.fixed[k].len(), What::Fixed)
    } else if html && spec_name_place(text, at) && markup is Some {
        (at + lists.markup[markup->Some_0].len(), What::Markup)
    } else if let Some(k) = spec_best(text, lists.names, at) {
        (at + lists.names[k].len(), What::Name { index: k as usize })
    } else if spec_word_byte(text[at]) {
        (
            spec_word_end(text, lists, at + 1),
            if html && spec_in_tag(text, at) {
                What::InTag
            } else {
                What::Word
            },
        )
    } else {
        (at + 1, What::Shape)
    }
}

/// RC-3. The pieces of a text from `at` on, each as its start, its end and what it
/// is: one starts at `at`, and the next where it ends. Every piece ends behind its
/// start and in the text; that is asked here only so that the function ends.
pub closed spec fn spec_pieces_from(text: Seq<u8>, html: bool, lists: Lists, at: int) -> Seq<
    (int, int, What),
>
    decreases text.len() - at,
{
    if 0 <= at < text.len() {
        let (end, what) = spec_piece(text, html, lists, at);
        if at < end <= text.len() {
            seq![(at, end, what)] + spec_pieces_from(text, html, lists, end)
        } else {
            Seq::empty()
        }
    } else {
        Seq::empty()
    }
}

/// RC-3. The pieces of a text.
pub closed spec fn spec_pieces(text: Seq<u8>, html: bool, lists: Lists) -> Seq<(int, int, What)> {
    spec_pieces_from(text, html, lists, 0)
}

/// The pieces of an answer, as numbers.
pub open spec fn spec_found(found: Seq<Piece>) -> Seq<(int, int, What)> {
    Seq::new(found.len(), |k: int| (found[k].start as int, found[k].end as int, found[k].what))
}

/// RC-4, a second time: whether two bytes are the same but for the case of an
/// ASCII letter.
pub open spec fn spec_alike(one: u8, other: u8) -> bool {
    ||| one == other
    ||| b'a' <= one <= b'z' && one == other + 0x20
    ||| b'a' <= other <= b'z' && other == one + 0x20
}

/// RC-4, a second time: whether the bytes from `from` up to and without `to` are
/// an entry of a list: they are some bytes, as many as the entry has, each alike,
/// and the text can be cut before and behind them without dividing an ASCII word.
pub open spec fn spec_occurs(text: Seq<u8>, entry: Seq<u8>, from: int, to: int) -> bool {
    &&& 0 <= from < to <= text.len()
    &&& entry.len() == to - from
    &&& forall|at: int| from <= at < to ==> spec_alike(#[trigger] text[at], entry[at - from])
    &&& !spec_inside_word(text, from)
    &&& !spec_inside_word(text, to)
}

/// RC-4, a second time: whether those bytes are any entry of the list.
pub open spec fn spec_one_of(text: Seq<u8>, list: Seq<Vec<u8>>, from: int, to: int) -> bool {
    exists|j: int| 0 <= j < list.len() && #[trigger] spec_occurs(text, list[j]@, from, to)
}

/// RC-5, a second time: whether a name begins at one of the bytes from `from` up to
/// and without `to`, the first one included, and ends behind `to`.
pub open spec fn spec_crossed(text: Seq<u8>, names: Seq<Vec<u8>>, from: int, to: int) -> bool {
    exists|j: int, start: int, end: int|
        0 <= j < names.len() && from <= start < to < end && #[trigger] spec_occurs(
            text,
            names[j]@,
            start,
            end,
        )
}

/// RC-6, a second time: whether any name starts at `at`.
pub open spec fn spec_name_starts(text: Seq<u8>, names: Seq<Vec<u8>>, at: int) -> bool {
    exists|to: int| #[trigger] spec_one_of(text, names, at, to)
}

/// RC-6, a second time: whether any fixed text starts at `at` that no name crosses.
pub open spec fn spec_fixed_starts(
    text: Seq<u8>,
    fixed: Seq<Vec<u8>>,
    names: Seq<Vec<u8>>,
    at: int,
) -> bool {
    exists|to: int| #[trigger]
        spec_one_of(text, fixed, at, to) && !spec_crossed(text, names, at, to)
}

/// RC-5, a second time: whether the byte at `at` lies in a piece that is no word
/// and no single byte: a fixed text or a name that starts there or before, or the
/// name of a tag or an attribute that starts before.
pub open spec fn spec_caught(found: Seq<Piece>, at: int) -> bool {
    exists|k: int|
        0 <= k < found.len() && (#[trigger] found[k]).start <= at < found[k].end
            && match found[k].what {
            What::Fixed | What::Name { .. } => true,
            What::Markup => found[k].start < at,
            What::Word | What::InTag | What::Shape => false,
        }
}

/// RC-5, a second time: whether a name that stands from `from` up to `to` is hidden or
/// held whole: its first byte lies in a public text that holds all of it, in the piece
/// of a name that starts there and is no shorter, or in that of a name that starts
/// before.
pub open spec fn spec_covered(found: Seq<Piece>, from: int, to: int) -> bool {
    exists|k: int|
        0 <= k < found.len() && (#[trigger] found[k]).start <= from < found[k].end
            && match found[k].what {
            What::Fixed | What::Markup => to <= found[k].end,
            What::Name { .. } => to <= found[k].end || found[k].start < from,
            What::Word | What::InTag | What::Shape => false,
        }
}

/// RC-7, a second time: whether a `<` stands somewhere before `at` with a name of
/// a tag, or `/`, behind it, or right before `at`.
pub open spec fn spec_behind_a_tag_start(text: Seq<u8>, at: int) -> bool {
    exists|open: int|
        0 <= open < at <= text.len() && #[trigger] text[open] == b'<' && (open + 1 == at
            || text[open + 1] == b'/' || b'a' <= text[open + 1] <= b'z' || b'A' <= text[open + 1]
            <= b'Z')
}

/// RC-7, a second time: whether a tag that starts before `at` goes on there: a `<`
/// stands before it with a letter right behind, and no `>` in between.
pub open spec fn spec_no_end_of_a_tag(text: Seq<u8>, at: int) -> bool {
    exists|open: int|
        0 <= open < at < text.len() && #[trigger] text[open] == b'<' && (b'a' <= text[open + 1]
            <= b'z' || b'A' <= text[open + 1] <= b'Z') && forall|k: int|
            open < k < at ==> #[trigger] text[k] != b'>'
}

/// RC-9. Whether every entry of a list is UTF-8.
pub open spec fn spec_all_utf8(list: Seq<Vec<u8>>) -> bool {
    forall|j: int| 0 <= j < list.len() ==> valid_utf8(#[trigger] list[j]@)
}

/// Says how the values of a field are treated, by its parent's treatment and what
/// is known of its key. The items of an array are treated as the array is, without
/// a call, and the event itself is [`Treat::Other`].
///
/// - RC-1: under `Removed` everything is `Removed`, and under `Unknown` everything is
///   `Unknown`. Elsewhere an ID as the key takes the parent's treatment, a key on no
///   list is `Unknown`, and a known one has its own.
/// - RC-10: the function has no precondition and never panics.
pub fn treat_field(parent: Treat, key: Key) -> (treat: Treat)
    ensures
        treat == spec_treat_field(parent, key),
        // A second time, by the answer.
        treat == Treat::Removed <==> parent == Treat::Removed || parent != Treat::Unknown && key
            == Key::Known(Treat::Removed),
        treat == Treat::Unknown <==> parent == Treat::Unknown || parent != Treat::Removed && (key
            == Key::Unlisted || key == Key::Known(Treat::Unknown)),
        treat != Treat::Removed && treat != Treat::Unknown ==> key == Key::Known(treat) || key
            == Key::Id && treat == parent,
{
    match (parent, key) {
        (Treat::Removed, _) => Treat::Removed,
        (Treat::Unknown, _) | (_, Key::Unlisted) => Treat::Unknown,
        (_, Key::Id) => parent,
        (_, Key::Known(own)) => own,
    }
}

/// Says what is shown of a value, by how its field is treated.
///
/// - RC-2: of what is `Removed`, nothing, and of an object there not even its keys.
///   Elsewhere an object or an array is shown with its items, each by its own
///   treatment; `null` and an empty string are shown; of a value in an unknown field
///   only its kind; `true` and `false`; a number only as a `Count`, and as a time
///   since the event's own as a `Time`; a constant if it is known, else one stand-in;
///   and a text in pieces.
/// - RC-10: the function has no precondition and never panics.
pub fn show_value(treat: Treat, value: Value) -> (shown: Shown)
    ensures
        shown == spec_show_value(treat, value),
        // A second time, by the answer.
        shown == Shown::Removed <==> treat == Treat::Removed,
        shown == Shown::AsIs <==> treat != Treat::Removed && (value == Value::Null || value
            == Value::EmptyString || value == Value::Bool && treat != Treat::Unknown || value
            == Value::Number && treat == Treat::Count || value == (Value::String { known: true })
            && treat == Treat::Constant),
        shown == Shown::Elapsed <==> value == Value::Number && treat == Treat::Time,
        shown == Shown::StandIn <==> value == (Value::String { known: false }) && treat
            == Treat::Constant,
        shown == (Shown::Pieces { html: true }) <==> value is String && treat == Treat::Html,
        shown == (Shown::Pieces { html: false }) <==> value is String && (treat == Treat::Text
            || treat == Treat::Other),
        shown == Shown::Inside <==> value == Value::Container && treat != Treat::Removed,
{
    match (treat, value) {
        (Treat::Removed, _) => Shown::Removed,
        (_, Value::Container) => Shown::Inside,
        (_, Value::Null | Value::EmptyString) => Shown::AsIs,
        (Treat::Unknown, _) => Shown::Kind,
        (_, Value::Bool)
        | (Treat::Count, Value::Number)
        | (Treat::Constant, Value::String { known: true }) => Shown::AsIs,
        (Treat::Time, Value::Number) => Shown::Elapsed,
        (_, Value::Number) => Shown::Kind,
        (Treat::Constant, Value::String { known: false }) => Shown::StandIn,
        (Treat::Text | Treat::Other, _) => Shown::Pieces { html: false },
        (Treat::Html, _) => Shown::Pieces { html: true },
        (_, _) => Shown::Kind,
    }
}

/// Where in HTML a place is, as the scan keeps it: a [`Place`] that exists at run
/// time.
#[derive(Clone, Copy)]
enum Spot {
    Text,
    Open,
    Closing,
    Tag,
    Equals,
    Quoted { mark: u8 },
    Bare,
}

/// RC-7. The place that a spot stands for.
spec fn spec_spot(spot: Spot) -> Place {
    match spot {
        Spot::Text => Place::Text,
        Spot::Open => Place::Open,
        Spot::Closing => Place::Closing,
        Spot::Tag => Place::Tag,
        Spot::Equals => Place::Equals,
        Spot::Quoted { mark } => Place::Quoted { mark },
        Spot::Bare => Place::Bare,
    }
}

/// A place in a list, as a number.
spec fn spec_number(place: Option<usize>) -> Option<int> {
    match place {
        Some(k) => Some(k as int),
        None => None,
    }
}

/// The three lists of [`pieces`] in one value.
#[derive(Clone, Copy)]
struct Given<'a> {
    fixed: &'a [Vec<u8>],
    names: &'a [Vec<u8>],
    markup: &'a [Vec<u8>],
}

/// The same lists as spec values.
spec fn spec_given(given: Given<'_>) -> Lists {
    Lists {
        fixed: spec_entries(given.fixed@),
        names: spec_entries(given.names@),
        markup: spec_entries(given.markup@),
    }
}

/// RC-4. A byte with an ASCII capital letter made small.
fn small(byte: u8) -> (made: u8)
    ensures
        made == spec_small(byte),
{
    if b'A' <= byte && byte <= b'Z' {
        byte + 0x20
    } else {
        byte
    }
}

/// RC-4. Whether a byte is an ASCII letter, a digit of ASCII or `_`.
fn ascii_word(byte: u8) -> (is: bool)
    ensures
        is == spec_ascii_word(byte),
{
    let low = small(byte);
    b'a' <= low && low <= b'z' || b'0' <= byte && byte <= b'9' || byte == b'_'
}

/// RC-4. Whether a byte is a digit of a hexadecimal number.
fn hex(byte: u8) -> (is: bool)
    ensures
        is == spec_hex(byte),
{
    let low = small(byte);
    b'0' <= byte && byte <= b'9' || b'a' <= low && low <= b'f'
}

/// RC-4. Whether a cut at `at` would divide an ASCII word.
fn inside_word(text: &[u8], at: usize) -> (inside: bool)
    ensures
        inside == spec_inside_word(text@, at as int),
{
    0 < at && at < text.len() && ascii_word(text[at - 1]) && ascii_word(text[at]) && !(3 <= at
        && text[at - 3] == b'%' && hex(text[at - 2]) && hex(text[at - 1]))
}

/// RC-4. Whether an entry stands at a place that divides no word.
fn stands(text: &[u8], entry: &[u8], at: usize) -> (is: bool)
    requires
        at <= text@.len(),
        !spec_inside_word(text@, at as int),
    ensures
        is == spec_stands(text@, entry@, at as int),
{
    let count = entry.len();
    if count == 0 || count > text.len() - at {
        return false;
    }
    let mut k = 0;
    while k < count
        invariant
            count == entry@.len(),
            at + count <= text.len(),
            k <= count,
            spec_same(text@, entry@, at as int, k as int),
        decreases count - k,
    {
        if small(text[at + k]) != small(entry[k]) {
            proof {
                lemma_same(text@, entry@, at as int, count as int);
            }
            return false;
        }
        k += 1;
    }
    !inside_word(text, at + count)
}

/// RC-5. Which entry of a list stands at `at`.
fn best(text: &[u8], list: &[Vec<u8>], at: usize) -> (found: Option<usize>)
    requires
        at <= text@.len(),
    ensures
        spec_number(found) == spec_best(text@, spec_entries(list@), at as int),
        found matches Some(k) ==> k < list@.len(),
{
    let ghost entries = spec_entries(list@);
    if inside_word(text, at) {
        proof {
            lemma_nothing_stands_in_a_word(text@, entries, Seq::empty(), at as int);
        }
        return None;
    }
    let mut found: Option<usize> = None;
    let mut k = 0;
    while k < list.len()
        invariant
            at <= text.len(),
            !spec_inside_word(text@, at as int),
            entries == spec_entries(list@),
            k <= list.len(),
            spec_number(found) == spec_best(text@, entries.take(k as int), at as int),
            found matches Some(b) ==> b < k,
        decreases list.len() - k,
    {
        proof {
            assert(entries.take(k + 1).drop_last() =~= entries.take(k as int));
        }
        let entry = list[k].as_slice();
        if stands(text, entry, at) && match found {
            Some(b) => list[b].len() < entry.len(),
            None => true,
        } {
            found = Some(k);
        }
        k += 1;
    }
    proof {
        assert(entries.take(k as int) =~= entries);
    }
    found
}

/// RC-5. Whether a name starts among the bytes from `at` up to and without `end`, and
/// ends behind them.
fn name_leaves(text: &[u8], names: &[Vec<u8>], at: usize, end: usize) -> (leaves: bool)
    requires
        at <= end <= text@.len(),
    ensures
        leaves == spec_name_leaves(text@, spec_entries(names@), at as int, end as int),
{
    let mut i = at;
    while i < end
        invariant
            at <= i <= end <= text@.len(),
            spec_name_leaves(text@, spec_entries(names@), at as int, end as int)
                == spec_name_leaves(text@, spec_entries(names@), i as int, end as int),
        decreases end - i,
    {
        let leaves = match best(text, names, i) {
            Some(k) => names[k].len() > end - i,
            None => false,
        };
        if leaves {
            return true;
        }
        i += 1;
    }
    false
}

/// RC-5. Which entry of a public list a piece at `at` takes.
fn best_public(text: &[u8], list: &[Vec<u8>], names: &[Vec<u8>], at: usize) -> (found: Option<
    usize,
>)
    requires
        at <= text@.len(),
    ensures
        spec_number(found) == spec_best_public(
            text@,
            spec_entries(list@),
            spec_entries(names@),
            at as int,
        ),
        found matches Some(k) ==> k < list@.len(),
{
    let ghost entries = spec_entries(list@);
    if inside_word(text, at) {
        proof {
            lemma_nothing_stands_in_a_word(text@, entries, spec_entries(names@), at as int);
        }
        return None;
    }
    let mut found: Option<usize> = None;
    let mut k = 0;
    while k < list.len()
        invariant
            at <= text.len(),
            !spec_inside_word(text@, at as int),
            entries == spec_entries(list@),
            k <= list.len(),
            spec_number(found) == spec_best_public(
                text@,
                entries.take(k as int),
                spec_entries(names@),
                at as int,
            ),
            found matches Some(b) ==> b < k,
        decreases list.len() - k,
    {
        proof {
            assert(entries.take(k + 1).drop_last() =~= entries.take(k as int));
        }
        let entry = list[k].as_slice();
        if stands(text, entry, at) && match found {
            Some(b) => list[b].len() < entry.len(),
            None => true,
        } && !name_leaves(text, names, at, at + entry.len()) {
            found = Some(k);
        }
        k += 1;
    }
    proof {
        assert(entries.take(k as int) =~= entries);
    }
    found
}

/// RC-6. Where a word that goes on at `at` ends.
fn word_end(text: &[u8], given: Given<'_>, at: usize) -> (end: usize)
    requires
        at <= text@.len(),
    ensures
        end == spec_word_end(text@, spec_given(given), at as int),
{
    let mut end = at;
    while end < text.len() && (ascii_word(text[end]) || text[end] >= 0x80) && best_public(
        text,
        given.fixed,
        given.names,
        end,
    ).is_none() && best(text, given.names, end).is_none()
        invariant
            end <= text@.len(),
            spec_word_end(text@, spec_given(given), at as int) == spec_word_end(
                text@,
                spec_given(given),
                end as int,
            ),
        decreases text.len() - end,
    {
        end += 1;
    }
    end
}

/// RC-7. Where a place is behind a byte, by where it was before it.
fn behind(before: Spot, byte: u8) -> (after: Spot)
    ensures
        spec_spot(after) == spec_behind(spec_spot(before), byte),
{
    let low = small(byte);
    let letter = b'a' <= low && low <= b'z';
    let space = byte == b' ' || byte == b'\t' || byte == b'\n' || byte == 0x0C || byte == b'\r';
    match before {
        Spot::Text => if byte == b'<' {
            Spot::Open
        } else {
            Spot::Text
        },
        Spot::Open => if letter {
            Spot::Tag
        } else if byte == b'<' {
            Spot::Open
        } else if byte == b'/' {
            Spot::Closing
        } else {
            Spot::Text
        },
        Spot::Closing => if letter {
            Spot::Tag
        } else if byte == b'<' {
            Spot::Open
        } else {
            Spot::Text
        },
        Spot::Tag => if byte == b'>' {
            Spot::Text
        } else if byte == b'=' {
            Spot::Equals
        } else {
            Spot::Tag
        },
        Spot::Equals => if byte == b'>' {
            Spot::Text
        } else if space {
            Spot::Equals
        } else if byte == b'"' || byte == b'\'' {
            Spot::Quoted { mark: byte }
        } else {
            Spot::Bare
        },
        Spot::Quoted { mark } => if byte == mark {
            Spot::Tag
        } else {
            before
        },
        Spot::Bare => if byte == b'>' {
            Spot::Text
        } else if space {
            Spot::Tag
        } else {
            Spot::Bare
        },
    }
}

/// RC-7. Whether the name of a tag or an attribute may stand at a place.
fn may_be_a_name(spot: Spot) -> (may: bool)
    ensures
        may <==> spec_spot(spot) == Place::Open || spec_spot(spot) == Place::Closing || spec_spot(
            spot,
        ) == Place::Tag,
{
    matches!(spot, Spot::Open | Spot::Closing | Spot::Tag)
}

/// RC-7. Whether a place is in text.
fn is_text(spot: Spot) -> (is: bool)
    ensures
        is <==> spec_spot(spot) == Place::Text,
{
    matches!(spot, Spot::Text)
}

/// RC-7. Where the place `to` is, from where the place `from` before it is.
fn follow(text: &[u8], spot: Spot, from: usize, to: usize) -> (there: Spot)
    requires
        from <= to <= text@.len(),
        spec_spot(spot) == spec_place(text@, from as int),
    ensures
        spec_spot(there) == spec_place(text@, to as int),
{
    let mut there = spot;
    let mut at = from;
    while at < to
        invariant
            at <= to <= text@.len(),
            spec_spot(there) == spec_place(text@, at as int),
        decreases to - at,
    {
        there = behind(there, text[at]);
        at += 1;
    }
    there
}

/// RC-5 to RC-7. The piece that starts at `at`. `spot` says where that is in HTML, and
/// nothing in a plain text.
fn piece(text: &[u8], html: bool, given: Given<'_>, at: usize, spot: Spot) -> (found: Piece)
    requires
        at < text@.len(),
        html ==> spec_spot(spot) == spec_place(text@, at as int),
    ensures
        found.start == at,
        (found.end as int, found.what) == spec_piece(text@, html, spec_given(given), at as int),
{
    proof {
        let cut = Cut {
            text: text@,
            html,
            fixed: given.fixed@,
            names: given.names@,
            markup: given.markup@,
        };
        assert(cut.names.len() == given.names.len());
        assert(cut.text.len() == text.len());
        lemma_a_piece(cut, at as int);
    }
    if let Some(k) = best_public(text, given.fixed, given.names, at) {
        return Piece { start: at, end: at + given.fixed[k].len(), what: What::Fixed };
    }
    let markup = if html && may_be_a_name(spot) {
        best_public(text, given.markup, given.names, at)
    } else {
        None
    };
    if let Some(k) = markup {
        return Piece { start: at, end: at + given.markup[k].len(), what: What::Markup };
    }
    if let Some(k) = best(text, given.names, at) {
        return Piece { start: at, end: at + given.names[k].len(), what: What::Name { index: k } };
    }
    if !ascii_word(text[at]) && text[at] < 0x80 {
        return Piece { start: at, end: at + 1, what: What::Shape };
    }
    let in_tag = html && !is_text(behind(spot, text[at]));
    Piece {
        start: at,
        end: word_end(text, given, at + 1),
        what: if in_tag {
            What::InTag
        } else {
            What::Word
        },
    }
}

/// Cuts a text into pieces. `fixed` are texts that stay wherever they stand,
/// `names` the names to hide, and `markup` the names of tags and attributes that
/// stay in HTML. All three are compared without the case of ASCII letters, and an
/// empty entry counts as none.
///
/// - RC-3: the pieces stand in the text's order, none is empty, and together they
///   are the whole text. The text is cut from the left.
/// - RC-4: a `Fixed`, `Name` or `Markup` piece equals an entry of its list, and
///   divides no ASCII word: no ASCII letter, digit or `_` stands on both sides of
///   an edge. A percent escape before the edge, as in a link's `%3Aone.example`,
///   counts as no part of a word.
/// - RC-5: an entry of `fixed` or `markup` does not count where a name starts in it
///   and ends behind it. Of what is left a fixed text is taken first, then `markup`
///   where it may stand, then a name, then anything else; of several of one list the
///   longest, and the first among equals. So wherever a name stands, it is hidden, or
///   a public text holds all of it, or a name that starts before takes its first byte.
/// - RC-6: a word goes on over ASCII letters, digits, `_` and everything outside
///   ASCII, up to where a fixed text that counts, or a name, stands. Any other byte is
///   a `Shape`.
/// - RC-7: `Markup` stands in HTML alone, and there only where the name of a tag
///   may stand, behind `<` or `</`, or that of an attribute, in a tag and outside
///   its values. Any other word in a tag is `InTag`, and any elsewhere a `Word`.
/// - RC-8: without the real text, whatever stays ([`stays`]) is a byte that belongs
///   to no word, or an entry of `fixed` or of `markup`.
/// - RC-9: if the text and the entries are UTF-8, no piece cuts a character.
/// - RC-10: the function has no precondition and never panics.
pub fn pieces(
    text: &[u8],
    html: bool,
    fixed: &[Vec<u8>],
    names: &[Vec<u8>],
    markup: &[Vec<u8>],
) -> (found: Vec<Piece>)
    ensures
        spec_found(found@) == spec_pieces(
            text@,
            html,
            Lists {
                fixed: spec_entries(fixed@),
                names: spec_entries(names@),
                markup: spec_entries(markup@),
            },
        ),
        // What follows is said of the answer itself, and does not name the cut.
        // RC-3. In order, none empty, and together the whole text.
        text@.len() == 0 <==> found@.len() == 0,
        found@.len() > 0 ==> found@[0].start == 0 && found@.last().end == text@.len(),
        forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).start < found@[k].end <= text@.len(),
        forall|j: int, k: int|
            0 <= j < found@.len() && k == j + 1 && k < found@.len() ==> (#[trigger] found@[j]).end
                == (#[trigger] found@[k]).start,
        // RC-4, RC-7. What each piece is.
        forall|k: int|
            0 <= k < found@.len() ==> match (#[trigger] found@[k]).what {
                What::Shape => found@[k].end == found@[k].start + 1 && !spec_word_byte(
                    text@[found@[k].start as int],
                ),
                What::Fixed => spec_one_of(
                    text@,
                    fixed@,
                    found@[k].start as int,
                    found@[k].end as int,
                ) && !spec_crossed(text@, names@, found@[k].start as int, found@[k].end as int),
                What::Name { index } => index < names@.len() && spec_occurs(
                    text@,
                    names@[index as int]@,
                    found@[k].start as int,
                    found@[k].end as int,
                ),
                What::Markup => html && spec_one_of(
                    text@,
                    markup@,
                    found@[k].start as int,
                    found@[k].end as int,
                ) && !spec_crossed(text@, names@, found@[k].start as int, found@[k].end as int),
                What::Word => true,
                What::InTag => html,
            },
        // RC-5. No name is missed: it is hidden, or a public text holds all of it, or a
        // name that starts before takes its first byte. And no fixed text is missed that
        // no name crosses.
        forall|j: int, from: int, to: int|
            0 <= j < fixed@.len() && #[trigger] spec_occurs(text@, fixed@[j]@, from, to)
                && !spec_crossed(text@, names@, from, to) ==> spec_caught(found@, from),
        forall|j: int, from: int, to: int|
            0 <= j < names@.len() && #[trigger] spec_occurs(text@, names@[j]@, from, to)
                ==> spec_covered(found@, from, to),
        // RC-5. Of several that start with a piece, the piece is the fixed one, then
        // the longest, then the first.
        forall|k: int, j: int, to: int|
            0 <= k < found@.len() && 0 <= j < fixed@.len() && #[trigger] spec_occurs(
                text@,
                fixed@[j]@,
                (#[trigger] found@[k]).start as int,
                to,
            ) && !spec_crossed(text@, names@, found@[k].start as int, to) ==> found@[k].what
                == What::Fixed && to <= found@[k].end,
        forall|k: int, j: int, to: int|
            0 <= k < found@.len() && 0 <= j < names@.len() && #[trigger] spec_occurs(
                text@,
                names@[j]@,
                (#[trigger] found@[k]).start as int,
                to,
            ) ==> match found@[k].what {
                What::Fixed | What::Markup => to <= found@[k].end,
                What::Name { index } => to < found@[k].end || to == found@[k].end && index <= j,
                _ => false,
            },
        forall|k: int, j: int, to: int|
            0 <= k < found@.len() && 0 <= j < markup@.len() && (#[trigger] found@[k]).what
                == What::Markup && #[trigger] spec_occurs(
                text@,
                markup@[j]@,
                found@[k].start as int,
                to,
            ) && !spec_crossed(text@, names@, found@[k].start as int, to) ==> to <= found@[k].end,
        // RC-6. A word holds bytes of words alone, and ends only where it has to.
        forall|k: int, at: int|
            0 <= k < found@.len() && ((#[trigger] found@[k]).what == What::Word || found@[k].what
                == What::InTag) && found@[k].start <= at < found@[k].end ==> spec_word_byte(
                #[trigger] text@[at],
            ),
        forall|k: int|
            0 <= k < found@.len() && ((#[trigger] found@[k]).what == What::Word || found@[k].what
                == What::InTag) && found@[k].end < text@.len() && spec_word_byte(
                text@[found@[k].end as int],
            ) ==> spec_fixed_starts(text@, fixed@, names@, found@[k].end as int)
                || spec_name_starts(text@, names@, found@[k].end as int),
        // RC-7. Before the name of a tag or an attribute, and before any other word in a
        // tag, stands the start of a tag. Right before such a name stands neither the end
        // of a tag nor an `=`.
        forall|k: int|
            0 <= k < found@.len() && ((#[trigger] found@[k]).what == What::Markup || found@[k].what
                == What::InTag) ==> spec_behind_a_tag_start(text@, found@[k].start as int),
        forall|k: int|
            0 <= k < found@.len() && (#[trigger] found@[k]).what == What::Markup
                ==> text@[found@[k].start - 1] != b'>' && text@[found@[k].start - 1] != b'=',
        // RC-7. In HTML, a word that the real text shows stands in no tag: between the
        // last start of one and the word, the tag has ended.
        forall|k: int|
            0 <= k < found@.len() && html && (#[trigger] found@[k]).what == What::Word
                ==> !spec_no_end_of_a_tag(text@, found@[k].start as int),
        // RC-8. What is copied without the real text.
        forall|k: int, treat: Treat|
            0 <= k < found@.len() && #[trigger] spec_stays(found@[k].what, treat, false) ==> {
                ||| found@[k].end == found@[k].start + 1 && !spec_word_byte(
                    text@[found@[k].start as int],
                )
                ||| spec_one_of(text@, fixed@, found@[k].start as int, found@[k].end as int)
                ||| html && spec_one_of(
                    text@,
                    markup@,
                    found@[k].start as int,
                    found@[k].end as int,
                )
            },
        // RC-9. No character is cut.
        valid_utf8(text@) && spec_all_utf8(fixed@) && spec_all_utf8(names@) && spec_all_utf8(
            markup@,
        ) ==> forall|k: int|
            0 <= k < found@.len() ==> is_char_boundary(text@, (#[trigger] found@[k]).start as int)
                && is_char_boundary(text@, found@[k].end as int),
{
    hide(spec_occurs);
    hide(spec_pieces_from);
    hide(spec_piece);
    hide(spec_place);
    hide(spec_is);
    hide(spec_stays);
    hide(valid_utf8);
    hide(is_char_boundary);
    let given = Given { fixed, names, markup };
    let ghost lists = spec_given(given);
    let ghost cut = Cut { text: text@, html, fixed: fixed@, names: names@, markup: markup@ };
    let mut found: Vec<Piece> = Vec::new();
    let mut at = 0;
    let mut spot = Spot::Text;
    proof {
        reveal(spec_place);
    }
    while at < text.len()
        invariant
            at <= text@.len(),
            lists == spec_given(given),
            lists == spec_lists(cut),
            cut.text == text@,
            cut.html == html,
            cut.names.len() == names.len(),
            html ==> spec_spot(spot) == spec_place(text@, at as int),
            spec_pieces(text@, html, lists) =~= spec_found(found@) + spec_pieces_from(
                text@,
                html,
                lists,
                at as int,
            ),
        decreases text.len() - at,
    {
        let next = piece(text, html, given, at, spot);
        proof {
            lemma_a_piece(cut, at as int);
            lemma_pieces_step(cut, at as int);
        }
        if html {
            spot = follow(text, spot, at, next.end);
        }
        found.push(next);
        at = next.end;
    }
    proof {
        lemma_pieces_step(cut, at as int);
        lemma_whole(cut, found@);
        lemma_kinds(cut, found@);
        lemma_entries(cut, found@);
        lemma_words(cut, found@);
        lemma_no_fixed_missed(cut, found@);
        lemma_no_name_missed(cut, found@);
        lemma_tags(cut, found@);
        lemma_words_outside_tags(cut, found@);
        if valid_utf8(text@) && spec_all_utf8(fixed@) && spec_all_utf8(names@) && spec_all_utf8(
            markup@,
        ) {
            lemma_characters(cut, found@, found@.len() as int);
        }
    }
    found
}

/// Whether a piece is copied as it is. If not, a stand-in is written for it: the
/// name's, or the word's. `treat` is how the text's field is treated, and for an
/// ID that is a key it is [`Treat::Other`].
///
/// - RC-8: a name never stays, and no word in a tag. Any other word stays only with
///   the real text, and only in `Text` and `Html`. Every other piece stays.
/// - RC-10: the function has no precondition and never panics.
pub fn stays(what: What, treat: Treat, real_text: bool) -> (kept: bool)
    ensures
        kept == spec_stays(what, treat, real_text),
        // A second time, in cases.
        what is Name || what is InTag ==> !kept,
        what is Shape || what is Fixed || what is Markup ==> kept,
        what is Word && !real_text ==> !kept,
        what is Word && real_text ==> (kept <==> treat is Text || treat is Html),
{
    match what {
        What::Shape | What::Fixed | What::Markup => true,
        What::Name { .. } | What::InTag => false,
        What::Word => real_text && matches!(treat, Treat::Text | Treat::Html),
    }
}

/// Whether the real text stays, which is then the `real_text` of [`stays`]. `asked`
/// says whether the user asked for it, and `all_listed` whether every name to hide
/// that was found is on the list that [`pieces`] gets.
///
/// - RC-12: it stays if both are so, and else not.
/// - RC-10: the function has no precondition and never panics.
pub fn text_stays(asked: bool, all_listed: bool) -> (kept: bool)
    ensures
        kept == spec_text_stays(asked, all_listed),
        // A second time, in cases.
        !asked ==> !kept,
        !all_listed ==> !kept,
        asked && all_listed ==> kept,
{
    asked && all_listed
}

/// 366 days in milliseconds, as `spec_farthest` has them.
const FARTHEST: u64 = 366 * 24 * 60 * 60 * 1000;

/// Tells a time from the event's own, `base`, both in milliseconds.
///
/// - RC-11: `Same` if less than a second lies between them; else the whole seconds
///   between them, rounded towards zero, and whether it is before or after; and only
///   that it is long before or long after if they are more than 366 days apart, by
///   as little as a millisecond.
/// - RC-10: the function has no precondition and never panics.
pub fn distance(base: u64, time: u64) -> (told: Distance)
    ensures
        told == spec_distance(base as int, time as int),
        // A second time, by the answer and without a division.
        told is Same <==> -1000 < time - base < 1000,
        told is After <==> 1000 <= time - base <= 31_622_400_000,
        told is Before <==> 1000 <= base - time <= 31_622_400_000,
        told is LongAfter <==> time - base > 31_622_400_000,
        told is LongBefore <==> base - time > 31_622_400_000,
        told matches Distance::After { seconds } ==> 1 <= seconds <= 31_622_400 && seconds * 1000
            <= time - base < seconds * 1000 + 1000,
        told matches Distance::Before { seconds } ==> 1 <= seconds <= 31_622_400 && seconds * 1000
            <= base - time < seconds * 1000 + 1000,
{
    let earlier = time < base;
    let apart = if earlier {
        base - time
    } else {
        time - base
    };
    let seconds = apart / 1000;
    if seconds == 0 {
        Distance::Same
    } else if apart > FARTHEST {
        if earlier {
            Distance::LongBefore
        } else {
            Distance::LongAfter
        }
    } else if earlier {
        Distance::Before { seconds }
    } else {
        Distance::After { seconds }
    }
}

/// What a text is cut with, for the lemmas about [`pieces`].
pub ghost struct Cut {
    /// The text.
    pub text: Seq<u8>,
    /// Whether it is HTML.
    pub html: bool,
    /// Texts that stay.
    pub fixed: Seq<Vec<u8>>,
    /// Names to hide.
    pub names: Seq<Vec<u8>>,
    /// Names of tags and attributes that stay.
    pub markup: Seq<Vec<u8>>,
}

/// The lists of a cut.
spec fn spec_lists(cut: Cut) -> Lists {
    Lists {
        fixed: spec_entries(cut.fixed),
        names: spec_entries(cut.names),
        markup: spec_entries(cut.markup),
    }
}

/// RC-6. Whether neither a name nor a fixed text that counts starts at `at`.
spec fn spec_free(cut: Cut, at: int) -> bool {
    !spec_name_starts(cut.text, cut.names, at) && !spec_fixed_starts(
        cut.text,
        cut.fixed,
        cut.names,
        at,
    )
}

/// RC-4 to RC-7. What a piece is, said through [`spec_occurs`] and without the rule.
spec fn spec_is(cut: Cut, start: int, end: int, what: What) -> bool {
    match what {
        What::Shape => end == start + 1 && !spec_word_byte(cut.text[start]) && spec_free(
            cut,
            start,
        ),
        What::Fixed => spec_one_of(cut.text, cut.fixed, start, end) && !spec_crossed(
            cut.text,
            cut.names,
            start,
            end,
        ) && spec_longest(cut, cut.fixed, start, end),
        What::Markup => {
            &&& cut.html
            &&& spec_name_place(cut.text, start)
            &&& spec_one_of(cut.text, cut.markup, start, end)
            &&& !spec_crossed(cut.text, cut.names, start, end)
            &&& !spec_fixed_starts(cut.text, cut.fixed, cut.names, start)
            &&& spec_longest(cut, cut.markup, start, end)
        },
        What::Name { index } => {
            &&& index < cut.names.len()
            &&& spec_occurs(cut.text, cut.names[index as int]@, start, end)
            &&& !spec_fixed_starts(cut.text, cut.fixed, cut.names, start)
            &&& forall|j: int, to: int|
                0 <= j < cut.names.len() && #[trigger] spec_occurs(
                    cut.text,
                    cut.names[j]@,
                    start,
                    to,
                ) ==> to < end || to == end && index <= j
        },
        What::Word | What::InTag => {
            &&& what == What::InTag <==> cut.html && spec_in_tag(cut.text, start)
            &&& forall|at: int|
                start <= at < end ==> spec_word_byte(#[trigger] cut.text[at]) && spec_free(cut, at)
            &&& end < cut.text.len() && spec_word_byte(cut.text[end]) ==> !spec_free(cut, end)
        },
    }
}

/// RC-5. Whether no entry of a public list that counts goes on behind `end`.
spec fn spec_longest(cut: Cut, list: Seq<Vec<u8>>, start: int, end: int) -> bool {
    forall|j: int, to: int|
        0 <= j < list.len() && #[trigger] spec_occurs(cut.text, list[j]@, start, to)
            && !spec_crossed(cut.text, cut.names, start, to) ==> to <= end
}

/// RC-3 to RC-7. What is known of the pieces by themselves: each is what [`spec_is`]
/// says, and they are the whole text.
spec fn spec_whole(cut: Cut, found: Seq<Piece>) -> bool {
    &&& found.len() == 0 <==> cut.text.len() == 0
    &&& found.len() > 0 ==> found[0].start == 0 && found.last().end == cut.text.len()
    &&& forall|k: int|
        0 <= k < found.len() ==> (#[trigger] found[k]).start < found[k].end <= cut.text.len()
            && spec_is(cut, found[k].start as int, found[k].end as int, found[k].what)
    &&& forall|j: int, k: int|
        0 <= j < found.len() && k == j + 1 && k < found.len() ==> (#[trigger] found[j]).end == (
        #[trigger] found[k]).start
}

/// RC-4. An entry whose first bytes stand at `at` has the same ones there, one by one.
proof fn lemma_same(text: Seq<u8>, entry: Seq<u8>, at: int, count: int)
    ensures
        spec_same(text, entry, at, count) <==> forall|i: int|
            0 <= i < count ==> spec_small(#[trigger] text[at + i]) == spec_small(entry[i]),
    decreases count,
{
    if count > 0 {
        lemma_same(text, entry, at, count - 1);
    }
}

/// RC-4. An entry stands exactly where it occurs.
proof fn lemma_stands(text: Seq<u8>, entry: Seq<u8>, from: int, to: int)
    ensures
        spec_occurs(text, entry, from, to) <==> to == from + entry.len() && spec_stands(
            text,
            entry,
            from,
        ),
{
    lemma_same(text, entry, from, entry.len() as int);
    if 0 <= from && to == from + entry.len() && to <= text.len() {
        if spec_same(text, entry, from, entry.len() as int) {
            assert forall|at: int| from <= at < to implies spec_alike(
                #[trigger] text[at],
                entry[at - from],
            ) by {
                assert(text[from + (at - from)] == text[at]);
            }
        }
    }
}

/// RC-4. No entry of any list stands where a cut would divide a word.
proof fn lemma_nothing_stands_in_a_word(
    text: Seq<u8>,
    list: Seq<Seq<u8>>,
    names: Seq<Seq<u8>>,
    at: int,
)
    requires
        spec_inside_word(text, at),
    ensures
        spec_best(text, list, at) is None,
        spec_best_public(text, list, names, at) is None,
    decreases list.len(),
{
    if list.len() > 0 {
        lemma_nothing_stands_in_a_word(text, list.drop_last(), names, at);
    }
}

/// RC-5. The entry that is taken stands there, and is the longest and the first.
proof fn lemma_best(text: Seq<u8>, list: Seq<Seq<u8>>, at: int)
    ensures
        match spec_best(text, list, at) {
            None => forall|j: int|
                0 <= j < list.len() ==> !spec_stands(text, #[trigger] list[j], at),
            Some(k) => {
                &&& 0 <= k < list.len()
                &&& spec_stands(text, list[k], at)
                &&& forall|j: int|
                    0 <= j < list.len() && spec_stands(text, #[trigger] list[j], at)
                        ==> list[j].len() < list[k].len() || list[j].len() == list[k].len() && k
                        <= j
            },
        },
    decreases list.len(),
{
    if list.len() > 0 {
        let less = list.drop_last();
        lemma_best(text, less, at);
        assert forall|j: int| 0 <= j < list.len() - 1 implies #[trigger] list[j] == less[j] by {}
    }
}

/// RC-5. The same for a public list, of the entries that no name leaves.
proof fn lemma_best_public(text: Seq<u8>, list: Seq<Seq<u8>>, names: Seq<Seq<u8>>, at: int)
    ensures
        match spec_best_public(text, list, names, at) {
            None => forall|j: int|
                0 <= j < list.len() && spec_stands(text, #[trigger] list[j], at)
                    ==> spec_name_leaves(text, names, at, at + list[j].len()),
            Some(k) => {
                &&& 0 <= k < list.len()
                &&& spec_stands(text, list[k], at)
                &&& !spec_name_leaves(text, names, at, at + list[k].len())
                &&& forall|j: int|
                    0 <= j < list.len() && spec_stands(text, #[trigger] list[j], at)
                        && !spec_name_leaves(text, names, at, at + list[j].len()) ==> list[j].len()
                        <= list[k].len()
            },
        },
    decreases list.len(),
{
    if list.len() > 0 {
        let less = list.drop_last();
        lemma_best_public(text, less, names, at);
        assert forall|j: int| 0 <= j < list.len() - 1 implies #[trigger] list[j] == less[j] by {}
    }
}

/// RC-5. A name leaves a stretch exactly if one crosses it.
proof fn lemma_crossed(text: Seq<u8>, names: Seq<Vec<u8>>, at: int, end: int)
    ensures
        spec_crossed(text, names, at, end) <==> spec_name_leaves(
            text,
            spec_entries(names),
            at,
            end,
        ),
    decreases end - at,
{
    if at < end {
        let entries = spec_entries(names);
        lemma_crossed(text, names, at + 1, end);
        lemma_best(text, entries, at);
        if let Some(k) = spec_best(text, entries, at) {
            lemma_stands(text, names[k]@, at, at + names[k]@.len());
        }
        if spec_crossed(text, names, at, end) {
            let (j, start, to) = choose|j: int, start: int, to: int|
                0 <= j < names.len() && at <= start < end < to && #[trigger] spec_occurs(
                    text,
                    names[j]@,
                    start,
                    to,
                );
            lemma_stands(text, names[j]@, start, to);
            if start == at {
                assert(entries[j] == names[j]@);
            }
        }
        if spec_crossed(text, names, at + 1, end) {
            let (j, start, to) = choose|j: int, start: int, to: int|
                0 <= j < names.len() && at + 1 <= start < end < to && #[trigger] spec_occurs(
                    text,
                    names[j]@,
                    start,
                    to,
                );
        }
    }
}

/// RC-5. Which name the rule takes at `at`, said through [`spec_occurs`].
proof fn lemma_a_name(cut: Cut, at: int)
    ensures
        match spec_best(cut.text, spec_entries(cut.names), at) {
            None => !spec_name_starts(cut.text, cut.names, at),
            Some(k) => {
                &&& 0 <= k < cut.names.len()
                &&& spec_name_starts(cut.text, cut.names, at)
                &&& spec_occurs(cut.text, cut.names[k]@, at, at + cut.names[k]@.len())
                &&& forall|j: int, to: int|
                    0 <= j < cut.names.len() && #[trigger] spec_occurs(
                        cut.text,
                        cut.names[j]@,
                        at,
                        to,
                    ) ==> to < at + cut.names[k]@.len() || to == at + cut.names[k]@.len() && k <= j
            },
        },
{
    let entries = spec_entries(cut.names);
    lemma_best(cut.text, entries, at);
    assert forall|j: int, to: int|
        0 <= j < cut.names.len() && #[trigger] spec_occurs(
            cut.text,
            cut.names[j]@,
            at,
            to,
        ) implies to == at + entries[j].len() && spec_stands(cut.text, entries[j], at) by {
        lemma_stands(cut.text, cut.names[j]@, at, to);
    }
    if let Some(k) = spec_best(cut.text, entries, at) {
        lemma_stands(cut.text, cut.names[k]@, at, at + cut.names[k]@.len());
        assert(spec_one_of(cut.text, cut.names, at, at + cut.names[k]@.len()));
    }
}

/// RC-5. Which public text the rule takes at `at`, said through [`spec_occurs`].
proof fn lemma_a_public_text(cut: Cut, list: Seq<Vec<u8>>, at: int)
    ensures
        match spec_best_public(cut.text, spec_entries(list), spec_entries(cut.names), at) {
            None => !spec_fixed_starts(cut.text, list, cut.names, at),
            Some(k) => {
                &&& 0 <= k < list.len()
                &&& spec_fixed_starts(cut.text, list, cut.names, at)
                &&& at < at + list[k]@.len() <= cut.text.len()
                &&& spec_one_of(cut.text, list, at, at + list[k]@.len())
                &&& !spec_crossed(cut.text, cut.names, at, at + list[k]@.len())
                &&& spec_longest(cut, list, at, at + list[k]@.len())
            },
        },
{
    let entries = spec_entries(list);
    let names = spec_entries(cut.names);
    lemma_best_public(cut.text, entries, names, at);
    assert forall|j: int, to: int|
        0 <= j < list.len() && #[trigger] spec_occurs(cut.text, list[j]@, at, to) implies to == at
        + entries[j].len() && spec_stands(cut.text, entries[j], at) && (spec_crossed(
        cut.text,
        cut.names,
        at,
        to,
    ) <==> spec_name_leaves(cut.text, names, at, to)) by {
        lemma_stands(cut.text, list[j]@, at, to);
        lemma_crossed(cut.text, cut.names, at, to);
    }
    if let Some(k) = spec_best_public(cut.text, entries, names, at) {
        let to = at + list[k]@.len();
        lemma_stands(cut.text, list[k]@, at, to);
        assert(spec_one_of(cut.text, list, at, to));
    }
}

/// RC-6. A word holds bytes of words, and nothing starts behind its first one.
proof fn lemma_word_end(cut: Cut, at: int)
    requires
        0 <= at <= cut.text.len(),
    ensures
        ({
            let end = spec_word_end(cut.text, spec_lists(cut), at);
            &&& at <= end <= cut.text.len()
            &&& forall|i: int|
                at <= i < end ==> spec_word_byte(#[trigger] cut.text[i]) && spec_free(cut, i)
            &&& end < cut.text.len() && spec_word_byte(cut.text[end]) ==> !spec_free(cut, end)
        }),
    decreases cut.text.len() - at,
{
    lemma_a_name(cut, at);
    lemma_a_public_text(cut, cut.fixed, at);
    if at < cut.text.len() && spec_word_byte(cut.text[at]) && spec_free(cut, at) {
        lemma_word_end(cut, at + 1);
    }
}

/// RC-3 to RC-7. The rule's piece at `at` ends behind it and in the text, and is what
/// the clauses of [`pieces`] say.
proof fn lemma_a_piece(cut: Cut, at: int)
    requires
        0 <= at < cut.text.len(),
        cut.names.len() <= usize::MAX,
    ensures
        ({
            let (end, what) = spec_piece(cut.text, cut.html, spec_lists(cut), at);
            at < end <= cut.text.len() && spec_is(cut, at, end, what)
        }),
{
    hide(spec_occurs);
    hide(spec_one_of);
    hide(spec_crossed);
    hide(spec_longest);
    hide(spec_name_starts);
    hide(spec_fixed_starts);
    hide(spec_best);
    hide(spec_best_public);
    hide(spec_word_end);
    hide(spec_word_byte);
    hide(spec_name_place);
    hide(spec_in_tag);
    let (end, what) = spec_piece(cut.text, cut.html, spec_lists(cut), at);
    lemma_a_public_text(cut, cut.fixed, at);
    lemma_a_public_text(cut, cut.markup, at);
    lemma_a_name(cut, at);
    match what {
        What::Name { index } => {
            lemma_stands(cut.text, cut.names[index as int]@, at, end);
            assert(at < end <= cut.text.len()) by {
                reveal(spec_occurs);
            }
        },
        What::Word | What::InTag => {
            lemma_word_end(cut, at);
            assert(spec_word_end(cut.text, spec_lists(cut), at) == end) by {
                reveal(spec_word_end);
            }
        },
        _ => {},
    }
    assert(spec_is(cut, at, end, what));
}

/// RC-3. The pieces from `at` on are the one there and those from its end on.
proof fn lemma_pieces_step(cut: Cut, at: int)
    requires
        0 <= at <= cut.text.len(),
        cut.names.len() <= usize::MAX,
    ensures
        ({
            let (end, what) = spec_piece(cut.text, cut.html, spec_lists(cut), at);
            let from = spec_pieces_from(cut.text, cut.html, spec_lists(cut), at);
            &&& at == cut.text.len() ==> from == Seq::<(int, int, What)>::empty()
            &&& at < cut.text.len() ==> from == seq![(at, end, what)] + spec_pieces_from(
                cut.text,
                cut.html,
                spec_lists(cut),
                end,
            )
        }),
{
    hide(spec_piece);
    if at < cut.text.len() {
        lemma_a_piece(cut, at);
    }
}

/// RC-3. The rule's pieces from `at` on, by themselves.
proof fn lemma_cut_from(cut: Cut, at: int)
    requires
        0 <= at <= cut.text.len(),
        cut.names.len() <= usize::MAX,
    ensures
        ({
            let from = spec_pieces_from(cut.text, cut.html, spec_lists(cut), at);
            &&& from.len() == 0 <==> at == cut.text.len()
            &&& from.len() > 0 ==> from[0].0 == at && from.last().1 == cut.text.len()
            &&& forall|k: int|
                0 <= k < from.len() ==> 0 <= (#[trigger] from[k]).0 < from[k].1 <= cut.text.len()
                    && spec_is(cut, from[k].0, from[k].1, from[k].2)
            &&& forall|j: int, k: int|
                0 <= j < from.len() && k == j + 1 && k < from.len() ==> (#[trigger] from[j]).1 == (
                #[trigger] from[k]).0
        }),
    decreases cut.text.len() - at,
{
    hide(spec_piece);
    hide(spec_is);
    hide(spec_pieces_from);
    lemma_pieces_step(cut, at);
    if at < cut.text.len() {
        lemma_a_piece(cut, at);
        let (end, what) = spec_piece(cut.text, cut.html, spec_lists(cut), at);
        lemma_cut_from(cut, end);
    }
}

/// RC-3. The rule's pieces are the whole text, and each is what it should be.
proof fn lemma_whole(cut: Cut, found: Seq<Piece>)
    requires
        cut.names.len() <= usize::MAX,
        spec_found(found) == spec_pieces(cut.text, cut.html, spec_lists(cut)),
    ensures
        spec_whole(cut, found),
{
    hide(spec_is);
    hide(spec_pieces_from);
    lemma_cut_from(cut, 0);
    let from = spec_found(found);
    assert forall|k: int| 0 <= k < found.len() implies #[trigger] found[k] == found[k] && from[k]
        == (found[k].start as int, found[k].end as int, found[k].what) by {}
}

/// RC-3. Every byte lies in a piece.
proof fn lemma_piece_at(cut: Cut, found: Seq<Piece>, at: int) -> (k: int)
    requires
        spec_whole(cut, found),
        0 <= at < cut.text.len(),
    ensures
        0 <= k < found.len(),
        found[k].start <= at < found[k].end,
    decreases found.len(),
{
    hide(spec_is);
    lemma_piece_among(cut, found, at, found.len() as int)
}

/// RC-3. The same among the first pieces, up to the end of the last of them.
proof fn lemma_piece_among(cut: Cut, found: Seq<Piece>, at: int, count: int) -> (k: int)
    requires
        spec_whole(cut, found),
        0 < count <= found.len(),
        0 <= at < found[count - 1].end,
    ensures
        0 <= k < found.len(),
        found[k].start <= at < found[k].end,
    decreases count,
{
    hide(spec_is);
    if found[count - 1].start <= at {
        count - 1
    } else {
        lemma_piece_among(cut, found, at, count - 1)
    }
}

/// RC-4, RC-7, RC-8. What each piece is, and what is copied without the real text.
proof fn lemma_kinds(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|k: int|
            0 <= k < found.len() ==> match (#[trigger] found[k]).what {
                What::Shape => found[k].end == found[k].start + 1 && !spec_word_byte(
                    cut.text[found[k].start as int],
                ),
                What::Fixed => spec_one_of(
                    cut.text,
                    cut.fixed,
                    found[k].start as int,
                    found[k].end as int,
                ) && !spec_crossed(cut.text, cut.names, found[k].start as int, found[k].end as int),
                What::Name { index } => index < cut.names.len() && spec_occurs(
                    cut.text,
                    cut.names[index as int]@,
                    found[k].start as int,
                    found[k].end as int,
                ),
                What::Markup => cut.html && spec_one_of(
                    cut.text,
                    cut.markup,
                    found[k].start as int,
                    found[k].end as int,
                ) && !spec_crossed(cut.text, cut.names, found[k].start as int, found[k].end as int),
                What::Word => true,
                What::InTag => cut.html,
            },
        forall|k: int, treat: Treat|
            0 <= k < found.len() && #[trigger] spec_stays(found[k].what, treat, false) ==> {
                ||| found[k].end == found[k].start + 1 && !spec_word_byte(
                    cut.text[found[k].start as int],
                )
                ||| spec_one_of(cut.text, cut.fixed, found[k].start as int, found[k].end as int)
                ||| cut.html && spec_one_of(
                    cut.text,
                    cut.markup,
                    found[k].start as int,
                    found[k].end as int,
                )
            },
{
    hide(spec_occurs);
}

/// RC-5. The entry that a piece takes, of those that start with it.
proof fn lemma_entries(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|k: int, j: int, to: int|
            0 <= k < found.len() && 0 <= j < cut.fixed.len() && #[trigger] spec_occurs(
                cut.text,
                cut.fixed[j]@,
                (#[trigger] found[k]).start as int,
                to,
            ) && !spec_crossed(cut.text, cut.names, found[k].start as int, to) ==> found[k].what
                == What::Fixed && to <= found[k].end,
        forall|k: int, j: int, to: int|
            0 <= k < found.len() && 0 <= j < cut.names.len() && #[trigger] spec_occurs(
                cut.text,
                cut.names[j]@,
                (#[trigger] found[k]).start as int,
                to,
            ) ==> match found[k].what {
                What::Fixed | What::Markup => to <= found[k].end,
                What::Name { index } => to < found[k].end || to == found[k].end && index <= j,
                _ => false,
            },
        forall|k: int, j: int, to: int|
            0 <= k < found.len() && 0 <= j < cut.markup.len() && (#[trigger] found[k]).what
                == What::Markup && #[trigger] spec_occurs(
                cut.text,
                cut.markup[j]@,
                found[k].start as int,
                to,
            ) && !spec_crossed(cut.text, cut.names, found[k].start as int, to) ==> to
                <= found[k].end,
{
    hide(spec_occurs);
    assert forall|k: int, j: int, to: int|
        0 <= k < found.len() && 0 <= j < cut.fixed.len() && #[trigger] spec_occurs(
            cut.text,
            cut.fixed[j]@,
            (#[trigger] found[k]).start as int,
            to,
        ) && !spec_crossed(cut.text, cut.names, found[k].start as int, to) implies found[k].what
        == What::Fixed && to <= found[k].end by {
        assert(spec_one_of(cut.text, cut.fixed, found[k].start as int, to));
        if found[k].what == What::Word || found[k].what == What::InTag {
            assert(spec_word_byte(cut.text[found[k].start as int]));
        }
    }
    assert forall|k: int, j: int, to: int|
        0 <= k < found.len() && 0 <= j < cut.names.len() && #[trigger] spec_occurs(
            cut.text,
            cut.names[j]@,
            (#[trigger] found[k]).start as int,
            to,
        ) implies match found[k].what {
        What::Fixed | What::Markup => to <= found[k].end,
        What::Name { index } => to < found[k].end || to == found[k].end && index <= j,
        _ => false,
    } by {
        assert(spec_one_of(cut.text, cut.names, found[k].start as int, to));
        if found[k].what == What::Word || found[k].what == What::InTag {
            assert(spec_word_byte(cut.text[found[k].start as int]));
        }
    }
}

/// RC-6. What a word holds, and where it ends.
proof fn lemma_words(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|k: int, at: int|
            0 <= k < found.len() && ((#[trigger] found[k]).what == What::Word || found[k].what
                == What::InTag) && found[k].start <= at < found[k].end ==> spec_word_byte(
                #[trigger] cut.text[at],
            ),
        forall|k: int|
            0 <= k < found.len() && ((#[trigger] found[k]).what == What::Word || found[k].what
                == What::InTag) && found[k].end < cut.text.len() && spec_word_byte(
                cut.text[found[k].end as int],
            ) ==> spec_fixed_starts(cut.text, cut.fixed, cut.names, found[k].end as int)
                || spec_name_starts(cut.text, cut.names, found[k].end as int),
{
    hide(spec_occurs);
}

/// RC-5. No fixed text is missed that no name crosses.
proof fn lemma_no_fixed_missed(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|j: int, from: int, to: int|
            0 <= j < cut.fixed.len() && #[trigger] spec_occurs(cut.text, cut.fixed[j]@, from, to)
                && !spec_crossed(cut.text, cut.names, from, to) ==> spec_caught(found, from),
{
    assert forall|j: int, from: int, to: int|
        0 <= j < cut.fixed.len() && #[trigger] spec_occurs(cut.text, cut.fixed[j]@, from, to)
            && !spec_crossed(cut.text, cut.names, from, to) implies spec_caught(found, from) by {
        assert(spec_one_of(cut.text, cut.fixed, from, to));
        let k = lemma_piece_at(cut, found, from);
        if found[k].what == What::Word || found[k].what == What::InTag {
            assert(spec_word_byte(cut.text[from]));
        }
    }
}

/// RC-5. No name is missed.
proof fn lemma_no_name_missed(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|j: int, from: int, to: int|
            0 <= j < cut.names.len() && #[trigger] spec_occurs(cut.text, cut.names[j]@, from, to)
                ==> spec_covered(found, from, to),
{
    assert forall|j: int, from: int, to: int|
        0 <= j < cut.names.len() && #[trigger] spec_occurs(
            cut.text,
            cut.names[j]@,
            from,
            to,
        ) implies spec_covered(found, from, to) by {
        assert(spec_one_of(cut.text, cut.names, from, to));
        let k = lemma_piece_at(cut, found, from);
        if found[k].what == What::Word || found[k].what == What::InTag {
            assert(spec_word_byte(cut.text[from]));
        }
    }
}

/// RC-7. Whether a `<` with a letter or a `/` right behind it stands before `at`, both
/// bytes of it.
spec fn spec_tag_started(text: Seq<u8>, at: int) -> bool {
    exists|open: int|
        0 <= open && open + 1 < at <= text.len() && #[trigger] text[open] == b'<' && (text[open + 1]
            == b'/' || b'a' <= text[open + 1] <= b'z' || b'A' <= text[open + 1] <= b'Z')
}

/// RC-7. In a tag, and in a value of one, the place says how it came there: a `<` with a
/// letter or a `/` behind it, and for a value its quotation mark.
proof fn lemma_place(text: Seq<u8>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        match spec_place(text, at) {
            Place::Text => true,
            Place::Open => at > 0 && text[at - 1] == b'<',
            Place::Closing => at > 1 && text[at - 1] == b'/' && text[at - 2] == b'<',
            Place::Quoted { mark } => at > 0 && (mark == b'"' || mark == b'\''),
            _ => at > 0,
        },
        spec_place(text, at) != Place::Text && spec_place(text, at) != Place::Open
            ==> spec_tag_started(text, at),
        spec_name_place(text, at) ==> text[at - 1] != b'>' && text[at - 1] != b'=',
    decreases at,
{
    if at > 0 {
        lemma_place(text, at - 1);
        if spec_place(text, at - 1) == Place::Open {
            assert(text[at - 2] == b'<');
        }
    }
}

/// RC-7. Behind a `<` with a letter behind it, a place is in a tag until a `>` comes.
proof fn lemma_only_an_end_leads_out(text: Seq<u8>, open: int, at: int)
    requires
        0 <= open,
        open + 1 < at <= text.len(),
        text[open] == b'<',
        b'a' <= text[open + 1] <= b'z' || b'A' <= text[open + 1] <= b'Z',
        forall|k: int| open < k < at ==> #[trigger] text[k] != b'>',
    ensures
        ({
            let place = spec_place(text, at);
            place == Place::Tag || place == Place::Equals || place is Quoted || place == Place::Bare
        }),
    decreases at,
{
    if at == open + 2 {
        assert(spec_place(text, open + 1) != Place::Text);
    } else {
        lemma_only_an_end_leads_out(text, open, at - 1);
    }
}

/// RC-7. In HTML a `Word` stands in no tag that has not ended.
proof fn lemma_words_outside_tags(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|k: int|
            0 <= k < found.len() && cut.html && (#[trigger] found[k]).what == What::Word
                ==> !spec_no_end_of_a_tag(cut.text, found[k].start as int),
{
    assert forall|k: int|
        0 <= k < found.len() && cut.html && (#[trigger] found[k]).what
            == What::Word implies !spec_no_end_of_a_tag(cut.text, found[k].start as int) by {
        let at = found[k].start as int;
        if spec_no_end_of_a_tag(cut.text, at) {
            let open = choose|open: int|
                0 <= open < at < cut.text.len() && #[trigger] cut.text[open] == b'<' && (b'a'
                    <= cut.text[open + 1] <= b'z' || b'A' <= cut.text[open + 1] <= b'Z') && forall|
                    k: int,
                |
                    open < k < at ==> #[trigger] cut.text[k] != b'>';
            lemma_only_an_end_leads_out(cut.text, open, at + 1);
        }
    }
}

/// RC-7. What stands before a `Markup` and an `InTag`.
proof fn lemma_tags(cut: Cut, found: Seq<Piece>)
    requires
        spec_whole(cut, found),
    ensures
        forall|k: int|
            0 <= k < found.len() && ((#[trigger] found[k]).what == What::Markup || found[k].what
                == What::InTag) ==> spec_behind_a_tag_start(cut.text, found[k].start as int),
        forall|k: int|
            0 <= k < found.len() && (#[trigger] found[k]).what == What::Markup
                ==> cut.text[found[k].start - 1] != b'>' && cut.text[found[k].start - 1] != b'=',
{
    assert forall|k: int|
        0 <= k < found.len() && ((#[trigger] found[k]).what == What::Markup || found[k].what
            == What::InTag) implies spec_behind_a_tag_start(cut.text, found[k].start as int) && (
    found[k].what == What::Markup ==> cut.text[found[k].start - 1] != b'>'
        && cut.text[found[k].start - 1] != b'=') by {
        let at = found[k].start as int;
        lemma_place(cut.text, at);
    }
}

/// RC-7. Behind the quotation mark that opens a value, every place is in the value until
/// the same mark comes.
proof fn lemma_in_a_quoted_value(text: Seq<u8>, equals: int, at: int)
    requires
        0 <= equals,
        equals + 1 < at <= text.len(),
        spec_place(text, equals) == Place::Tag,
        text[equals] == b'=',
        text[equals + 1] == b'"' || text[equals + 1] == b'\'',
        forall|k: int| equals + 1 < k < at ==> #[trigger] text[k] != text[equals + 1],
    ensures
        spec_place(text, at) == (Place::Quoted { mark: text[equals + 1] }),
    decreases at,
{
    if at == equals + 2 {
        assert(spec_place(text, equals + 1) == Place::Equals);
    } else {
        lemma_in_a_quoted_value(text, equals, at - 1);
    }
}

/// RC-7. In a tag that starts in text, every place up to the first `=` or `>` is outside
/// the values.
proof fn lemma_in_a_tag(text: Seq<u8>, open: int, at: int)
    requires
        0 <= open,
        open + 1 < at <= text.len(),
        spec_place(text, open) == Place::Text,
        text[open] == b'<',
        b'a' <= text[open + 1] <= b'z' || b'A' <= text[open + 1] <= b'Z',
        forall|k: int| open < k < at ==> #[trigger] text[k] != b'=' && text[k] != b'>',
    ensures
        spec_place(text, at) == Place::Tag,
    decreases at,
{
    if at == open + 2 {
        assert(spec_place(text, open + 1) == Place::Open);
    } else {
        lemma_in_a_tag(text, open, at - 1);
    }
}

/// RC-9. Where an entry stands from the start of a character on, one starts behind it.
proof fn lemma_a_character_starts_behind(text: Seq<u8>, entry: Seq<u8>)
    requires
        valid_utf8(text),
        valid_utf8(entry),
        entry.len() <= text.len(),
        forall|i: int| 0 <= i < entry.len() ==> spec_alike(#[trigger] text[i], entry[i]),
    ensures
        is_char_boundary(text, entry.len() as int),
    decreases entry.len(),
{
    if entry.len() == 0 {
        is_char_boundary_start_end_of_seq(text);
    } else {
        let (less, rest) = (pop_first_scalar(text), pop_first_scalar(entry));
        lemma_a_character_starts_behind(less, rest);
    }
}

/// RC-9. The same at any place of a text.
proof fn lemma_no_entry_cuts(text: Seq<u8>, entry: Seq<u8>, from: int, to: int)
    requires
        valid_utf8(text),
        valid_utf8(entry),
        is_char_boundary(text, from),
        spec_occurs(text, entry, from, to),
    ensures
        is_char_boundary(text, to),
{
    let rest = text[from..];
    valid_utf8_split(text, from);
    assert forall|i: int| 0 <= i < entry.len() implies spec_alike(#[trigger] rest[i], entry[i]) by {
        assert(spec_alike(text[from + i], entry[from + i - from]));
    }
    lemma_a_character_starts_behind(rest, entry);
    is_char_boundary_start_end_of_seq(text);
    if to < text.len() {
        is_char_boundary_iff_not_is_continuation_byte(rest, to - from);
        is_char_boundary_iff_not_is_continuation_byte(text, to);
    }
}

/// RC-9. An entry starts where a character does.
proof fn lemma_no_entry_starts_in_a_character(text: Seq<u8>, entry: Seq<u8>, from: int, to: int)
    requires
        valid_utf8(text),
        valid_utf8(entry),
        spec_occurs(text, entry, from, to),
    ensures
        is_char_boundary(text, from),
{
    is_char_boundary_iff_not_is_continuation_byte(text, from);
}

/// RC-9. A piece that starts between two characters ends so.
proof fn lemma_no_piece_cuts(cut: Cut, start: int, end: int, what: What)
    requires
        0 <= start < end <= cut.text.len(),
        spec_is(cut, start, end, what),
        is_char_boundary(cut.text, start),
        valid_utf8(cut.text),
        spec_all_utf8(cut.fixed),
        spec_all_utf8(cut.names),
        spec_all_utf8(cut.markup),
    ensures
        is_char_boundary(cut.text, end),
{
    hide(spec_occurs);
    hide(valid_utf8);
    hide(is_char_boundary);
    let text = cut.text;
    match what {
        What::Shape => {
            let one = seq![text[start]];
            assert(valid_utf8(one)) by {
                reveal_with_fuel(valid_utf8, 2);
            }
            valid_utf8_split(text, start);
            let rest = text[start..];
            lemma_a_character_starts_behind(rest, one);
            is_char_boundary_start_end_of_seq(text);
            if end < text.len() {
                is_char_boundary_iff_not_is_continuation_byte(rest, 1);
                is_char_boundary_iff_not_is_continuation_byte(text, end);
            }
        },
        What::Fixed => {
            let j = choose|j: int|
                0 <= j < cut.fixed.len() && #[trigger] spec_occurs(text, cut.fixed[j]@, start, end);
            lemma_no_entry_cuts(text, cut.fixed[j]@, start, end);
        },
        What::Markup => {
            let j = choose|j: int|
                0 <= j < cut.markup.len() && #[trigger] spec_occurs(
                    text,
                    cut.markup[j]@,
                    start,
                    end,
                );
            lemma_no_entry_cuts(text, cut.markup[j]@, start, end);
        },
        What::Name { index } => {
            lemma_no_entry_cuts(text, cut.names[index as int]@, start, end);
        },
        What::Word | What::InTag => {
            is_char_boundary_start_end_of_seq(text);
            if end < text.len() {
                if !spec_word_byte(text[end]) {
                    is_char_boundary_iff_not_is_continuation_byte(text, end);
                } else if spec_name_starts(text, cut.names, end) {
                    let to = choose|to: int| #[trigger] spec_one_of(text, cut.names, end, to);
                    let j = choose|j: int|
                        0 <= j < cut.names.len() && #[trigger] spec_occurs(
                            text,
                            cut.names[j]@,
                            end,
                            to,
                        );
                    lemma_no_entry_starts_in_a_character(text, cut.names[j]@, end, to);
                } else {
                    let to = choose|to: int| #[trigger]
                        spec_one_of(text, cut.fixed, end, to) && !spec_crossed(
                            text,
                            cut.names,
                            end,
                            to,
                        );
                    let j = choose|j: int|
                        0 <= j < cut.fixed.len() && #[trigger] spec_occurs(
                            text,
                            cut.fixed[j]@,
                            end,
                            to,
                        );
                    lemma_no_entry_starts_in_a_character(text, cut.fixed[j]@, end, to);
                }
            }
        },
    }
}

/// RC-9. The first pieces start and end between two characters.
proof fn lemma_characters(cut: Cut, found: Seq<Piece>, count: int)
    requires
        spec_whole(cut, found),
        valid_utf8(cut.text),
        spec_all_utf8(cut.fixed),
        spec_all_utf8(cut.names),
        spec_all_utf8(cut.markup),
        0 <= count <= found.len(),
    ensures
        forall|k: int|
            0 <= k < count ==> is_char_boundary(cut.text, (#[trigger] found[k]).start as int)
                && is_char_boundary(cut.text, found[k].end as int),
    decreases count,
{
    hide(spec_is);
    hide(valid_utf8);
    hide(is_char_boundary);
    if count > 0 {
        let k = count - 1;
        lemma_characters(cut, found, k);
        if k == 0 {
            is_char_boundary_start_end_of_seq(cut.text);
        } else {
            assert(found[k - 1].end == found[k].start);
        }
        lemma_no_piece_cuts(cut, found[k].start as int, found[k].end as int, found[k].what);
    }
}

/// RC-1. Nothing comes back out of what is removed: once a value is reached over a
/// field that is removed, and that lies in no unknown one, it is removed itself,
/// whatever keys follow and however many.
pub proof fn lemma_rc1_removed_at_any_depth(from: Treat, keys: Seq<Key>, at: int)
    requires
        0 <= at < keys.len(),
        keys[at] == Key::Known(Treat::Removed),
        spec_treat_path(from, keys.take(at)) != Treat::Unknown,
    ensures
        spec_treat_path(from, keys) == Treat::Removed,
    decreases keys.len(),
{
    let less = keys.drop_last();
    if at < keys.len() - 1 {
        assert(keys.take(at) =~= less.take(at));
        lemma_rc1_removed_at_any_depth(from, less, at);
    }
}

/// RC-1. Nor out of a field that nobody knows: whatever keys follow it, known ones and
/// those of texts among them, and however many, only kinds are shown, unless it lies in
/// what is removed.
pub proof fn lemma_rc1_unknown_at_any_depth(from: Treat, keys: Seq<Key>, at: int)
    requires
        0 <= at < keys.len(),
        keys[at] == Key::Unlisted,
        spec_treat_path(from, keys.take(at)) != Treat::Removed,
    ensures
        spec_treat_path(from, keys) == Treat::Unknown,
    decreases keys.len(),
{
    let less = keys.drop_last();
    if at < keys.len() - 1 {
        assert(keys.take(at) =~= less.take(at));
        lemma_rc1_unknown_at_any_depth(from, less, at);
    }
}

/// RC-1, in values: the way to some fields of an event, from the event itself.
pub proof fn lemma_rc1_fields_in_values()
    ensures
// `content.body`, and `content["m.relates_to"]["m.in_reply_to"].event_id`.

        spec_treat_path(Treat::Other, seq![Key::Known(Treat::Other), Key::Known(Treat::Text)])
            == Treat::Text,
        spec_treat_path(
            Treat::Other,
            seq![
                Key::Known(Treat::Other),
                Key::Known(Treat::Other),
                Key::Known(Treat::Other),
                Key::Known(Treat::Other),
            ],
        ) == Treat::Other,
        // `content.users["@ann:one.example"]` of the power levels.
        spec_treat_path(
            Treat::Other,
            seq![Key::Known(Treat::Other), Key::Known(Treat::Count), Key::Id],
        ) == Treat::Count,
        // `signatures["one.example"]["ed25519:A"]`, and a known name in there.
        spec_treat_path(
            Treat::Other,
            seq![Key::Known(Treat::Removed), Key::Unlisted, Key::Known(Treat::Count)],
        ) == Treat::Removed,
        spec_treat_path(Treat::Other, seq![Key::Known(Treat::Removed), Key::Id]) == Treat::Removed,
        // `content["example.one.note"].body`, and the same a field deeper.
        spec_treat_path(
            Treat::Other,
            seq![Key::Known(Treat::Other), Key::Unlisted, Key::Known(Treat::Text)],
        ) == Treat::Unknown,
        spec_treat_path(
            Treat::Other,
            seq![
                Key::Known(Treat::Other),
                Key::Unlisted,
                Key::Known(Treat::Other),
                Key::Known(Treat::Text),
            ],
        ) == Treat::Unknown,
        // There, a constant, a level, a time behind an ID, and what would be removed.
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Constant)])
            == Treat::Unknown,
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Count)])
            == Treat::Unknown,
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Id, Key::Known(Treat::Time)])
            == Treat::Unknown,
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Removed)])
            == Treat::Unknown,
{
    hide(spec_treat_path);
    assert(spec_treat_path(Treat::Other, seq![Key::Known(Treat::Other), Key::Known(Treat::Text)])
        == Treat::Text) by (compute_only);
    assert(spec_treat_path(
        Treat::Other,
        seq![
            Key::Known(Treat::Other),
            Key::Known(Treat::Other),
            Key::Known(Treat::Other),
            Key::Known(Treat::Other),
        ],
    ) == Treat::Other) by (compute_only);
    assert(spec_treat_path(
        Treat::Other,
        seq![Key::Known(Treat::Other), Key::Known(Treat::Count), Key::Id],
    ) == Treat::Count) by (compute_only);
    assert(spec_treat_path(
        Treat::Other,
        seq![Key::Known(Treat::Removed), Key::Unlisted, Key::Known(Treat::Count)],
    ) == Treat::Removed) by (compute_only);
    assert(spec_treat_path(Treat::Other, seq![Key::Known(Treat::Removed), Key::Id])
        == Treat::Removed) by (compute_only);
    assert(spec_treat_path(
        Treat::Other,
        seq![Key::Known(Treat::Other), Key::Unlisted, Key::Known(Treat::Text)],
    ) == Treat::Unknown) by (compute_only);
    assert(spec_treat_path(
        Treat::Other,
        seq![
            Key::Known(Treat::Other),
            Key::Unlisted,
            Key::Known(Treat::Other),
            Key::Known(Treat::Text),
        ],
    ) == Treat::Unknown) by (compute_only);
    assert(spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Constant)])
        == Treat::Unknown) by (compute_only);
    assert(spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Count)])
        == Treat::Unknown) by (compute_only);
    assert(spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Id, Key::Known(Treat::Time)])
        == Treat::Unknown) by (compute_only);
    assert(spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Removed)])
        == Treat::Unknown) by (compute_only);
}

/// RC-2, in values: objects and arrays, by the field that holds them, and how what is in
/// one is shown then.
pub proof fn lemma_rc2_containers_in_values()
    ensures
// `content`, `users`, the topic's `m.text`, and a field that nobody knows.

        spec_show_value(Treat::Other, Value::Container) == Shown::Inside,
        spec_show_value(Treat::Count, Value::Container) == Shown::Inside,
        spec_show_value(Treat::Text, Value::Container) == Shown::Inside,
        spec_show_value(Treat::Unknown, Value::Container) == Shown::Inside,
        // `signatures`, also an empty one: not even that it is an object is said.
        spec_show_value(Treat::Removed, Value::Container) == Shown::Removed,
        spec_show_value(Treat::Removed, Value::Null) == Shown::Removed,
        // A `body` in a field that nobody knows, and a list there.
        spec_show_value(
            spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Text)]),
            Value::String { known: false },
        ) == Shown::Kind,
        spec_show_value(
            spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Text)]),
            Value::Container,
        ) == Shown::Inside,
{
    hide(spec_treat_path);
    assert(spec_show_value(Treat::Other, Value::Container) == Shown::Inside) by (compute_only);
    assert(spec_show_value(Treat::Count, Value::Container) == Shown::Inside) by (compute_only);
    assert(spec_show_value(Treat::Text, Value::Container) == Shown::Inside) by (compute_only);
    assert(spec_show_value(Treat::Unknown, Value::Container) == Shown::Inside) by (compute_only);
    assert(spec_show_value(Treat::Removed, Value::Container) == Shown::Removed) by (compute_only);
    assert(spec_show_value(Treat::Removed, Value::Null) == Shown::Removed) by (compute_only);
    assert(spec_show_value(
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Text)]),
        Value::String { known: false },
    ) == Shown::Kind) by (compute_only);
    assert(spec_show_value(
        spec_treat_path(Treat::Other, seq![Key::Unlisted, Key::Known(Treat::Text)]),
        Value::Container,
    ) == Shown::Inside) by (compute_only);
}

/// RC-4, RC-6, RC-7. The kinds of bytes, by their codes from the lowest to the highest,
/// and that the two ways to compare without case are one.
pub proof fn lemma_rc4_bytes_in_values()
    ensures
        forall|b: u8| #[trigger]
            spec_ascii_word(b) <==> 0x30 <= b <= 0x39 || 0x41 <= b <= 0x5A || b == 0x5F || 0x61 <= b
                <= 0x7A,
        forall|b: u8| #[trigger]
            spec_word_byte(b) <==> !(b <= 0x2F || 0x3A <= b <= 0x40 || 0x5B <= b <= 0x5E || b
                == 0x60 || 0x7B <= b <= 0x7F),
        forall|b: u8| #[trigger]
            spec_hex(b) <==> 0x30 <= b <= 0x39 || 0x41 <= b <= 0x46 || 0x61 <= b <= 0x66,
        forall|b: u8| #[trigger] spec_letter(b) <==> 0x41 <= b <= 0x5A || 0x61 <= b <= 0x7A,
        forall|b: u8| #[trigger] spec_space(b) <==> b == 0x20 || 0x09 <= b <= 0x0D && b != 0x0B,
        forall|a: u8, b: u8|
            (#[trigger] spec_small(a) == #[trigger] spec_small(b)) <==> spec_alike(a, b),
{
}

/// The lists that the examples are cut with: `https://matrix.to/#/`, `@room`,
/// `&lt;` and `%3A` stay; `ann`, `one.example`, `two.example`, `ann lee`, `ANN` and
/// `lee` are names; and `a`, `b`, `href` and `class` are HTML.
pub closed spec fn spec_example_lists() -> Lists {
    Lists {
        fixed: seq![
            spec_example_link(),
            seq![b'@', b'r', b'o', b'o', b'm'],
            seq![b'&', b'l', b't', b';'],
            seq![b'%', b'3', b'A'],
            Seq::empty(),
        ],
        names: seq![
            seq![b'a', b'n', b'n'],
            seq![b'o', b'n', b'e'] + spec_example_end(),
            seq![b't', b'w', b'o'] + spec_example_end(),
            seq![b'a', b'n', b'n', b' ', b'l', b'e', b'e'],
            seq![b'A', b'N', b'N'],
            seq![b'l', b'e', b'e'],
            Seq::empty(),
        ],
        markup: seq![
            seq![b'a'],
            seq![b'b'],
            seq![b'h', b'r', b'e', b'f'],
            seq![b'c', b'l', b'a', b's', b's'],
        ],
    }
}

/// `https://matrix.to/#/`.
pub closed spec fn spec_example_link() -> Seq<u8> {
    seq![b'h', b't', b't', b'p', b's', b':', b'/', b'/', b'm', b'a', b't', b'r', b'i', b'x'] + seq![
        b'.',
        b't',
        b'o',
        b'/',
        b'#',
        b'/',
    ]
}

/// `.example`.
pub closed spec fn spec_example_end() -> Seq<u8> {
    seq![b'.', b'e', b'x', b'a', b'm', b'p', b'l', b'e']
}

/// The pieces of a plain text, cut with the lists of the examples.
pub closed spec fn spec_example_plain(text: Seq<u8>) -> Seq<(int, int, What)> {
    spec_pieces(text, false, spec_example_lists())
}

/// The pieces of an HTML text, cut with the lists of the examples.
pub closed spec fn spec_example_html(text: Seq<u8>) -> Seq<(int, int, What)> {
    spec_pieces(text, true, spec_example_lists())
}

/// RC-3 to RC-6, in values: D1120's reply fallback, `> <@ann:one.example> how's so`.
pub proof fn lemma_rc3_a_reply_in_values()
    ensures
        spec_example_plain(
            seq![b'>', b' ', b'<', b'@', b'a', b'n', b'n', b':', b'o', b'n', b'e']
                + spec_example_end() + seq![b'>', b' ', b'h', b'o', b'w', b'\'', b's', b' ', b's']
                + seq![b'o'],
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 2int, What::Shape),
            (2int, 3int, What::Shape),
            (3int, 4int, What::Shape),
            (4int, 7int, What::Name { index: 0 }),
            (7int, 8int, What::Shape),
            (8int, 19int, What::Name { index: 1 }),
            (19int, 20int, What::Shape),
            (20int, 21int, What::Shape),
            (21int, 24int, What::Word),
            (24int, 25int, What::Shape),
            (25int, 26int, What::Word),
            (26int, 27int, What::Shape),
            (27int, 29int, What::Word),
        ],
        spec_example_plain(Seq::empty()) == Seq::<(int, int, What)>::empty(),
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_example_plain(
        seq![b'>', b' ', b'<', b'@', b'a', b'n', b'n', b':', b'o', b'n', b'e'] + spec_example_end()
            + seq![b'>', b' ', b'h', b'o', b'w', b'\'', b's', b' ', b's'] + seq![b'o'],
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 2int, What::Shape),
        (2int, 3int, What::Shape),
        (3int, 4int, What::Shape),
        (4int, 7int, What::Name { index: 0 }),
        (7int, 8int, What::Shape),
        (8int, 19int, What::Name { index: 1 }),
        (19int, 20int, What::Shape),
        (20int, 21int, What::Shape),
        (21int, 24int, What::Word),
        (24int, 25int, What::Shape),
        (25int, 26int, What::Word),
        (26int, 27int, What::Shape),
        (27int, 29int, What::Word),
    ]) by (compute_only);
    assert(spec_example_plain(Seq::empty()) == Seq::<(int, int, What)>::empty()) by (compute_only);
}

/// RC-4, in values: where a name stands, and where it does not.
pub proof fn lemma_rc4_names_in_values()
    ensures
// `annie`, `joann`, `ann_` and `ann2` hold no name.

        spec_example_plain(seq![b'a', b'n', b'n', b'i', b'e']) == seq![(0int, 5int, What::Word)],
        spec_example_plain(seq![b'j', b'o', b'a', b'n', b'n']) == seq![(0int, 5int, What::Word)],
        spec_example_plain(seq![b'a', b'n', b'n', b'_']) == seq![(0int, 4int, What::Word)],
        spec_example_plain(seq![b'a', b'n', b'n', b'2']) == seq![(0int, 4int, What::Word)],
        // `x@ann` does.
        spec_example_plain(seq![b'x', b'@', b'a', b'n', b'n']) == seq![
            (0int, 1int, What::Word),
            (1int, 2int, What::Shape),
            (2int, 5int, What::Name { index: 0 }),
        ],
        // So does `éannß`, between letters outside ASCII, and a word stands on each
        // side.
        spec_example_plain(seq![b'x', 0xC3u8, 0xA9u8, b'A', b'n', b'N', 0xC3u8, 0x9Fu8, b'y'])
            == seq![
            (0int, 3int, What::Word),
            (3int, 6int, What::Name { index: 0 }),
            (6int, 9int, What::Word),
        ],
        // And `%40ann%3Aone.example`, as a link writes it. `%4ann` has no escape.
        spec_example_plain(
            seq![b'%', b'4', b'0', b'a', b'n', b'n', b'%', b'3', b'a', b'o', b'n', b'e']
                + spec_example_end(),
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 3int, What::Word),
            (3int, 6int, What::Name { index: 0 }),
            (6int, 9int, What::Fixed),
            (9int, 20int, What::Name { index: 1 }),
        ],
        spec_example_plain(seq![b'%', b'4', b'g', b'a', b'n', b'n']) == seq![
            (0int, 1int, What::Shape),
            (1int, 6int, What::Word),
        ],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_example_plain(seq![b'a', b'n', b'n', b'i', b'e']) == seq![(0int, 5int, What::Word)])
        by (compute_only);
    assert(spec_example_plain(seq![b'j', b'o', b'a', b'n', b'n']) == seq![(0int, 5int, What::Word)])
        by (compute_only);
    assert(spec_example_plain(seq![b'a', b'n', b'n', b'_']) == seq![(0int, 4int, What::Word)])
        by (compute_only);
    assert(spec_example_plain(seq![b'a', b'n', b'n', b'2']) == seq![(0int, 4int, What::Word)])
        by (compute_only);
    assert(spec_example_plain(seq![b'x', b'@', b'a', b'n', b'n']) == seq![
        (0int, 1int, What::Word),
        (1int, 2int, What::Shape),
        (2int, 5int, What::Name { index: 0 }),
    ]) by (compute_only);
    assert(spec_example_plain(seq![b'x', 0xC3u8, 0xA9u8, b'A', b'n', b'N', 0xC3u8, 0x9Fu8, b'y'])
        == seq![
        (0int, 3int, What::Word),
        (3int, 6int, What::Name { index: 0 }),
        (6int, 9int, What::Word),
    ]) by (compute_only);
    assert(spec_example_plain(
        seq![b'%', b'4', b'0', b'a', b'n', b'n', b'%', b'3', b'a', b'o', b'n', b'e']
            + spec_example_end(),
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 3int, What::Word),
        (3int, 6int, What::Name { index: 0 }),
        (6int, 9int, What::Fixed),
        (9int, 20int, What::Name { index: 1 }),
    ]) by (compute_only);
    assert(spec_example_plain(seq![b'%', b'4', b'g', b'a', b'n', b'n']) == seq![
        (0int, 1int, What::Shape),
        (1int, 6int, What::Word),
    ]) by (compute_only);
}

/// RC-5, in values: which entry is taken.
pub proof fn lemma_rc5_the_order_in_values()
    ensures
// `Ann Lee`: the longest, and not `ann` and `lee`.

        spec_example_plain(seq![b'A', b'n', b'n', b' ', b'L', b'e', b'e']) == seq![
            (0int, 7int, What::Name { index: 3 }),
        ],
        // `ANN lees`: the first of two equal ones, and no longer one that would
        // divide a word.
        spec_example_plain(seq![b'A', b'N', b'N', b' ', b'l', b'e', b'e', b's']) == seq![
            (0int, 3int, What::Name { index: 0 }),
            (3int, 4int, What::Shape),
            (4int, 8int, What::Word),
        ],
        // `@Room &lt;ann`.
        spec_example_plain(
            seq![b'@', b'R', b'o', b'o', b'm', b' ', b'&', b'l', b't', b';', b'a', b'n', b'n'],
        ) == seq![
            (0int, 5int, What::Fixed),
            (5int, 6int, What::Shape),
            (6int, 10int, What::Fixed),
            (10int, 13int, What::Name { index: 0 }),
        ],
        // With `ann` on every list, the fixed one is taken, and the tag before the
        // name.
        spec_pieces(
            seq![b'<', b'a', b'n', b'n'],
            true,
            Lists {
                fixed: seq![seq![b'a', b'n', b'n']],
                names: seq![seq![b'a', b'n', b'n']],
                markup: seq![seq![b'a', b'n', b'n']],
            },
        ) == seq![(0int, 1int, What::Shape), (1int, 4int, What::Fixed)],
        spec_pieces(
            seq![b'<', b'a', b'n', b'n'],
            true,
            Lists {
                fixed: Seq::empty(),
                names: seq![seq![b'a', b'n', b'n']],
                markup: seq![seq![b'a', b'n', b'n']],
            },
        ) == seq![(0int, 1int, What::Shape), (1int, 4int, What::Markup)],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_example_plain(seq![b'A', b'n', b'n', b' ', b'L', b'e', b'e']) == seq![
        (0int, 7int, What::Name { index: 3 }),
    ]) by (compute_only);
    assert(spec_example_plain(seq![b'A', b'N', b'N', b' ', b'l', b'e', b'e', b's']) == seq![
        (0int, 3int, What::Name { index: 0 }),
        (3int, 4int, What::Shape),
        (4int, 8int, What::Word),
    ]) by (compute_only);
    assert(spec_example_plain(
        seq![b'@', b'R', b'o', b'o', b'm', b' ', b'&', b'l', b't', b';', b'a', b'n', b'n'],
    ) == seq![
        (0int, 5int, What::Fixed),
        (5int, 6int, What::Shape),
        (6int, 10int, What::Fixed),
        (10int, 13int, What::Name { index: 0 }),
    ]) by (compute_only);
    assert(spec_pieces(
        seq![b'<', b'a', b'n', b'n'],
        true,
        Lists {
            fixed: seq![seq![b'a', b'n', b'n']],
            names: seq![seq![b'a', b'n', b'n']],
            markup: seq![seq![b'a', b'n', b'n']],
        },
    ) == seq![(0int, 1int, What::Shape), (1int, 4int, What::Fixed)]) by (compute_only);
    assert(spec_pieces(
        seq![b'<', b'a', b'n', b'n'],
        true,
        Lists {
            fixed: Seq::empty(),
            names: seq![seq![b'a', b'n', b'n']],
            markup: seq![seq![b'a', b'n', b'n']],
        },
    ) == seq![(0int, 1int, What::Shape), (1int, 4int, What::Markup)]) by (compute_only);
}

/// `room`.
pub closed spec fn spec_example_room() -> Seq<u8> {
    seq![b'r', b'o', b'o', b'm']
}

/// `room-bot`.
pub closed spec fn spec_example_bot() -> Seq<u8> {
    spec_example_room() + seq![b'-', b'b', b'o', b't']
}

/// RC-5, in values: a public text that a name starts in and leaves.
pub proof fn lemma_rc5_a_name_across_in_values()
    ensures
// `@room-bot:one.example`, where `@room` stays and `room-bot` is a name.

        spec_pieces(
            seq![b'@'] + spec_example_bot() + seq![b':', b'o', b'n', b'e'] + spec_example_end(),
            false,
            Lists {
                fixed: seq![seq![b'@'] + spec_example_room()],
                names: seq![spec_example_bot(), seq![b'o', b'n', b'e'] + spec_example_end()],
                markup: Seq::empty(),
            },
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 9int, What::Name { index: 0 }),
            (9int, 10int, What::Shape),
            (10int, 21int, What::Name { index: 1 }),
        ],
        // `@room-bot`, where `@` stays too: the longest that counts is taken.
        spec_pieces(
            seq![b'@'] + spec_example_bot(),
            false,
            Lists {
                fixed: seq![seq![b'@'], seq![b'@'] + spec_example_room()],
                names: seq![spec_example_bot()],
                markup: Seq::empty(),
            },
        ) == seq![(0int, 1int, What::Fixed), (1int, 9int, What::Name { index: 0 })],
        // `@room bot`, where `@` stays too and `room` is a name: `@room` holds all of it,
        // so it counts, and it is the longer one.
        spec_pieces(
            seq![b'@'] + spec_example_room() + seq![b' ', b'b', b'o', b't'],
            false,
            Lists {
                fixed: seq![seq![b'@'], seq![b'@'] + spec_example_room()],
                names: seq![spec_example_room(), spec_example_bot()],
                markup: Seq::empty(),
            },
        ) == seq![(0int, 5int, What::Fixed), (5int, 6int, What::Shape), (6int, 9int, What::Word)],
        // `room-bot`, where `room` stays: both start at one place.
        spec_pieces(
            spec_example_bot(),
            false,
            Lists {
                fixed: seq![spec_example_room()],
                names: seq![spec_example_bot()],
                markup: Seq::empty(),
            },
        ) == seq![(0int, 8int, What::Name { index: 0 })],
        // `éa-b-c`, where `a-b` stays and `b-c` is a name: what does not count ends no
        // word.
        spec_pieces(
            seq![0xC3u8, 0xA9u8, b'a', b'-', b'b', b'-', b'c'],
            false,
            Lists {
                fixed: seq![seq![b'a', b'-', b'b']],
                names: seq![seq![b'b', b'-', b'c']],
                markup: Seq::empty(),
            },
        ) == seq![
            (0int, 3int, What::Word),
            (3int, 4int, What::Shape),
            (4int, 7int, What::Name { index: 0 }),
        ],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_pieces(
        seq![b'@'] + spec_example_bot() + seq![b':', b'o', b'n', b'e'] + spec_example_end(),
        false,
        Lists {
            fixed: seq![seq![b'@'] + spec_example_room()],
            names: seq![spec_example_bot(), seq![b'o', b'n', b'e'] + spec_example_end()],
            markup: Seq::empty(),
        },
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 9int, What::Name { index: 0 }),
        (9int, 10int, What::Shape),
        (10int, 21int, What::Name { index: 1 }),
    ]) by (compute_only);
    assert(spec_pieces(
        seq![b'@'] + spec_example_bot(),
        false,
        Lists {
            fixed: seq![seq![b'@'], seq![b'@'] + spec_example_room()],
            names: seq![spec_example_bot()],
            markup: Seq::empty(),
        },
    ) == seq![(0int, 1int, What::Fixed), (1int, 9int, What::Name { index: 0 })]) by (compute_only);
    assert(spec_pieces(
        seq![b'@'] + spec_example_room() + seq![b' ', b'b', b'o', b't'],
        false,
        Lists {
            fixed: seq![seq![b'@'], seq![b'@'] + spec_example_room()],
            names: seq![spec_example_room(), spec_example_bot()],
            markup: Seq::empty(),
        },
    ) == seq![(0int, 5int, What::Fixed), (5int, 6int, What::Shape), (6int, 9int, What::Word)])
        by (compute_only);
    assert(spec_pieces(
        spec_example_bot(),
        false,
        Lists {
            fixed: seq![spec_example_room()],
            names: seq![spec_example_bot()],
            markup: Seq::empty(),
        },
    ) == seq![(0int, 8int, What::Name { index: 0 })]) by (compute_only);
    assert(spec_pieces(
        seq![0xC3u8, 0xA9u8, b'a', b'-', b'b', b'-', b'c'],
        false,
        Lists {
            fixed: seq![seq![b'a', b'-', b'b']],
            names: seq![seq![b'b', b'-', b'c']],
            markup: Seq::empty(),
        },
    ) == seq![
        (0int, 3int, What::Word),
        (3int, 4int, What::Shape),
        (4int, 7int, What::Name { index: 0 }),
    ]) by (compute_only);
}

/// RC-5, RC-7, in values: somebody is called `b`, and somebody else `b-c`.
pub proof fn lemma_rc5_a_tag_before_a_name_in_values()
    ensures
// `<b b="b">b</b>`: the names of the tag and of the attribute stay.

        spec_pieces(
            seq![
                b'<',
                b'b',
                b' ',
                b'b',
                b'=',
                b'"',
                b'b',
                b'"',
                b'>',
                b'b',
                b'<',
                b'/',
                b'b',
                b'>',
            ],
            true,
            Lists {
                fixed: Seq::empty(),
                names: seq![seq![b'b'], seq![b'b', b'-', b'c']],
                markup: seq![seq![b'b']],
            },
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 2int, What::Markup),
            (2int, 3int, What::Shape),
            (3int, 4int, What::Markup),
            (4int, 5int, What::Shape),
            (5int, 6int, What::Shape),
            (6int, 7int, What::Name { index: 0 }),
            (7int, 8int, What::Shape),
            (8int, 9int, What::Shape),
            (9int, 10int, What::Name { index: 0 }),
            (10int, 11int, What::Shape),
            (11int, 12int, What::Shape),
            (12int, 13int, What::Markup),
            (13int, 14int, What::Shape),
        ],
        // `<b-c>`: the longer name starts in the tag's and leaves it.
        spec_pieces(
            seq![b'<', b'b', b'-', b'c', b'>'],
            true,
            Lists {
                fixed: Seq::empty(),
                names: seq![seq![b'b'], seq![b'b', b'-', b'c']],
                markup: seq![seq![b'b']],
            },
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 4int, What::Name { index: 1 }),
            (4int, 5int, What::Shape),
        ],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_pieces(
        seq![b'<', b'b', b' ', b'b', b'=', b'"', b'b', b'"', b'>', b'b', b'<', b'/', b'b', b'>'],
        true,
        Lists {
            fixed: Seq::empty(),
            names: seq![seq![b'b'], seq![b'b', b'-', b'c']],
            markup: seq![seq![b'b']],
        },
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 2int, What::Markup),
        (2int, 3int, What::Shape),
        (3int, 4int, What::Markup),
        (4int, 5int, What::Shape),
        (5int, 6int, What::Shape),
        (6int, 7int, What::Name { index: 0 }),
        (7int, 8int, What::Shape),
        (8int, 9int, What::Shape),
        (9int, 10int, What::Name { index: 0 }),
        (10int, 11int, What::Shape),
        (11int, 12int, What::Shape),
        (12int, 13int, What::Markup),
        (13int, 14int, What::Shape),
    ]) by (compute_only);
    assert(spec_pieces(
        seq![b'<', b'b', b'-', b'c', b'>'],
        true,
        Lists {
            fixed: Seq::empty(),
            names: seq![seq![b'b'], seq![b'b', b'-', b'c']],
            markup: seq![seq![b'b']],
        },
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 4int, What::Name { index: 1 }),
        (4int, 5int, What::Shape),
    ]) by (compute_only);
}

/// RC-3 to RC-7, in values: `<a href="https://matrix.to/#/@ann:one.example">Ann</a>`.
pub proof fn lemma_rc7_a_link_in_values()
    ensures
        spec_example_html(
            seq![b'<', b'a', b' ', b'h', b'r', b'e', b'f', b'=', b'"'] + spec_example_link() + seq![
                b'@',
                b'a',
                b'n',
                b'n',
                b':',
                b'o',
                b'n',
                b'e',
            ] + spec_example_end() + seq![b'"', b'>', b'A', b'n', b'n', b'<', b'/', b'a', b'>'],
        ) == seq![
            (0int, 1int, What::Shape),
            (1int, 2int, What::Markup),
            (2int, 3int, What::Shape),
            (3int, 7int, What::Markup),
            (7int, 8int, What::Shape),
            (8int, 9int, What::Shape),
            (9int, 29int, What::Fixed),
            (29int, 30int, What::Shape),
            (30int, 33int, What::Name { index: 0 }),
            (33int, 34int, What::Shape),
            (34int, 45int, What::Name { index: 1 }),
            (45int, 46int, What::Shape),
            (46int, 47int, What::Shape),
            (47int, 50int, What::Name { index: 0 }),
            (50int, 51int, What::Shape),
            (51int, 52int, What::Shape),
            (52int, 53int, What::Markup),
            (53int, 54int, What::Shape),
        ],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(spec_example_html(
        seq![b'<', b'a', b' ', b'h', b'r', b'e', b'f', b'=', b'"'] + spec_example_link() + seq![
            b'@',
            b'a',
            b'n',
            b'n',
            b':',
            b'o',
            b'n',
            b'e',
        ] + spec_example_end() + seq![b'"', b'>', b'A', b'n', b'n', b'<', b'/', b'a', b'>'],
    ) == seq![
        (0int, 1int, What::Shape),
        (1int, 2int, What::Markup),
        (2int, 3int, What::Shape),
        (3int, 7int, What::Markup),
        (7int, 8int, What::Shape),
        (8int, 9int, What::Shape),
        (9int, 29int, What::Fixed),
        (29int, 30int, What::Shape),
        (30int, 33int, What::Name { index: 0 }),
        (33int, 34int, What::Shape),
        (34int, 45int, What::Name { index: 1 }),
        (45int, 46int, What::Shape),
        (46int, 47int, What::Shape),
        (47int, 50int, What::Name { index: 0 }),
        (50int, 51int, What::Shape),
        (51int, 52int, What::Shape),
        (52int, 53int, What::Markup),
        (53int, 54int, What::Shape),
    ]) by (compute_only);
}

/// What the piece is that starts at `at`, and nothing where none does.
pub closed spec fn spec_starting(cut: Seq<(int, int, What)>, at: int) -> Option<What>
    decreases cut.len(),
{
    if cut.len() == 0 {
        None
    } else if cut.last().0 == at {
        Some(cut.last().2)
    } else {
        spec_starting(cut.drop_last(), at)
    }
}

/// What the piece of an HTML text is that starts at `at`, with the lists of the
/// examples.
pub closed spec fn spec_example_at(text: Seq<u8>, at: int) -> Option<What> {
    spec_starting(spec_example_html(text), at)
}

/// RC-7, RC-8, in values: `<a href="mxc://one.example/AbC">AbC`, where the media's ID is
/// no text that anybody wrote, and the same letters behind the tag are.
pub proof fn lemma_rc7_an_address_in_values()
    ensures
        ({
            let text = seq![b'<', b'a', b' ', b'h', b'r', b'e', b'f', b'=', b'"', b'm', b'x', b'c']
                + seq![b':', b'/', b'/', b'o', b'n', b'e'] + spec_example_end() + seq![
                b'/',
                b'A',
                b'b',
                b'C',
                b'"',
                b'>',
                b'A',
                b'b',
                b'C',
            ];
            &&& spec_example_at(text, 9) == Some(What::InTag)
            &&& spec_example_at(text, 15) == Some(What::Name { index: 1 })
            &&& spec_example_at(text, 27) == Some(What::InTag)
            &&& spec_example_at(text, 32) == Some(What::Word)
            &&& spec_starting(spec_example_plain(text), 27) == Some(What::Word)
        }),
        !spec_stays(What::InTag, Treat::Html, true),
        spec_stays(What::Word, Treat::Html, true),
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(({
        let text = seq![b'<', b'a', b' ', b'h', b'r', b'e', b'f', b'=', b'"', b'm', b'x', b'c']
            + seq![b':', b'/', b'/', b'o', b'n', b'e'] + spec_example_end() + seq![
            b'/',
            b'A',
            b'b',
            b'C',
            b'"',
            b'>',
            b'A',
            b'b',
            b'C',
        ];
        &&& spec_example_at(text, 9) == Some(What::InTag)
        &&& spec_example_at(text, 15) == Some(What::Name { index: 1 })
        &&& spec_example_at(text, 27) == Some(What::InTag)
        &&& spec_example_at(text, 32) == Some(What::Word)
        &&& spec_starting(spec_example_plain(text), 27) == Some(What::Word)
    })) by (compute_only);
    assert(!spec_stays(What::InTag, Treat::Html, true)) by (compute_only);
    assert(spec_stays(What::Word, Treat::Html, true)) by (compute_only);
}

/// RC-7, in values: where the name of a tag or an attribute stands, and which words
/// stand in a tag.
pub proof fn lemma_rc7_places_in_values()
    ensures
// `<b class="b">b`: the first `b` alone.

        ({
            let text = seq![b'<', b'b', b' ', b'c', b'l', b'a', b's', b's', b'=', b'"', b'b', b'"']
                + seq![b'>', b'b'];
            &&& spec_example_at(text, 1) == Some(What::Markup)
            &&& spec_example_at(text, 3) == Some(What::Markup)
            &&& spec_example_at(text, 10) == Some(What::InTag)
            &&& spec_example_at(text, 13) == Some(What::Word)
        }),
        // `<B x='">b' b=b b>`: a name in capitals, a value that holds the other
        // quotation mark and a `>`, an attribute, its bare value, an attribute.
        ({
            let text = seq![b'<', b'B', b' ', b'x', b'=', b'\'', b'"', b'>', b'b', b'\'', b' ']
                + seq![b'b', b'=', b'b', b' ', b'b', b'>'];
            &&& spec_example_at(text, 1) == Some(What::Markup)
            &&& spec_example_at(text, 3) == Some(What::InTag)
            &&& spec_example_at(text, 8) == Some(What::InTag)
            &&& spec_example_at(text, 11) == Some(What::Markup)
            &&& spec_example_at(text, 13) == Some(What::InTag)
            &&& spec_example_at(text, 15) == Some(What::Markup)
        }),
        // `<x = b b/></b>`: a space before a value, a tag that is on no list, and the
        // end of one.
        ({
            let text = seq![b'<', b'x', b' ', b'=', b' ', b'b', b' ', b'b', b'/', b'>', b'<', b'/']
                + seq![b'b', b'>'];
            &&& spec_example_at(text, 1) == Some(What::InTag)
            &&& spec_example_at(text, 5) == Some(What::InTag)
            &&& spec_example_at(text, 7) == Some(What::Markup)
            &&& spec_example_at(text, 12) == Some(What::Markup)
        }),
        // `<3 b < b <<b></ b`: a `<` that starts no tag.
        ({
            let text = seq![b'<', b'3', b' ', b'b', b' ', b'<', b' ', b'b', b' ', b'<', b'<', b'b']
                + seq![b'>', b'<', b'/', b' ', b'b'];
            &&& spec_example_at(text, 1) == Some(What::Word)
            &&& spec_example_at(text, 3) == Some(What::Word)
            &&& spec_example_at(text, 7) == Some(What::Word)
            &&& spec_example_at(text, 11) == Some(What::Markup)
            &&& spec_example_at(text, 16) == Some(What::Word)
        }),
        // `<x=> b<x y=""b><x y=z>b<//b`: a tag that ends before a value, an attribute
        // right behind one, a tag that ends with one, and what starts no tag.
        ({
            let text = seq![b'<', b'x', b'=', b'>', b' ', b'b', b'<', b'x', b' ', b'y', b'=', b'"']
                + seq![b'"', b'b', b'>', b'<', b'x', b' ', b'y', b'=', b'z', b'>', b'b'] + seq![
                b'<',
                b'/',
                b'/',
                b'b',
            ];
            &&& spec_example_at(text, 5) == Some(What::Word)
            &&& spec_example_at(text, 9) == Some(What::InTag)
            &&& spec_example_at(text, 13) == Some(What::Markup)
            &&& spec_example_at(text, 20) == Some(What::InTag)
            &&& spec_example_at(text, 22) == Some(What::Word)
            &&& spec_example_at(text, 26) == Some(What::Word)
        }),
        // `<ann b`: a name where that of a tag may stand.
        ({
            let text = seq![b'<', b'a', b'n', b'n', b' ', b'b'];
            &&& spec_example_at(text, 1) == Some(What::Name { index: 0 })
            &&& spec_example_at(text, 5) == Some(What::Markup)
        }),
        // `<xéanné b"z`: words before and behind a name in a tag's, and a tag that no `>`
        // ends.
        ({
            let text = seq![b'<', b'x', 0xC3u8, 0xA9u8, b'a', b'n', b'n', 0xC3u8, 0xA9u8, b' ']
                + seq![b'b', b'"', b'z'];
            &&& spec_example_at(text, 1) == Some(What::InTag)
            &&& spec_example_at(text, 4) == Some(What::Name { index: 0 })
            &&& spec_example_at(text, 7) == Some(What::InTag)
            &&& spec_example_at(text, 10) == Some(What::Markup)
            &&& spec_example_at(text, 12) == Some(What::InTag)
        }),
        // `<b` in a text that is no HTML.
        spec_example_plain(seq![b'<', b'b']) == seq![
            (0int, 1int, What::Shape),
            (1int, 2int, What::Word),
        ],
{
    hide(spec_pieces);
    hide(spec_starting);
    assert(({
        let text = seq![b'<', b'b', b' ', b'c', b'l', b'a', b's', b's', b'=', b'"', b'b', b'"']
            + seq![b'>', b'b'];
        &&& spec_example_at(text, 1) == Some(What::Markup)
        &&& spec_example_at(text, 3) == Some(What::Markup)
        &&& spec_example_at(text, 10) == Some(What::InTag)
        &&& spec_example_at(text, 13) == Some(What::Word)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'B', b' ', b'x', b'=', b'\'', b'"', b'>', b'b', b'\'', b' '] + seq![
            b'b',
            b'=',
            b'b',
            b' ',
            b'b',
            b'>',
        ];
        &&& spec_example_at(text, 1) == Some(What::Markup)
        &&& spec_example_at(text, 3) == Some(What::InTag)
        &&& spec_example_at(text, 8) == Some(What::InTag)
        &&& spec_example_at(text, 11) == Some(What::Markup)
        &&& spec_example_at(text, 13) == Some(What::InTag)
        &&& spec_example_at(text, 15) == Some(What::Markup)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'x', b' ', b'=', b' ', b'b', b' ', b'b', b'/', b'>', b'<', b'/']
            + seq![b'b', b'>'];
        &&& spec_example_at(text, 1) == Some(What::InTag)
        &&& spec_example_at(text, 5) == Some(What::InTag)
        &&& spec_example_at(text, 7) == Some(What::Markup)
        &&& spec_example_at(text, 12) == Some(What::Markup)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'3', b' ', b'b', b' ', b'<', b' ', b'b', b' ', b'<', b'<', b'b']
            + seq![b'>', b'<', b'/', b' ', b'b'];
        &&& spec_example_at(text, 1) == Some(What::Word)
        &&& spec_example_at(text, 3) == Some(What::Word)
        &&& spec_example_at(text, 7) == Some(What::Word)
        &&& spec_example_at(text, 11) == Some(What::Markup)
        &&& spec_example_at(text, 16) == Some(What::Word)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'x', b'=', b'>', b' ', b'b', b'<', b'x', b' ', b'y', b'=', b'"']
            + seq![b'"', b'b', b'>', b'<', b'x', b' ', b'y', b'=', b'z', b'>', b'b'] + seq![
            b'<',
            b'/',
            b'/',
            b'b',
        ];
        &&& spec_example_at(text, 5) == Some(What::Word)
        &&& spec_example_at(text, 9) == Some(What::InTag)
        &&& spec_example_at(text, 13) == Some(What::Markup)
        &&& spec_example_at(text, 20) == Some(What::InTag)
        &&& spec_example_at(text, 22) == Some(What::Word)
        &&& spec_example_at(text, 26) == Some(What::Word)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'a', b'n', b'n', b' ', b'b'];
        &&& spec_example_at(text, 1) == Some(What::Name { index: 0 })
        &&& spec_example_at(text, 5) == Some(What::Markup)
    })) by (compute_only);
    assert(({
        let text = seq![b'<', b'x', 0xC3u8, 0xA9u8, b'a', b'n', b'n', 0xC3u8, 0xA9u8, b' '] + seq![
            b'b',
            b'"',
            b'z',
        ];
        &&& spec_example_at(text, 1) == Some(What::InTag)
        &&& spec_example_at(text, 4) == Some(What::Name { index: 0 })
        &&& spec_example_at(text, 7) == Some(What::InTag)
        &&& spec_example_at(text, 10) == Some(What::Markup)
        &&& spec_example_at(text, 12) == Some(What::InTag)
    })) by (compute_only);
    assert(spec_example_plain(seq![b'<', b'b']) == seq![
        (0int, 1int, What::Shape),
        (1int, 2int, What::Word),
    ]) by (compute_only);
}

/// RC-7. Nothing in a quoted value is the name of a tag or an attribute, however
/// long the value is and whatever stands in it: none from behind the first
/// quotation mark up to the second. And all of it lies in the tag.
pub proof fn lemma_rc7_no_name_in_a_quoted_value(text: Seq<u8>, equals: int, at: int)
    requires
        0 <= equals,
        equals + 1 < at <= text.len(),
        spec_place(text, equals) == Place::Tag,
        text[equals] == b'=',
        text[equals + 1] == b'"' || text[equals + 1] == b'\'',
        forall|k: int| equals + 1 < k < at ==> #[trigger] text[k] != text[equals + 1],
    ensures
        !spec_name_place(text, at),
        at < text.len() ==> spec_in_tag(text, at),
{
    lemma_in_a_quoted_value(text, equals, at);
}

/// RC-7. In a tag that starts in text, an attribute's name may stand anywhere up to
/// the first `=` or `>`, and all of that lies in the tag.
pub proof fn lemma_rc7_names_in_a_tag(text: Seq<u8>, open: int, at: int)
    requires
        0 <= open,
        open + 1 < at <= text.len(),
        spec_place(text, open) == Place::Text,
        text[open] == b'<',
        b'a' <= text[open + 1] <= b'z' || b'A' <= text[open + 1] <= b'Z',
        forall|k: int| open < k < at ==> #[trigger] text[k] != b'=' && text[k] != b'>',
    ensures
        spec_name_place(text, at),
        at < text.len() && text[at] != b'>' ==> spec_in_tag(text, at),
{
    lemma_in_a_tag(text, open, at);
}

/// RC-11. Only what lies between the two times counts: where that is the same, so is
/// the answer, whenever the event was sent.
pub proof fn lemma_rc11_only_the_difference_counts(
    base: int,
    time: int,
    other_base: int,
    other_time: int,
)
    requires
        time - base == other_time - other_base,
    ensures
        spec_distance(base, time) == spec_distance(other_base, other_time),
{
}

/// RC-11. Before and after are told alike: with the two times exchanged only the
/// direction changes.
pub proof fn lemma_rc11_the_other_way_round(base: int, time: int)
    ensures
        spec_distance(time, base) == match spec_distance(base, time) {
            Distance::Same => Distance::Same,
            Distance::After { seconds } => Distance::Before { seconds },
            Distance::Before { seconds } => Distance::After { seconds },
            Distance::LongAfter => Distance::LongBefore,
            Distance::LongBefore => Distance::LongAfter,
        },
{
}

/// RC-11, in values: times around an event of 1,700,000,000,000.
pub proof fn lemma_rc11_times_in_values()
    ensures
        spec_distance(1_700_000_000_000, 1_700_000_000_000) == Distance::Same,
        // Less than a second, also where the clock's second is another one.
        spec_distance(1_700_000_000_000, 1_700_000_000_999) == Distance::Same,
        spec_distance(1_700_000_000_000, 1_699_999_999_001) == Distance::Same,
        // Rounded towards zero, on both sides.
        spec_distance(1_700_000_000_000, 1_700_000_001_000) == (Distance::After { seconds: 1 }),
        spec_distance(1_700_000_000_000, 1_700_000_001_999) == (Distance::After { seconds: 1 }),
        spec_distance(1_700_000_000_000, 1_699_999_999_000) == (Distance::Before { seconds: 1 }),
        spec_distance(1_700_000_000_000, 1_699_999_998_001) == (Distance::Before { seconds: 1 }),
        spec_distance(1_700_000_000_000, 1_700_000_035_400) == (Distance::After { seconds: 35 }),
        // 366 days, and a millisecond more.
        spec_distance(1_700_000_000_000, 1_731_622_400_000) == (Distance::After {
            seconds: 31_622_400,
        }),
        spec_distance(1_700_000_000_000, 1_731_622_400_001) == Distance::LongAfter,
        spec_distance(1_700_000_000_000, 1_668_377_600_000) == (Distance::Before {
            seconds: 31_622_400,
        }),
        spec_distance(1_700_000_000_000, 1_668_377_599_999) == Distance::LongBefore,
        // A client that writes 0, seconds, or microseconds.
        spec_distance(1_700_000_000_000, 0) == Distance::LongBefore,
        spec_distance(1_700_000_000_000, 1_700_000_000) == Distance::LongBefore,
        spec_distance(1_700_000_000_000, 1_700_000_000_000_000) == Distance::LongAfter,
        // The largest number on either side.
        spec_distance(0, 0xFFFF_FFFF_FFFF_FFFF) == Distance::LongAfter,
        spec_distance(0xFFFF_FFFF_FFFF_FFFF, 0) == Distance::LongBefore,
{
}

/// RC-12, by what is copied: a word stays only if the user asked for the text, every
/// name to hide was listed, and it stands in a text that people write. A name never
/// does.
pub proof fn lemma_rc12_what_it_keeps(asked: bool, all_listed: bool, treat: Treat, index: usize)
    ensures
        spec_stays(What::Word, treat, spec_text_stays(asked, all_listed)) <==> asked && all_listed
            && (treat == Treat::Text || treat == Treat::Html),
        !spec_stays(What::Name { index }, treat, spec_text_stays(asked, all_listed)),
{
}

} // verus!
