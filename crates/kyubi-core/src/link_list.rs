// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The edit of the user's `mimeapps.list` that puts Kyubi among the programs for a
//! kind of link, the one that takes it out again, and whether a file names another
//! program for it.
//!
//! Component 141 of [verification.md](../../../docs/verification.md),
//! properties KL-24, KL-25 and KL-20 (D712).
//!
//! The file is the user's and holds what other programs and the user chose for every
//! kind of file, so an answer is an edit of one line at most, or of lines at the end,
//! and [`edited`] does it. The shell cuts the text at each `\n` and joins the lines
//! with it again, so each byte of the others stays as it was.
//!
//! What a line names is read as `GLib` does it (`gkeyfile.c`, main branch, read
//! 2026-12-25): the value begins after its leading blanks, one `\r` at the line's very
//! end is no part of it, it is cut at every `;` that no backslash takes the meaning of,
//! and nothing is trimmed from a piece.
use crate::link_registration::Entry;
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// The name of Kyubi's desktop file, as the lists have it.
pub const DESKTOP_FILE: &str = "kyubi-links.desktop";

/// KL-24. The scheme whose links are meant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkScheme {
    /// `matrix:`.
    Matrix,
    /// `kyubi:`.
    Kyubi,
}

/// KL-24. Which of the file's lists is meant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkList {
    /// The programs that the user can choose from: `[Added Associations]`.
    Added,
    /// The programs that open the links, the first that is there: `[Default Applications]`.
    Default,
}

/// KL-24. What to do with the file's lines.
pub enum ListEdit {
    /// Nothing.
    Keep,
    /// Put this line in the place of the one at `at`.
    Replace {
        /// The place, from 0.
        at: usize,
        /// The new line.
        line: String,
    },
    /// Put this line before the one at `at`, or after the last.
    Insert {
        /// The place that it gets, from 0.
        at: usize,
        /// The new line.
        line: String,
    },
    /// Put these two lines after the last one, and an empty one after them.
    Append {
        /// The group's header.
        header: String,
        /// The line in the group.
        line: String,
    },
    /// Take the line at `at` out.
    Remove {
        /// The place, from 0.
        at: usize,
    },
}

/// The lines of a file as spec values.
pub open spec fn spec_lines(lines: Seq<&str>) -> Seq<Seq<char>> {
    Seq::new(lines.len(), |k: int| lines[k]@)
}

/// KL-24. The lines after an edit. Every line that it does not name stays, in its
/// order. One that names a place that is not there changes nothing.
pub open spec fn spec_edited(lines: Seq<Seq<char>>, edit: ListEdit) -> Seq<Seq<char>> {
    match edit {
        ListEdit::Keep => lines,
        ListEdit::Replace { at, line } => if at < lines.len() {
            lines.update(at as int, line@)
        } else {
            lines
        },
        ListEdit::Insert { at, line } => if at <= lines.len() {
            lines.insert(at as int, line@)
        } else {
            lines
        },
        ListEdit::Append { header, line } => lines + seq![header@, line@, Seq::empty()],
        ListEdit::Remove { at } => if at < lines.len() {
            lines.remove(at as int)
        } else {
            lines
        },
    }
}

/// KL-24. A space, a tab, a carriage return, a vertical tab or a form feed: what `GLib`'s
/// `g_ascii_isspace` passes over, but for the line's end, which no line holds.
pub open spec fn spec_blank(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\r' || c == '\u{B}' || c == '\u{C}'
}

/// KL-24. A text without the blanks around it.
pub open spec fn spec_trim(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() == 0 {
        text
    } else if spec_blank(text[0]) {
        spec_trim(text.skip(1))
    } else if spec_blank(text.last()) {
        spec_trim(text.drop_last())
    } else {
        text
    }
}

/// KL-24. A text without the blanks before it.
pub open spec fn spec_after_blanks(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && spec_blank(text[0]) {
        spec_after_blanks(text.skip(1))
    } else {
        text
    }
}

/// KL-24. A text cut at every `at`: one piece more than there are such characters.
pub open spec fn spec_cut(text: Seq<char>, at: char) -> Seq<Seq<char>>
    decreases text.len(),
{
    if text.len() == 0 {
        seq![Seq::empty()]
    } else {
        let before = spec_cut(text.drop_last(), at);
        if text.last() == at {
            before.push(Seq::empty())
        } else {
            before.drop_last().push(before.last().push(text.last()))
        }
    }
}

/// A text that does not hold the character is cut to one piece.
pub(crate) proof fn lemma_cut_whole(text: Seq<char>, at: char)
    requires
        !text.contains(at),
    ensures
        spec_cut(text, at) == seq![text],
    decreases text.len(),
{
    if text.len() == 0 {
        assert(text =~= Seq::empty());
    } else {
        let short = text.drop_last();
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] short[k] != at by {
            assert(short[k] == text[k]);
        }
        lemma_cut_whole(short, at);
        assert(text[text.len() - 1] != at);
        assert(short.push(text.last()) =~= text);
        assert(seq![short].drop_last().push(text) =~= seq![text]);
    }
}

/// Two texts with the character between them are cut to the pieces of the one and then of
/// the other.
pub(crate) proof fn lemma_cut_joined(one: Seq<char>, other: Seq<char>, at: char)
    ensures
        spec_cut(one.push(at) + other, at) == spec_cut(one, at) + spec_cut(other, at),
        spec_cut(other, at).len() > 0,
    decreases other.len(),
{
    let whole = one.push(at) + other;
    if other.len() == 0 {
        assert(whole.drop_last() =~= one);
        assert(spec_cut(one, at).push(Seq::empty()) =~= spec_cut(one, at) + seq![Seq::empty()]);
    } else {
        let short = other.drop_last();
        lemma_cut_joined(one, short, at);
        assert(whole.drop_last() =~= one.push(at) + short);
        assert(spec_cut(whole, at) =~= spec_cut(one, at) + spec_cut(other, at));
    }
}

/// The characters of a text.
pub(crate) fn characters(text: &str) -> (chars: Vec<char>)
    ensures
        chars@ == text@,
{
    let mut chars: Vec<char> = Vec::new();
    for c in it: text.chars()
        invariant
            it.seq() == text@,
            chars@ == text@.take(it.index()),
    {
        chars.push(c);
    }
    chars
}

/// Whether `part` stands at the place `at` of a text.
pub(crate) fn stands_at(text: &[char], at: usize, part: &[char]) -> (stands: bool)
    ensures
        stands <==> at + part@.len() <= text@.len() && text@.subrange(at as int, at + part@.len())
            == part@,
{
    if at > text.len() || part.len() > text.len() - at {
        return false;
    }
    let mut k: usize = 0;
    while k < part.len()
        invariant
            k <= part@.len(),
            at + part@.len() <= text@.len() <= usize::MAX,
            forall|j: int| 0 <= j < k ==> text@[at + j] == #[trigger] part@[j],
        decreases part@.len() - k,
    {
        if text[at + k] != part[k] {
            assert(text@.subrange(at as int, at + part@.len())[k as int] != part@[k as int]);
            return false;
        }
        k += 1;
    }
    assert(text@.subrange(at as int, at + part@.len()) =~= part@);
    true
}

/// KL-24. Whether a text ends with a backslash that takes the meaning of the character
/// after it away: one that no other takes the meaning of.
pub open spec fn spec_escapes(text: Seq<char>) -> bool
    decreases text.len(),
{
    text.len() > 0 && text.last() == '\\' && !spec_escapes(text.drop_last())
}

/// KL-24. A value cut at every `;` that no backslash takes the meaning of, each piece as
/// it stands there.
pub open spec fn spec_pieces(value: Seq<char>) -> Seq<Seq<char>>
    decreases value.len(),
{
    if value.len() == 0 {
        seq![Seq::empty()]
    } else {
        let before = spec_pieces(value.drop_last());
        if value.last() == ';' && !spec_escapes(value.drop_last()) {
            before.push(Seq::empty())
        } else {
            before.drop_last().push(before.last().push(value.last()))
        }
    }
}

/// KL-24. Pieces joined with `;` between them.
pub open spec fn spec_join(pieces: Seq<Seq<char>>) -> Seq<char>
    decreases pieces.len(),
{
    if pieces.len() == 0 {
        Seq::empty()
    } else if pieces.len() == 1 {
        pieces[0]
    } else {
        spec_join(pieces.drop_last()) + seq![';'] + pieces.last()
    }
}

/// KL-24. The header of a list's group.
pub open spec fn spec_header(list: LinkList) -> Seq<char> {
    match list {
        LinkList::Added => "[Added Associations]"@,
        LinkList::Default => "[Default Applications]"@,
    }
}

/// KL-24. The key of a scheme in every list, and its name as a type.
pub open spec fn spec_key(scheme: LinkScheme) -> Seq<char> {
    match scheme {
        LinkScheme::Matrix => "x-scheme-handler/matrix"@,
        LinkScheme::Kyubi => "x-scheme-handler/kyubi"@,
    }
}

/// KL-24. What a line ends with that is no part of it: one `\r`, or nothing.
pub open spec fn spec_line_end(line: Seq<char>) -> Seq<char> {
    if line.len() > 0 && line.last() == '\r' {
        "\r"@
    } else {
        ""@
    }
}

/// KL-24. A line without what it ends with.
pub open spec fn spec_line_body(line: Seq<char>) -> Seq<char> {
    line.take(line.len() - spec_line_end(line).len())
}

/// KL-24. How many characters of a line stand before its value: those up to its first
/// `=`, that one, and the blanks after it.
pub open spec fn spec_value_at(line: Seq<char>) -> int {
    let rest = spec_line_body(line).skip(spec_cut(line, '=')[0].len() as int + 1);
    spec_line_body(line).len() - spec_after_blanks(rest).len()
}

/// KL-24. The value of a line that has a `=`.
pub open spec fn spec_line_value(line: Seq<char>) -> Seq<char> {
    spec_line_body(line).skip(spec_value_at(line))
}

/// KL-24. Whether one of the first `n` lines is a header, and the last such one is this
/// one.
pub open spec fn spec_in_group(lines: Seq<Seq<char>>, n: int, header: Seq<char>) -> bool
    decreases n,
{
    if n <= 0 {
        false
    } else {
        let line = spec_trim(lines[n - 1]);
        if line.len() > 0 && line[0] == '[' {
            line == header
        } else {
            spec_in_group(lines, n - 1, header)
        }
    }
}

/// KL-24. Whether the line at `k` says what a group has for a key.
pub open spec fn spec_is_entry(
    lines: Seq<Seq<char>>,
    k: int,
    header: Seq<char>,
    key: Seq<char>,
) -> bool {
    &&& spec_in_group(lines, k, header)
    &&& lines[k].contains('=')
    &&& spec_trim(spec_cut(lines[k], '=')[0]) == key
}

/// KL-24. The place of the line that counts for a group and a key among the first `n`:
/// the last one that says it.
pub open spec fn spec_entry(
    lines: Seq<Seq<char>>,
    n: int,
    header: Seq<char>,
    key: Seq<char>,
) -> Option<int>
    decreases n,
{
    if n <= 0 {
        None
    } else if spec_is_entry(lines, n - 1, header, key) {
        Some(n - 1)
    } else {
        spec_entry(lines, n - 1, header, key)
    }
}

/// KL-24. Whether a piece of a value names anything: it is not only blanks.
pub open spec fn spec_says_something(piece: Seq<char>) -> bool {
    spec_trim(piece).len() > 0
}

/// KL-24. What a line names, in order, each as it stands there.
pub open spec fn spec_named(line: Seq<char>) -> Seq<Seq<char>> {
    spec_pieces(spec_line_value(line)).filter(|piece: Seq<char>| spec_says_something(piece))
}

/// KL-24. What a file has under a header for a key, in order: for a list and the key of
/// a scheme the programs.
pub open spec fn spec_programs(lines: Seq<Seq<char>>, header: Seq<char>, key: Seq<char>) -> Seq<
    Seq<char>,
> {
    match spec_entry(lines, lines.len() as int, header, key) {
        Some(k) => spec_named(lines[k]),
        None => Seq::empty(),
    }
}

/// KL-24. Programs without Kyubi.
pub open spec fn spec_others(programs: Seq<Seq<char>>) -> Seq<Seq<char>> {
    programs.filter(|name: Seq<char>| name != DESKTOP_FILE@)
}

/// KL-24. Whether every other header and key has what it had.
pub open spec fn spec_rest_stays(
    before: Seq<Seq<char>>,
    after: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
) -> bool {
    forall|header: Seq<char>, key: Seq<char>|
        header != spec_header(list) || key != spec_key(scheme) ==> #[trigger] spec_programs(
            after,
            header,
            key,
        ) == spec_programs(before, header, key)
}

/// KL-24. Whether an edit puts Kyubi among the programs of a list for a scheme, and does
/// nothing else.
pub open spec fn spec_puts_in(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
) -> bool {
    let kyubi = DESKTOP_FILE@;
    let programs = spec_programs(lines, spec_header(list), spec_key(scheme));
    let entry = spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme));
    let after = spec_edited(lines, edit);
    // A line whose last backslash would take the meaning of what is written after it. No
    // reader takes such a value, and nothing is written.
    let broken = entry matches Some(at) && spec_escapes(spec_line_value(lines[at]));
    // What the lists say then.
    &&& spec_programs(after, spec_header(list), spec_key(scheme)) == if programs.contains(kyubi)
        || broken {
        programs
    } else {
        programs.push(kyubi)
    }
    &&& spec_rest_stays(
        lines,
        after,
        list,
        scheme,
    )
    // How it is done, to the character.
    &&& match edit {
        ListEdit::Keep => programs.contains(kyubi) || broken,
        ListEdit::Replace { at, line } => {
            let value = spec_line_value(lines[at as int]);
            &&& entry == Some(at as int)
            &&& line@ == spec_line_body(lines[at as int]) + (if value.len() == 0 || value.last()
                == ';' && !spec_escapes(value.drop_last()) {
                ""@
            } else {
                ";"@
            }) + kyubi + ";"@ + spec_line_end(lines[at as int])
        },
        ListEdit::Insert { at, line } => {
            &&& entry is None
            &&& 0 < at <= lines.len()
            &&& spec_trim(lines[at - 1]) == spec_header(list)
            &&& forall|k: int|
                at <= k < lines.len() ==> spec_trim(#[trigger] lines[k]) != spec_header(list)
            &&& line@ == spec_key(scheme) + "="@ + kyubi + ";"@
        },
        ListEdit::Append { header, line } => {
            &&& forall|k: int|
                0 <= k < lines.len() ==> spec_trim(#[trigger] lines[k]) != spec_header(list)
            &&& header@ == spec_header(list)
            &&& line@ == spec_key(scheme) + "="@ + kyubi + ";"@
        },
        ListEdit::Remove { .. } => false,
    }
}

/// KL-24. A value without Kyubi. Its other pieces stay as they are, and the `;` around
/// Kyubi go but for one, where a piece would else be read in another way: one behind the
/// last piece, whose end would be the line's, and one before a first piece that begins
/// with a blank, which would be passed over.
pub open spec fn spec_value_without(value: Seq<char>) -> Seq<char> {
    let pieces = spec_pieces(value);
    let kept = spec_others(pieces);
    let left = if pieces.last() == DESKTOP_FILE@ {
        kept.push(Seq::empty())
    } else {
        kept
    };
    (if left[0].len() > 0 && spec_blank(left[0][0]) {
        ";"@
    } else {
        ""@
    }) + spec_join(left)
}

/// KL-24. Whether an edit takes Kyubi out of the programs of a list for a scheme, and
/// does nothing else.
pub open spec fn spec_takes_out(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
) -> bool {
    let kyubi = DESKTOP_FILE@;
    let programs = spec_programs(lines, spec_header(list), spec_key(scheme));
    let entry = spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme));
    let after = spec_edited(lines, edit);
    // Whether the line would name no program, and an earlier one that does not count now
    // would not come to count without it.
    let goes = entry matches Some(at) && spec_others(programs).len() == 0 && spec_entry(
        lines,
        at,
        spec_header(list),
        spec_key(scheme),
    ) is None;
    // What the lists say then.
    &&& spec_programs(after, spec_header(list), spec_key(scheme)) == spec_others(programs)
    &&& spec_rest_stays(
        lines,
        after,
        list,
        scheme,
    )
    // How it is done, to the character.
    &&& match edit {
        ListEdit::Keep => !programs.contains(kyubi),
        ListEdit::Remove { at } => { programs.contains(kyubi) && entry == Some(at as int) && goes },
        ListEdit::Replace { at, line } => {
            let old = lines[at as int];
            &&& programs.contains(kyubi) && entry == Some(at as int) && !goes
            &&& line@ == old.take(spec_value_at(old)) + spec_value_without(spec_line_value(old))
                + spec_line_end(old)
        },
        _ => false,
    }
}

/// Says whether Kyubi is among the programs that a list of the user's `mimeapps.list`
/// has for a scheme, as [`crate::link_registration::register_scheme`] asks it: of
/// [`LinkList::Added`] for `choice`, and of [`LinkList::Default`] for `opener`. The name
/// in the list is Kyubi's alone (KL-22), so the answer is never that it is another's.
///
/// - KL-24: Kyubi is there exactly when the line that counts names it, as `GLib` reads it.
/// - KL-20: the function has no precondition and never panics.
pub fn listed(lines: &[&str], list: LinkList, scheme: LinkScheme) -> (entry: Entry)
    ensures
        entry is Right <==> spec_programs(
            spec_lines(lines@),
            spec_header(list),
            spec_key(scheme),
        ).contains(DESKTOP_FILE@),
        entry is Right || entry is Missing,
{
    let Some(at) = find(lines, list, scheme).entry else {
        return Entry::Missing;
    };
    let line = characters(lines[at]);
    let pieces = pieces(value(&line));
    proof {
        lemma_entry(spec_lines(lines@), lines@.len() as int, spec_header(list), spec_key(scheme));
        lemma_kyubi();
        lemma_named(line@, DESKTOP_FILE@);
    }
    if holds_name(&pieces, &characters(DESKTOP_FILE)) {
        Entry::Right
    } else {
        Entry::Missing
    }
}

// KL-24. The place of the line that counts for a list and a scheme, and that of the
// last header of the list's group.
struct Found {
    entry: Option<usize>,
    header: Option<usize>,
}

// KL-24. Goes over the lines once, and finds both.
fn find(lines: &[&str], list: LinkList, scheme: LinkScheme) -> (found: Found)
    ensures
        ({
            let header = spec_header(list);
            &&& lines@.len() <= usize::MAX
            &&& found.entry is Some <==> spec_entry(
                spec_lines(lines@),
                lines@.len() as int,
                header,
                spec_key(scheme),
            ) is Some
            &&& found.entry matches Some(at) ==> spec_entry(
                spec_lines(lines@),
                lines@.len() as int,
                header,
                spec_key(scheme),
            ) == Some(at as int) && at < lines@.len()
            &&& spec_is_last(spec_lines(lines@), lines@.len() as int, header, found.header)
        }),
{
    let header = characters(header_of(list));
    let key = characters(key_of(scheme));
    let ghost texts = spec_lines(lines@);
    let mut found = Found { entry: None, header: None };
    let mut inside = false;
    let mut at: usize = 0;
    proof {
        lemma_header(list);
    }
    while at < lines.len()
        invariant
            at <= lines@.len(),
            texts == spec_lines(lines@),
            header@ == spec_header(list),
            header@.len() > 0 && header@[0] == '[',
            key@ == spec_key(scheme),
            inside == spec_in_group(texts, at as int, header@),
            found.entry is Some <==> spec_entry(texts, at as int, header@, key@) is Some,
            found.entry matches Some(k) ==> spec_entry(texts, at as int, header@, key@) == Some(
                k as int,
            ) && k < at,
            spec_is_last(texts, at as int, header@, found.header),
        decreases lines@.len() - at,
    {
        let line = characters(lines[at]);
        assert(texts[at as int] == line@);
        if inside && says_key(&line, &key) {
            found.entry = Some(at);
        }
        let trimmed = trimmed(&line);
        if !trimmed.is_empty() && trimmed[0] == '[' {
            inside = same_characters(trimmed, &header);
            if inside {
                found.header = Some(at);
            }
        }
        at += 1;
    }
    found
}

// Whether the last of the first `n` lines that is this header is the one at `at`, or
// none is.
spec fn spec_is_last(lines: Seq<Seq<char>>, n: int, header: Seq<char>, at: Option<usize>) -> bool {
    match at {
        Some(at) => at < n && spec_trim(lines[at as int]) == header && forall|k: int|
            at < k < n ==> spec_trim(#[trigger] lines[k]) != header,
        None => forall|k: int| 0 <= k < n ==> spec_trim(#[trigger] lines[k]) != header,
    }
}

// KL-24. The header of a list's group.
fn header_of(list: LinkList) -> (header: &'static str)
    ensures
        header@ == spec_header(list),
{
    match list {
        LinkList::Added => "[Added Associations]",
        LinkList::Default => "[Default Applications]",
    }
}

// KL-24. The key of a scheme.
fn key_of(scheme: LinkScheme) -> (key: &'static str)
    ensures
        key@ == spec_key(scheme),
{
    match scheme {
        LinkScheme::Matrix => "x-scheme-handler/matrix",
        LinkScheme::Kyubi => "x-scheme-handler/kyubi",
    }
}

// Whether a character is one that `GLib` passes over.
fn blank(c: char) -> (is: bool)
    ensures
        is == spec_blank(c),
{
    matches!(c, ' ' | '\t' | '\r' | '\u{B}' | '\u{C}')
}

// A text without the blanks around it.
fn trimmed(text: &[char]) -> (trimmed: &[char])
    ensures
        trimmed@ == spec_trim(text@),
{
    let mut from: usize = 0;
    let mut to = text.len();
    assert(text@.subrange(0, to as int) =~= text@);
    while from < to && blank(text[from])
        invariant
            from <= to == text@.len(),
            spec_trim(text@) == spec_trim(text@.subrange(from as int, to as int)),
        decreases to - from,
    {
        assert(text@.subrange(from as int, to as int).skip(1) =~= text@.subrange(
            from + 1,
            to as int,
        ));
        from += 1;
    }
    while from < to && blank(text[to - 1])
        invariant
            from <= to <= text@.len(),
            from < to ==> !spec_blank(text@[from as int]),
            spec_trim(text@) == spec_trim(text@.subrange(from as int, to as int)),
        decreases to - from,
    {
        assert(text@.subrange(from as int, to as int).drop_last() =~= text@.subrange(
            from as int,
            to - 1,
        ));
        to -= 1;
    }
    slice_subrange(text, from, to)
}

// Whether two texts are the same.
fn same_characters(one: &[char], other: &[char]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    let same = one.len() == other.len() && stands_at(one, 0, other);
    assert(one@.subrange(0, one@.len() as int) =~= one@);
    same
}

// KL-24. The place of the first `=` of a line.
fn first_equals(line: &[char]) -> (at: Option<usize>)
    ensures
        at is Some <==> line@.contains('='),
        at matches Some(at) ==> spec_first_equals(line@, at as int),
{
    let mut at: usize = 0;
    while at < line.len()
        invariant
            at <= line@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] line@[k] != '=',
        decreases line@.len() - at,
    {
        if line[at] == '=' {
            return Some(at);
        }
        at += 1;
    }
    None
}

// KL-24. Whether a line has a value for a key, under whatever header it stands.
fn says_key(line: &[char], key: &[char]) -> (says: bool)
    ensures
        says == spec_says_key(line@, key@),
{
    match first_equals(line) {
        Some(at) => {
            proof {
                lemma_before_equals(line@, at as int);
            }
            same_characters(trimmed(slice_subrange(line, 0, at)), key)
        },
        None => false,
    }
}

// KL-24. The value of a line that has one.
fn value(line: &[char]) -> (value: &[char])
    ensures
        line@.contains('=') ==> value@ == spec_line_value(line@) && 0 < spec_value_at(line@)
            == line@.len() - value@.len() - spec_line_end(line@).len(),
{
    let to = value_end(line);
    let mut from = match first_equals(line) {
        Some(at) => at + 1,
        None => to,
    };
    let ghost start = from as int;
    let ghost body = spec_line_body(line@);
    proof {
        lemma_line_end(line@);
        if line@.contains('=') {
            lemma_before_equals(line@, start - 1);
        }
    }
    while from < to && blank(line[from])
        invariant
            start <= from <= to <= line@.len(),
            body == line@.take(to as int),
            spec_after_blanks(body.skip(start)) == spec_after_blanks(body.skip(from as int)),
        decreases to - from,
    {
        assert(body.skip(from as int).skip(1) =~= body.skip(from + 1));
        from += 1;
    }
    let value = slice_subrange(line, from, to);
    assert(value@ =~= body.skip(from as int));
    value
}

// The texts that slices hold.
spec fn spec_slices(slices: Seq<&[char]>) -> Seq<Seq<char>> {
    Seq::new(slices.len(), |k: int| slices[k]@)
}

// KL-24. The pieces of a value.
fn pieces(value: &[char]) -> (pieces: Vec<&[char]>)
    ensures
        spec_slices(pieces@) == spec_pieces(value@),
        pieces@.len() > 0,
{
    let mut pieces: Vec<&[char]> = Vec::new();
    let mut start: usize = 0;
    let mut escaped = false;
    let mut at: usize = 0;
    proof {
        assert(value@.subrange(0, 0) =~= Seq::empty());
        assert(value@.take(0) =~= Seq::empty());
        assert(spec_slices(pieces@).push(Seq::empty()) =~= seq![Seq::<char>::empty()]);
    }
    while at < value.len()
        invariant
            start <= at <= value@.len(),
            escaped == spec_escapes(value@.take(at as int)),
            spec_slices(pieces@).push(value@.subrange(start as int, at as int)) == spec_pieces(
                value@.take(at as int),
            ),
        decreases value@.len() - at,
    {
        let c = value[at];
        let ghost before = spec_slices(pieces@);
        let ghost piece = value@.subrange(start as int, at as int);
        proof {
            assert(value@.take(at + 1).drop_last() =~= value@.take(at as int));
            assert(before.push(piece).drop_last() =~= before);
            assert(value@.subrange(start as int, at + 1) =~= piece.push(c));
        }
        if c == ';' && !escaped {
            pieces.push(slice_subrange(value, start, at));
            start = at + 1;
            assert(spec_slices(pieces@) =~= before.push(piece));
            assert(value@.subrange(at + 1, at + 1) =~= Seq::empty());
        }
        escaped = c == '\\' && !escaped;
        at += 1;
    }
    let ghost before = spec_slices(pieces@);
    pieces.push(slice_subrange(value, start, at));
    proof {
        assert(value@.take(at as int) =~= value@);
        assert(spec_slices(pieces@) =~= before.push(value@.subrange(start as int, at as int)));
    }
    pieces
}

// Whether a name is one of the pieces.
fn holds_name(pieces: &[&[char]], name: &[char]) -> (holds: bool)
    ensures
        holds == spec_slices(pieces@).contains(name@),
{
    let mut at: usize = 0;
    while at < pieces.len()
        invariant
            at <= pieces@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] pieces@[k])@ != name@,
        decreases pieces@.len() - at,
    {
        if same_characters(pieces[at], name) {
            assert(spec_slices(pieces@)[at as int] == name@);
            return true;
        }
        at += 1;
    }
    false
}

// Whether each piece is this name, or only blanks.
fn holds_no_other(pieces: &[&[char]], name: &[char]) -> (none: bool)
    ensures
        none == spec_no_other(spec_slices(pieces@), name@),
{
    let mut at: usize = 0;
    while at < pieces.len()
        invariant
            at <= pieces@.len(),
            forall|k: int|
                0 <= k < at ==> !spec_says_something(#[trigger] spec_slices(pieces@)[k])
                    || spec_slices(pieces@)[k] == name@,
        decreases pieces@.len() - at,
    {
        let piece = pieces[at];
        assert(spec_slices(pieces@)[at as int] == piece@);
        if !trimmed(piece).is_empty() && !same_characters(piece, name) {
            return false;
        }
        at += 1;
    }
    true
}

spec fn spec_no_other(pieces: Seq<Seq<char>>, name: Seq<char>) -> bool {
    forall|k: int|
        0 <= k < pieces.len() ==> !spec_says_something(#[trigger] pieces[k]) || pieces[k] == name
}

// A text at the end of another.
fn push_characters(text: &mut String, more: &[char])
    ensures
        final(text)@ == old(text)@ + more@,
{
    let ghost before = text@;
    let mut at: usize = 0;
    while at < more.len()
        invariant
            at <= more@.len(),
            text@ == before + more@.take(at as int),
        decreases more@.len() - at,
    {
        text.push(more[at]);
        assert(before + more@.take(at + 1) =~= (before + more@.take(at as int)).push(
            more@[at as int],
        ));
        at += 1;
    }
    assert(more@.take(at as int) =~= more@);
}

/// Says how to put Kyubi among the programs that a list of the user's `mimeapps.list`
/// has for a scheme. `lines` are the file's, cut at each `\n`, or one empty line where
/// there is no file.
///
/// - KL-24: Kyubi becomes the last of the list's programs for that scheme. The others
///   stay, in their order, and so does what every other header and key has. Where Kyubi
///   is among them already, nothing is done. Else the line that counts gets Kyubi at
///   its end, before a `\r`, or, where there is none, a new line stands right after the
///   group's last header, or a new group at the end of the file. Every other line stays
///   byte for byte. A line that ends with a lone backslash is left, and Kyubi is not
///   put in; [`another_in_list`] says yes of such a file.
/// - KL-20: the function has no precondition and never panics.
pub fn put_in(lines: &[&str], list: LinkList, scheme: LinkScheme) -> (edit: ListEdit)
    ensures
        spec_puts_in(spec_lines(lines@), list, scheme, edit),
{
    let ghost texts = spec_lines(lines@);
    let found = find(lines, list, scheme);
    proof {
        lemma_entry(texts, lines@.len() as int, spec_header(list), spec_key(scheme));
    }
    let Some(at) = found.entry else {
        let line = own_line(scheme);
        let edit = match found.header {
            Some(at) => ListEdit::Insert { at: at + 1, line },
            None => ListEdit::Append { header: header_of(list).to_owned(), line },
        };
        proof {
            if found.header is Some {
                lemma_put_inserts(texts, list, scheme, edit);
            } else {
                assert forall|h: Seq<char>, k: Seq<char>| #[trigger]
                    spec_programs(spec_edited(texts, edit), h, k) == if h == spec_header(list) && k
                        == spec_key(scheme) {
                        spec_programs(texts, h, k).push(DESKTOP_FILE@)
                    } else {
                        spec_programs(texts, h, k)
                    } by {
                    lemma_appended(texts, list, scheme, h, k);
                }
                lemma_appended(texts, list, scheme, Seq::empty(), Seq::empty());
            }
        }
        return edit;
    };
    let old = characters(lines[at]);
    let value = value(&old);
    let pieces = pieces(value);
    proof {
        lemma_kyubi();
        lemma_named(old@, DESKTOP_FILE@);
    }
    if holds_name(&pieces, &characters(DESKTOP_FILE)) || escapes(value) {
        return ListEdit::Keep;
    }
    let line = longer_line(&old, pieces[pieces.len() - 1].is_empty());
    proof {
        assert(spec_slices(pieces@).last() == pieces@.last()@);
        lemma_longer_line(old@, line@);
        lemma_put_replaces(texts, list, scheme, at as int, line@);
    }
    ListEdit::Replace { at, line }
}

// KL-24. A line with Kyubi after the last of its pieces, which may be empty.
fn longer_line(old: &[char], last_is_empty: bool) -> (line: String)
    ensures
        line@ == spec_line_body(old@) + (if last_is_empty {
            ""@
        } else {
            ";"@
        }) + DESKTOP_FILE@ + ";"@ + spec_line_end(old@),
{
    let to = value_end(old);
    let mut line = String::new();
    push_characters(&mut line, slice_subrange(old, 0, to));
    if !last_is_empty {
        line.push(';');
    }
    line.push_str(DESKTOP_FILE);
    line.push(';');
    push_characters(&mut line, slice_subrange(old, to, old.len()));
    proof {
        reveal_strlit("");
        reveal_strlit(";");
        lemma_line_end(old@);
        assert(old@.skip(to as int) =~= spec_line_end(old@));
        assert(line@ =~= spec_line_body(old@) + (if last_is_empty {
            ""@
        } else {
            ";"@
        }) + DESKTOP_FILE@ + ";"@ + spec_line_end(old@));
    }
    line
}

// KL-24. Where a line's value ends.
fn value_end(line: &[char]) -> (at: usize)
    ensures
        at == spec_line_body(line@).len() == line@.len() - spec_line_end(line@).len(),
        line@.len() <= usize::MAX,
{
    proof {
        lemma_line_end(line@);
    }
    if !line.is_empty() && line[line.len() - 1] == '\r' {
        line.len() - 1
    } else {
        line.len()
    }
}

// Whether a text ends with a backslash that takes the meaning of what follows away.
fn escapes(text: &[char]) -> (escapes: bool)
    ensures
        escapes == spec_escapes(text@),
{
    let mut escapes = false;
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            escapes == spec_escapes(text@.take(at as int)),
        decreases text@.len() - at,
    {
        escapes = text[at] == '\\' && !escapes;
        at += 1;
        assert(text@.take(at as int).drop_last() =~= text@.take(at - 1));
    }
    assert(text@.take(at as int) =~= text@);
    escapes
}

// KL-24. The line of a list that names Kyubi alone.
fn own_line(scheme: LinkScheme) -> (line: String)
    ensures
        line@ == spec_own_line(scheme),
{
    let mut line = String::new();
    line.push_str(key_of(scheme));
    line.push('=');
    line.push_str(DESKTOP_FILE);
    line.push(';');
    proof {
        reveal_strlit("=");
        reveal_strlit(";");
        assert(line@ =~= spec_own_line(scheme));
    }
    line
}

/// Says how to take Kyubi out of the programs that a list of the user's
/// `mimeapps.list` has for a scheme.
///
/// - KL-24: the list has its other programs for that scheme, in their order, and every
///   other header and key has what it had. Where Kyubi is not among them, nothing is
///   done. Else it is cut out of the line that counts, whose other pieces stay byte for
///   byte, and a line that names no program then goes. Every other line stays byte for
///   byte.
/// - KL-20: the function has no precondition and never panics.
pub fn take_out(lines: &[&str], list: LinkList, scheme: LinkScheme) -> (edit: ListEdit)
    ensures
        spec_takes_out(spec_lines(lines@), list, scheme, edit),
{
    let ghost texts = spec_lines(lines@);
    let ghost header = spec_header(list);
    let ghost key = spec_key(scheme);
    proof {
        lemma_entry(texts, lines@.len() as int, header, key);
        lemma_others(spec_programs(texts, header, key));
        lemma_kyubi();
        if !spec_programs(texts, header, key).contains(DESKTOP_FILE@) {
            lemma_without_none(spec_programs(texts, header, key));
        }
    }
    let Some(at) = find(lines, list, scheme).entry else {
        return ListEdit::Keep;
    };
    let old = characters(lines[at]);
    let value = value(&old);
    let pieces = pieces(value);
    let kyubi = characters(DESKTOP_FILE);
    assert(texts[at as int] == old@ && spec_is_entry(texts, at as int, header, key));
    proof {
        lemma_named(old@, DESKTOP_FILE@);
        lemma_kept_without(spec_slices(pieces@));
    }
    if !holds_name(&pieces, &kyubi) {
        return ListEdit::Keep;
    }
    let before = slice_subrange(lines, 0, at);
    proof {
        assert(spec_lines(before@) =~= texts.take(at as int));
        lemma_entry_before(texts, spec_lines(before@), at as int, header, key);
    }
    if holds_no_other(&pieces, &kyubi) && find(before, list, scheme).entry.is_none() {
        proof {
            lemma_take_removes(texts, list, scheme, at as int);
            assert(spec_programs(texts.remove(at as int), header, key) =~= spec_others(
                spec_programs(texts, header, key),
            ));
        }
        return ListEdit::Remove { at };
    }
    let line = shorter_line(&old, value, &pieces);
    proof {
        lemma_shorter_line(old@);
        lemma_put_replaces(texts, list, scheme, at as int, line@);
    }
    ListEdit::Replace { at, line }
}

// KL-24. A line without Kyubi.
spec fn spec_shorter_line(old: Seq<char>) -> Seq<char> {
    old.take(spec_value_at(old)) + spec_value_without(spec_line_value(old)) + spec_line_end(old)
}

// KL-24. Writes a line without Kyubi. The value and its pieces are the line's.
fn shorter_line(old: &[char], value: &[char], pieces: &[&[char]]) -> (line: String)
    requires
        value@ == spec_line_value(old@),
        0 < spec_value_at(old@) == old@.len() - value@.len() - spec_line_end(old@).len(),
        spec_slices(pieces@) == spec_pieces(value@),
        pieces@.len() > 0,
    ensures
        line@ == spec_shorter_line(old@),
{
    let left = without(value, pieces, &characters(DESKTOP_FILE));
    let to = value_end(old);
    let mut line = String::new();
    push_characters(&mut line, slice_subrange(old, 0, to - value.len()));
    if !left[0].is_empty() && blank(left[0][0]) {
        line.push(';');
    }
    push_joined(&mut line, &left);
    push_characters(&mut line, slice_subrange(old, to, old.len()));
    proof {
        reveal_strlit("");
        reveal_strlit(";");
        lemma_line_end(old@);
        lemma_others(spec_slices(pieces@));
        assert(old@.skip(to as int) =~= spec_line_end(old@));
        assert(spec_slices(left@)[0] == left@[0]@);
        assert(line@ =~= spec_shorter_line(old@));
    }
    line
}

// KL-24. It says something for the same key, and names the others.
proof fn lemma_shorter_line(old: Seq<char>)
    requires
        old.contains('='),
    ensures
        forall|key: Seq<char>| #[trigger]
            spec_says_key(spec_shorter_line(old), key) == spec_says_key(old, key),
        spec_named(spec_shorter_line(old)) == spec_others(spec_named(old)),
{
    let value = spec_line_value(old);
    let less = spec_value_without(value);
    let equals = lemma_value(old);
    lemma_line_end(old);
    lemma_value_without(value);
    assert(value.len() > 0 ==> value.last() == spec_line_body(old).last());
    lemma_new_value(old, less);
    lemma_named(old, DESKTOP_FILE@);
    lemma_named(spec_shorter_line(old), DESKTOP_FILE@);
    lemma_others(spec_named(old));
}

// The entry among the first lines, asked of them alone.
proof fn lemma_entry_before(
    lines: Seq<Seq<char>>,
    before: Seq<Seq<char>>,
    n: int,
    header: Seq<char>,
    key: Seq<char>,
)
    requires
        n <= lines.len(),
        before == lines.take(n),
    ensures
        spec_entry(before, n, header, key) == spec_entry(lines, n, header, key),
{
    lemma_over_same(before, lines, n);
    assert forall|k: int| 0 <= k < n implies #[trigger] spec_is_entry(before, k, header, key)
        == spec_is_entry(lines, k, header, key) by {
        lemma_over(before, k);
        lemma_over(lines, k);
        assert(spec_over(before, k) == spec_over(lines, k));
    }
    lemma_entry_same(before, lines, n, header, key);
}

// KL-24. The pieces of a value but Kyubi, and an empty one at the end where Kyubi was
// the last.
fn without<'a>(value: &'a [char], pieces: &[&'a [char]], kyubi: &[char]) -> (left: Vec<&'a [char]>)
    requires
        pieces@.len() > 0,
        kyubi@ == DESKTOP_FILE@,
    ensures
        left@.len() > 0,
        spec_slices(left@) == if spec_slices(pieces@).last() == DESKTOP_FILE@ {
            spec_without(spec_slices(pieces@)).push(Seq::empty())
        } else {
            spec_without(spec_slices(pieces@))
        },
{
    let ghost texts = spec_slices(pieces@);
    let mut left: Vec<&'a [char]> = Vec::new();
    let mut last_is_kyubi = false;
    let mut at: usize = 0;
    assert(spec_slices(left@) =~= spec_without(texts.take(0)));
    while at < pieces.len()
        invariant
            at <= pieces@.len(),
            kyubi@ == DESKTOP_FILE@,
            texts == spec_slices(pieces@),
            at > 0 ==> last_is_kyubi == (texts[at - 1] == DESKTOP_FILE@),
            at > 0 && !last_is_kyubi ==> left@.len() > 0,
            spec_slices(left@) == spec_without(texts.take(at as int)),
        decreases pieces@.len() - at,
    {
        let piece = pieces[at];
        let ghost before = spec_slices(left@);
        last_is_kyubi = same_characters(piece, kyubi);
        if !last_is_kyubi {
            left.push(piece);
            assert(spec_slices(left@) =~= before.push(piece@));
        }
        at += 1;
        assert(texts.take(at as int).drop_last() =~= texts.take(at - 1));
    }
    assert(texts.take(at as int) =~= texts);
    if last_is_kyubi {
        let ghost before = spec_slices(left@);
        left.push(slice_subrange(value, 0, 0));
        assert(value@.subrange(0, 0) =~= Seq::empty());
        assert(spec_slices(left@) =~= before.push(Seq::empty()));
    }
    left
}

// Pieces at the end of a text, with `;` between them.
fn push_joined(text: &mut String, pieces: &[&[char]])
    ensures
        final(text)@ == old(text)@ + spec_join(spec_slices(pieces@)),
{
    let ghost before = text@;
    let ghost texts = spec_slices(pieces@);
    let mut at: usize = 0;
    assert(before + spec_join(texts.take(0)) =~= before);
    while at < pieces.len()
        invariant
            at <= pieces@.len(),
            texts == spec_slices(pieces@),
            text@ == before + spec_join(texts.take(at as int)),
        decreases pieces@.len() - at,
    {
        let ghost joined = spec_join(texts.take(at as int));
        if at > 0 {
            text.push(';');
        }
        push_characters(text, pieces[at]);
        proof {
            assert(texts.take(at + 1).drop_last() =~= texts.take(at as int));
            assert(texts.take(at + 1).last() == pieces@[at as int]@);
            assert(text@ =~= before + spec_join(texts.take(at + 1)));
        }
        at += 1;
    }
    assert(texts.take(at as int) =~= texts);
}

/// Does an edit: gives the file's new lines, which the shell joins with `\n`. For
/// [`ListEdit::Keep`] the shell writes nothing.
///
/// - KL-24: the lines are the old ones but for what the edit names. An edit that names
///   a place that is not there changes nothing; [`put_in`] and [`take_out`] give none
///   for the lines they were asked about.
/// - KL-20: the function has no precondition and never panics.
pub fn edited(lines: &[&str], edit: ListEdit) -> (after: Vec<String>)
    ensures
        after@.map_values(|line: String| line@) == spec_edited(spec_lines(lines@), edit),
        // KL-24, a second time, line by line.
        match edit {
            ListEdit::Keep => after@.len() == lines@.len() && forall|k: int|
                0 <= k < lines@.len() ==> (#[trigger] after@[k])@ == lines@[k]@,
            ListEdit::Replace { at, line } => at < lines@.len() ==> after@.len() == lines@.len()
                && after@[at as int]@ == line@ && forall|k: int|
                0 <= k < lines@.len() && k != at ==> (#[trigger] after@[k])@ == lines@[k]@,
            ListEdit::Insert { at, line } => at <= lines@.len() ==> after@.len() == lines@.len() + 1
                && after@[at as int]@ == line@ && forall|k: int|
                0 <= k <= lines@.len() && k != at ==> (#[trigger] after@[k])@ == lines@[if k < at {
                    k
                } else {
                    k - 1
                }]@,
            ListEdit::Append { header, line } => after@.len() == lines@.len() + 3
                && after@[lines@.len() as int]@ == header@ && after@[lines@.len() as int + 1]@
                == line@ && after@[lines@.len() as int + 2]@.len() == 0 && forall|k: int|
                0 <= k < lines@.len() ==> (#[trigger] after@[k])@ == lines@[k]@,
            ListEdit::Remove { at } => at < lines@.len() ==> after@.len() + 1 == lines@.len()
                && forall|k: int|
                0 <= k < after@.len() ==> (#[trigger] after@[k])@ == lines@[if k < at {
                    k
                } else {
                    k + 1
                }]@,
        },
{
    let ghost named = edit;
    let ghost texts = spec_lines(lines@);
    let mut after: Vec<String> = Vec::new();
    match edit {
        ListEdit::Replace { at, line } if at < lines.len() => {
            push_lines(&mut after, slice_subrange(lines, 0, at));
            after.push(line);
            push_lines(&mut after, slice_subrange(lines, at + 1, lines.len()));
        },
        ListEdit::Insert { at, line } if at <= lines.len() => {
            push_lines(&mut after, slice_subrange(lines, 0, at));
            after.push(line);
            push_lines(&mut after, slice_subrange(lines, at, lines.len()));
        },
        ListEdit::Append { header, line } => {
            push_lines(&mut after, lines);
            after.push(header);
            after.push(line);
            after.push(String::new());
        },
        ListEdit::Remove { at } if at < lines.len() => {
            push_lines(&mut after, slice_subrange(lines, 0, at));
            push_lines(&mut after, slice_subrange(lines, at + 1, lines.len()));
        },
        _ => push_lines(&mut after, lines),
    }
    assert(after@.map_values(|line: String| line@) =~= spec_edited(texts, named));
    after
}

// Lines at the end of others.
fn push_lines(after: &mut Vec<String>, lines: &[&str])
    ensures
        final(after)@.len() == old(after)@.len() + lines@.len(),
        forall|k: int| 0 <= k < old(after)@.len() ==> #[trigger] final(after)@[k] == old(after)@[k],
        forall|k: int|
            old(after)@.len() <= k < final(after)@.len() ==> (#[trigger] final(after)@[k])@
                == lines@[k - old(after)@.len()]@,
{
    let ghost before = after@;
    let mut at: usize = 0;
    while at < lines.len()
        invariant
            at <= lines@.len(),
            after@.len() == before.len() + at,
            forall|k: int| 0 <= k < before.len() ==> #[trigger] after@[k] == before[k],
            forall|k: int|
                before.len() <= k < after@.len() ==> (#[trigger] after@[k])@ == lines@[k
                    - before.len()]@,
        decreases lines@.len() - at,
    {
        after.push(lines[at].to_owned());
        at += 1;
    }
}

/// KL-25. A kind of file that names programs for links.
pub ghost enum NamingFile {
    /// `mimeapps.list` of the user, the system or one desktop, `defaults.list`, or
    /// `mimeinfo.cache`.
    List,
    /// A program's desktop file.
    Desktop,
}

/// KL-25. Whether what stands under a header of a list may name a program for a link.
pub open spec fn spec_naming_header(header: Seq<char>) -> bool {
    header == "[Default Applications]"@ || header == "[Added Associations]"@ || header
        == "[MIME Cache]"@
}

/// KL-25. Whether a line is a header beyond doubt, whose `]` stands at `at`: a text in
/// brackets from its first column on, with no other bracket, and after it only spaces
/// and tabs, and one `\r` at the line's very end. `GLib` and `xdg-mime` both take such a
/// line for a header. Of others only one of them may: `GLib` passes over a blank before
/// it, and `xdg-mime` does not.
pub open spec fn spec_header_to(line: Seq<char>, at: int) -> bool {
    &&& 1 <= at < line.len()
    &&& line[0] == '['
    &&& line[at] == ']'
    &&& forall|k: int| 1 <= k < at ==> #[trigger] line[k] != '[' && line[k] != ']'
    &&& forall|k: int|
        at < k < line.len() ==> #[trigger] line[k] == ' ' || line[k] == '\t' || line[k] == '\r' && k
            == line.len() - 1
}

/// KL-25. Whether a line is a header beyond doubt.
pub open spec fn spec_clear_header(line: Seq<char>) -> bool {
    exists|at: int| spec_header_to(line, at)
}

/// KL-25. Whether what stands after the first `n` lines of a list is beyond doubt under a
/// header that names no program: the last line that begins like a header, blanks before
/// it or not, is one, and another one than those that do. So before every header there
/// is doubt.
pub open spec fn spec_elsewhere(lines: Seq<Seq<char>>, n: int) -> bool
    decreases n,
{
    if n <= 0 {
        false
    } else {
        let line = spec_trim(lines[n - 1]);
        if line.len() > 0 && line[0] == '[' {
            spec_clear_header(lines[n - 1]) && !spec_naming_header(line)
        } else {
            spec_elsewhere(lines, n - 1)
        }
    }
}

/// KL-25. Whether `xdg-mime` (`check_mimeapps_list` of xdg-utils) looks for defaults after
/// the first `n` lines of a `mimeapps.list`: a line that begins with
/// `[Default Applications]`, whatever follows there, begins them, and any other one that
/// begins with `[` ends them.
pub open spec fn spec_xdg_defaults(lines: Seq<Seq<char>>, n: int) -> bool
    decreases n,
{
    if n <= 0 {
        false
    } else {
        let line = lines[n - 1];
        if line.len() > 0 && line[0] == '[' {
            "[Default Applications]"@.is_prefix_of(line)
        } else {
            spec_xdg_defaults(lines, n - 1)
        }
    }
}

/// KL-25. Whether a character can stand in a scheme's name (RFC 3986).
pub open spec fn spec_scheme_char(c: char) -> bool {
    'a' <= c <= 'z' || 'A' <= c <= 'Z' || '0' <= c <= '9' || c == '+' || c == '-' || c == '.'
}

/// KL-25. Whether a text holds a scheme's type anywhere, and not only the beginning of
/// another scheme's.
pub open spec fn spec_mentions(text: Seq<char>, scheme: LinkScheme) -> bool {
    let key = spec_key(scheme);
    exists|i: int|
        0 <= i <= text.len() - key.len() && #[trigger] text.subrange(i, i + key.len()) == key && (i
            + key.len() == text.len() || !spec_scheme_char(text[i + key.len()]))
}

/// KL-25. Whether a line is beyond doubt one that names Kyubi alone for a scheme, or
/// nobody.
pub open spec fn spec_only_kyubi(line: Seq<char>, scheme: LinkScheme) -> bool {
    &&& line.contains('=')
    &&& spec_trim(spec_cut(line, '=')[0]) == spec_key(scheme)
    &&& forall|k: int|
        0 <= k < spec_named(line).len() ==> #[trigger] spec_named(line)[k] == DESKTOP_FILE@
}

/// KL-25. Whether the line at `k` may name another program for a scheme: it holds the
/// scheme's type. In a desktop file that is all, whatever the line is and stands under,
/// as `xdg-mime` searches the whole file. In a list the line also is no remark, does not
/// stand elsewhere, and does not name Kyubi alone.
pub open spec fn spec_names_another(
    lines: Seq<Seq<char>>,
    k: int,
    file: NamingFile,
    scheme: LinkScheme,
) -> bool {
    &&& spec_mentions(lines[k], scheme)
    &&& file is Desktop || {
        &&& spec_trim(lines[k])[0] != '#'
        &&& !spec_elsewhere(lines, k)
        &&& !spec_only_kyubi(lines[k], scheme)
    }
}

// KL-25. The file that is meant, where only two kinds can be told apart.
spec fn spec_file(desktop: bool) -> NamingFile {
    if desktop {
        NamingFile::Desktop
    } else {
        NamingFile::List
    }
}

// KL-25. Whether a line of a file may name another program for a scheme.
fn another(lines: &[&str], desktop: bool, scheme: LinkScheme) -> (another: bool)
    ensures
        another <==> exists|k: int|
            0 <= k < lines@.len() && #[trigger] spec_names_another(
                spec_lines(lines@),
                k,
                spec_file(desktop),
                scheme,
            ),
{
    let key = characters(key_of(scheme));
    let ghost texts = spec_lines(lines@);
    let ghost file = spec_file(desktop);
    let mut elsewhere = false;
    let mut at: usize = 0;
    while at < lines.len()
        invariant
            at <= lines@.len(),
            texts == spec_lines(lines@),
            file == spec_file(desktop),
            key@ == spec_key(scheme),
            elsewhere == spec_elsewhere(texts, at as int),
            forall|k: int| 0 <= k < at ==> !#[trigger] spec_names_another(texts, k, file, scheme),
        decreases lines@.len() - at,
    {
        let line = characters(lines[at]);
        let trimmed = trimmed(&line);
        assert(texts[at as int] == line@);
        let remark = !trimmed.is_empty() && trimmed[0] == '#';
        proof {
            if spec_mentions(line@, scheme) {
                lemma_mentions(line@, scheme);
            }
        }
        if mentions(&line, &key, Ghost(scheme)) && (desktop || !elsewhere && !remark && !only_kyubi(
            &line,
            &key,
            Ghost(scheme),
        )) {
            assert(spec_names_another(texts, at as int, file, scheme));
            return true;
        }
        assert(!spec_names_another(texts, at as int, file, scheme));
        if !trimmed.is_empty() && trimmed[0] == '[' {
            elsewhere = clear_header(&line) && !naming_header(trimmed);
        }
        at += 1;
    }
    false
}

// KL-25. Whether what stands under a header may name a program for a link.
fn naming_header(header: &[char]) -> (naming: bool)
    ensures
        naming == spec_naming_header(header@),
{
    same_characters(header, &characters("[Default Applications]")) || same_characters(
        header,
        &characters("[Added Associations]"),
    ) || same_characters(header, &characters("[MIME Cache]"))
}

// KL-25. Whether a line is a header beyond doubt.
fn clear_header(line: &[char]) -> (clear: bool)
    ensures
        clear == spec_clear_header(line@),
{
    if line.is_empty() || line[0] != '[' {
        return false;
    }
    let mut at: usize = 1;
    while at < line.len() && line[at] != '[' && line[at] != ']'
        invariant
            1 <= at <= line@.len(),
            forall|k: int| 1 <= k < at ==> #[trigger] line@[k] != '[' && line@[k] != ']',
        decreases line@.len() - at,
    {
        at += 1;
    }
    if at == line.len() || line[at] == '[' {
        proof {
            if spec_clear_header(line@) {
                let end = choose|end: int| spec_header_to(line@, end);
                assert(line@[end] == ']');
                assert(end == at || at < end);
            }
        }
        return false;
    }
    let ghost end = at as int;
    at += 1;
    while at < line.len()
        invariant
            1 <= end < at <= line@.len(),
            line@[0] == '[',
            line@[end] == ']',
            forall|k: int| 1 <= k < end ==> #[trigger] line@[k] != '[' && line@[k] != ']',
            forall|k: int|
                end < k < at ==> #[trigger] line@[k] == ' ' || line@[k] == '\t' || line@[k] == '\r'
                    && k == line@.len() - 1,
        decreases line@.len() - at,
    {
        let c = line[at];
        if c != ' ' && c != '\t' && (c != '\r' || at != line.len() - 1) {
            proof {
                if spec_clear_header(line@) {
                    let other = choose|other: int| spec_header_to(line@, other);
                    assert(line@[other] == ']');
                    assert(other == end);
                    assert(line@[at as int] == c);
                }
            }
            return false;
        }
        at += 1;
    }
    assert(spec_header_to(line@, end));
    true
}

// KL-25. Whether a character can stand in a scheme's name.
fn scheme_char(c: char) -> (is: bool)
    ensures
        is == spec_scheme_char(c),
{
    matches!(c, 'a'..='z' | 'A'..='Z' | '0'..='9' | '+' | '-' | '.')
}

// KL-25. Whether a text holds a scheme's type anywhere.
fn mentions(text: &[char], key: &[char], Ghost(scheme): Ghost<LinkScheme>) -> (mentions: bool)
    requires
        key@ == spec_key(scheme),
    ensures
        mentions == spec_mentions(text@, scheme),
{
    let mut at: usize = 0;
    while at <= text.len() && key.len() <= text.len() - at
        invariant
            at <= text@.len() + 1,
            key@ == spec_key(scheme),
            forall|i: int|
                0 <= i < at && i <= text@.len() - key@.len() ==> !(#[trigger] text@.subrange(
                    i,
                    i + key@.len(),
                ) == key@ && (i + key@.len() == text@.len() || !spec_scheme_char(
                    text@[i + key@.len()],
                ))),
        decreases text@.len() + 1 - at,
    {
        if stands_at(text, at, key) {
            let end = at + key.len();
            if end == text.len() || !scheme_char(text[end]) {
                return true;
            }
        }
        if at == text.len() {
            return false;
        }
        at += 1;
    }
    false
}

// KL-25. Whether a line names Kyubi alone for a scheme, or nobody.
fn only_kyubi(line: &[char], key: &[char], Ghost(scheme): Ghost<LinkScheme>) -> (only: bool)
    requires
        key@ == spec_key(scheme),
    ensures
        only == spec_only_kyubi(line@, scheme),
{
    if !says_key(line, key) {
        return false;
    }
    let pieces = pieces(value(line));
    proof {
        lemma_named(line@, DESKTOP_FILE@);
        lemma_kept_without(spec_slices(pieces@));
        lemma_only(spec_named(line@));
    }
    holds_no_other(&pieces, &characters(DESKTOP_FILE))
}

// Nothing is left without Kyubi where each piece is Kyubi.
proof fn lemma_only(pieces: Seq<Seq<char>>)
    ensures
        spec_without(pieces).len() == 0 <==> forall|k: int|
            0 <= k < pieces.len() ==> #[trigger] pieces[k] == DESKTOP_FILE@,
    decreases pieces.len(),
{
    if pieces.len() > 0 {
        let short = pieces.drop_last();
        lemma_only(short);
        assert(pieces[pieces.len() - 1] == pieces.last());
        if spec_without(pieces).len() == 0 {
            assert forall|k: int| 0 <= k < pieces.len() implies #[trigger] pieces[k]
                == DESKTOP_FILE@ by {
                if k < short.len() {
                    assert(short[k] == pieces[k]);
                }
            }
        } else if short.len() > 0 && spec_without(short).len() > 0 {
            let k = choose|k: int| 0 <= k < short.len() && #[trigger] short[k] != DESKTOP_FILE@;
            assert(pieces[k] == short[k]);
        }
    }
}

// KL-25. A text that holds a type is not only blanks.
proof fn lemma_mentions(text: Seq<char>, scheme: LinkScheme)
    requires
        spec_mentions(text, scheme),
    ensures
        spec_trim(text).len() > 0,
        text.contains('x'),
{
    let key = spec_key(scheme);
    lemma_key(scheme);
    let i = choose|i: int|
        0 <= i <= text.len() - key.len() && #[trigger] text.subrange(i, i + key.len()) == key && (i
            + key.len() == text.len() || !spec_scheme_char(text[i + key.len()]));
    assert(text.subrange(i, i + key.len())[0] == text[i]);
    let ends = lemma_trim(text);
}

// KL-25. What `GLib` reads as an entry of a header that names programs, no reader of
// this file takes for a remark or for something that stands elsewhere.
proof fn lemma_entry_stands(lines: Seq<Seq<char>>, k: int, header: Seq<char>, key: Seq<char>)
    requires
        spec_is_entry(lines, k, header, key),
        spec_naming_header(header),
        key.len() > 0 && key[0] != '#',
    ensures
        spec_trim(lines[k])[0] != '#',
        !spec_elsewhere(lines, k),
{
    let begins = lemma_says_key(lines[k], key);
    lemma_over(lines, k);
}

// KL-25. What `xdg-mime` takes for defaults does not stand elsewhere.
proof fn lemma_xdg_stands(lines: Seq<Seq<char>>, n: int)
    requires
        spec_xdg_defaults(lines, n),
    ensures
        !spec_elsewhere(lines, n),
    decreases n,
{
    let header = "[Default Applications]"@;
    let line = lines[n - 1];
    reveal_strlit("[Default Applications]");
    if line.len() > 0 && line[0] == '[' {
        let ends = lemma_trim(line);
        assert(!spec_plain(line));
        assert forall|k: int| 0 <= k < header.len() implies #[trigger] line[k] == header[k] by {
            assert(line.subrange(0, header.len() as int)[k] == line[k]);
        }
        if spec_clear_header(line) {
            let at = choose|at: int| spec_header_to(line, at);
            assert(header[21] == ']');
            assert(line[21] == ']');
            assert(line[at] == ']');
            assert(at == 21) by {
                if at < 21 {
                    assert(line[at] == header[at]);
                }
            }
            assert(ends.0 == 0 && ends.1 == 22);
            assert(spec_trim(line) =~= header);
        }
    } else {
        lemma_xdg_stands(lines, n - 1);
        assert(!spec_clear_header(line)) by {
            if spec_clear_header(line) {
                let at = choose|at: int| spec_header_to(line, at);
                assert(line[0] == '[');
            }
        }
    }
}

// KL-25. A line that `xdg-mime` takes for the one of a scheme's type holds the type, and
// is one for that key.
proof fn lemma_xdg_reads(line: Seq<char>, scheme: LinkScheme)
    requires
        spec_key(scheme).push('=').is_prefix_of(line),
    ensures
        spec_mentions(line, scheme),
        spec_says_key(line, spec_key(scheme)),
        spec_trim(line).len() > 0 && spec_trim(line)[0] != '#',
{
    let key = spec_key(scheme);
    let n = key.len() as int;
    lemma_key(scheme);
    assert forall|k: int| 0 <= k < n implies #[trigger] line[k] == key[k] by {
        assert(line.subrange(0, n + 1)[k] == line[k]);
    }
    assert(line.subrange(0, n + 1)[n] == '=');
    assert(line[n] == '=');
    assert(spec_first_equals(line, n));
    lemma_before_equals(line, n);
    assert(line.take(n) =~= key);
    assert(spec_says_key(line, key));
    assert(line.subrange(0, 0 + n) =~= key);
    let begins = lemma_says_key(line, key);
}

// KL-25. An entry for a scheme's type holds the type.
proof fn lemma_entry_mentions(line: Seq<char>, scheme: LinkScheme)
    requires
        spec_says_key(line, spec_key(scheme)),
    ensures
        spec_mentions(line, scheme),
{
    lemma_key(scheme);
    let begins = lemma_says_key(line, spec_key(scheme));
}

// KL-25. Every program but Kyubi that an entry names makes it one that counts.
proof fn lemma_entry_names(lines: Seq<Seq<char>>, k: int, header: Seq<char>, scheme: LinkScheme)
    requires
        spec_is_entry(lines, k, header, spec_key(scheme)),
        spec_naming_header(header),
        !spec_names_another(lines, k, NamingFile::List, scheme),
    ensures
        spec_only_kyubi(lines[k], scheme),
{
    lemma_key(scheme);
    lemma_entry_stands(lines, k, header, spec_key(scheme));
    lemma_entry_mentions(lines[k], scheme);
}

// KL-24. Each piece stands in its value, with a `;` after it or at the end.
proof fn lemma_piece_stands(value: Seq<char>, i: int) -> (at: int)
    requires
        0 <= i < spec_pieces(value).len(),
    ensures
        ({
            let piece = spec_pieces(value)[i];
            let end = at + piece.len();
            &&& 0 <= at <= end <= value.len()
            &&& value.subrange(at, end) == piece
            &&& if i == spec_pieces(value).len() - 1 {
                end == value.len()
            } else {
                end < value.len() && value[end] == ';'
            }
        }),
    decreases value.len(),
{
    hide(spec_escapes);
    let pieces = spec_pieces(value);
    if value.len() == 0 {
        assert(value.subrange(0, 0) =~= pieces[i]);
        0
    } else {
        let short = value.drop_last();
        let before = spec_pieces(short);
        let n = value.len() as int;
        if i < before.len() {
            let at = lemma_piece_stands(short, i);
            let end = at + before[i].len();
            assert(value.subrange(at, end) =~= short.subrange(at, end));
            if i < before.len() - 1 {
                assert(pieces[i] == before[i]);
                assert(value[end] == short[end]);
            } else if pieces.len() > before.len() {
                assert(pieces[i] == before[i]);
            } else {
                assert(pieces[i] == before[i].push(value.last()));
                assert(value.subrange(at, n) =~= short.subrange(at, end).push(value.last()));
            }
            at
        } else {
            assert(pieces[i] == Seq::<char>::empty());
            assert(value.subrange(n, n) =~= Seq::empty());
            n
        }
    }
}

// KL-25. A line that names a type holds it.
proof fn lemma_named_type(line: Seq<char>, scheme: LinkScheme)
    requires
        line.contains('='),
        spec_named(line).contains(spec_key(scheme)),
    ensures
        spec_mentions(line, scheme),
{
    hide(spec_cut);
    hide(spec_trim);
    hide(spec_after_blanks);
    hide(spec_pieces);
    hide(spec_kept);
    hide(spec_value_at);
    hide(spec_line_value);
    let key = spec_key(scheme);
    let value = spec_line_value(line);
    lemma_named(line, key);
    let equals = lemma_value(line);
    lemma_line_end(line);
    let i = choose|i: int| 0 <= i < spec_pieces(value).len() && spec_pieces(value)[i] == key;
    let at = lemma_piece_stands(value, i);
    let from = spec_value_at(line) + at;
    let end = from + key.len();
    assert(line.subrange(from, end) =~= value.subrange(at, at + key.len()));
    if end < line.len() {
        assert(line[end] == '\r' || line[end] == value[at + key.len()]);
    }
}

/// Says whether a list file names a program other than Kyubi for a scheme: a
/// `mimeapps.list` of the user, the system or one desktop, `defaults.list`, or a
/// `mimeinfo.cache`. The shell asks it of every such file that is there, and
/// [`another_in_desktop_file`] of every desktop file, and one yes makes the `another` of
/// [`crate::link_registration::register_scheme`]. `lines` are the file's, cut at each
/// `\n`; what is not UTF-8 in it is replaced (`String::from_utf8_lossy`), for this
/// question alone: a user's list that is not UTF-8 is not Kyubi's to change
/// ([`crate::link_registration::Registrar`]) and is never written back. A file that is
/// there and cannot be read is a yes.
///
/// - KL-25: it does exactly when a line that is no remark holds the scheme's type,
///   stands under `[Default Applications]`, `[Added Associations]`, `[MIME Cache]`, no
///   header or a doubtful one, and does not name Kyubi alone, or nobody. A header is
///   doubtful but where it begins at the line's first column, has no other bracket, and
///   only spaces, tabs and one `\r` after it. So a line that cannot be read is another
///   program's, and so is one that `GLib` and `xdg-mime` read in two ways.
/// - KL-20: the function has no precondition and never panics.
pub fn another_in_list(lines: &[&str], scheme: LinkScheme) -> (another: bool)
    ensures
        another <==> exists|k: int|
            0 <= k < lines@.len() && #[trigger] spec_names_another(
                spec_lines(lines@),
                k,
                NamingFile::List,
                scheme,
            ),
        // KL-25, a second time: every program but Kyubi that GLib finds there counts.
        !another ==> forall|header: Seq<char>, p: int| #[trigger]
            spec_naming_header(header) && 0 <= p < spec_programs(
                spec_lines(lines@),
                header,
                spec_key(scheme),
            ).len() ==> #[trigger] spec_programs(spec_lines(lines@), header, spec_key(scheme))[p]
                == DESKTOP_FILE@,
        // So does every line that `xdg-mime` takes for the scheme's defaults, but where it
        // names Kyubi alone.
        !another ==> forall|k: int|
            0 <= k < lines@.len() && spec_xdg_defaults(spec_lines(lines@), k) && spec_key(
                scheme,
            ).push('=').is_prefix_of(#[trigger] lines@[k]@) ==> spec_only_kyubi(lines@[k]@, scheme),
        // And a yes has a line that holds the type.
        another ==> exists|k: int|
            0 <= k < lines@.len() && spec_mentions(#[trigger] lines@[k]@, scheme),
{
    let another = another(lines, false, scheme);
    proof {
        let texts = spec_lines(lines@);
        let key = spec_key(scheme);
        if !another {
            assert forall|header: Seq<char>, p: int| #[trigger]
                spec_naming_header(header) && 0 <= p < spec_programs(
                    texts,
                    header,
                    key,
                ).len() implies #[trigger] spec_programs(texts, header, key)[p]
                == DESKTOP_FILE@ by {
                lemma_entry(texts, lines@.len() as int, header, key);
                if let Some(k) = spec_entry(texts, lines@.len() as int, header, key) {
                    assert(!spec_names_another(texts, k, NamingFile::List, scheme));
                    lemma_entry_names(texts, k, header, scheme);
                }
            }
            assert forall|k: int|
                0 <= k < lines@.len() && spec_xdg_defaults(texts, k) && key.push('=').is_prefix_of(
                    #[trigger] lines@[k]@,
                ) implies spec_only_kyubi(lines@[k]@, scheme) by {
                assert(texts[k] == lines@[k]@);
                lemma_xdg_stands(texts, k);
                lemma_xdg_reads(texts[k], scheme);
                assert(!spec_names_another(texts, k, NamingFile::List, scheme));
            }
        } else {
            let k = choose|k: int|
                0 <= k < lines@.len() && #[trigger] spec_names_another(
                    texts,
                    k,
                    NamingFile::List,
                    scheme,
                );
            assert(spec_mentions(lines@[k]@, scheme));
        }
    }
    another
}

/// Says whether a desktop file names its program for a scheme. The shell asks it of
/// every one but the user's own `kyubi-links.desktop`, also of one that is hidden or that
/// no menu shows. The one it passes over is exactly the file that it would write: one of
/// that name in another folder, such as the system's, is asked about. For `lines` see
/// [`another_in_list`].
///
/// - KL-25: it does exactly when a line holds the scheme's type, whatever the line is, a
///   remark too, and whatever it stands under. `GLib` reads the `MimeType` under
///   `[Desktop Entry]`; `xdg-mime` takes a file for the scheme's that holds the type with
///   a `;` anywhere.
/// - KL-20: the function has no precondition and never panics.
pub fn another_in_desktop_file(lines: &[&str], scheme: LinkScheme) -> (another: bool)
    ensures
        another <==> exists|k: int|
            0 <= k < lines@.len() && #[trigger] spec_names_another(
                spec_lines(lines@),
                k,
                NamingFile::Desktop,
                scheme,
            ),
        // KL-25, a second time: a type that GLib finds in the file's `MimeType` counts.
        spec_programs(spec_lines(lines@), "[Desktop Entry]"@, "MimeType"@).contains(
            spec_key(scheme),
        ) ==> another,
        // So does the type with a `;` behind it, wherever `xdg-mime` finds it.
        (exists|k: int, i: int|
            0 <= k < lines@.len() && 0 <= i && i + spec_key(scheme).len() < lines@[k]@.len()
                && #[trigger] lines@[k]@.subrange(i, i + spec_key(scheme).len() + 1) == spec_key(
                scheme,
            ).push(';')) ==> another,
        // And a yes has a line that holds the type.
        another ==> exists|k: int|
            0 <= k < lines@.len() && spec_mentions(#[trigger] lines@[k]@, scheme),
{
    let another = another(lines, true, scheme);
    proof {
        let texts = spec_lines(lines@);
        let file = NamingFile::Desktop;
        let header = "[Desktop Entry]"@;
        let key = "MimeType"@;
        lemma_entry(texts, lines@.len() as int, header, key);
        if spec_programs(texts, header, key).contains(spec_key(scheme)) {
            if let Some(k) = spec_entry(texts, lines@.len() as int, header, key) {
                reveal_strlit("MimeType");
                lemma_named_type(texts[k], scheme);
                assert(spec_names_another(texts, k, file, scheme));
            }
        }
        let name = spec_key(scheme);
        let n = name.len() as int;
        assert forall|k: int, i: int|
            0 <= k < lines@.len() && 0 <= i && i + n < lines@[k]@.len()
                && #[trigger] lines@[k]@.subrange(i, i + n + 1) == name.push(
                ';',
            ) implies another by {
            let line = lines@[k]@;
            let found = line.subrange(i, i + n + 1);
            assert(found[n] == ';' && found[n] == line[i + n]);
            assert(line.subrange(i, i + n) =~= found.take(n));
            assert(found.take(n) =~= name);
            assert(spec_mentions(line, scheme));
            assert(texts[k] == line);
            assert(spec_names_another(texts, k, file, scheme));
        }
        if another {
            let k = choose|k: int|
                0 <= k < lines@.len() && #[trigger] spec_names_another(texts, k, file, scheme);
            assert(spec_mentions(lines@[k]@, scheme));
        }
    }
    another
}

// Whether the first `=` of a line stands at `at`.
spec fn spec_first_equals(line: Seq<char>, at: int) -> bool {
    &&& 0 <= at < line.len()
    &&& line[at] == '='
    &&& forall|k: int| 0 <= k < at ==> #[trigger] line[k] != '='
}

// The key of a line is what stands before its first `=`.
proof fn lemma_before_equals(line: Seq<char>, at: int)
    requires
        spec_first_equals(line, at),
    ensures
        spec_cut(line, '=')[0] == line.take(at),
        line.contains('='),
{
    let key = line.take(at);
    let rest = line.skip(at + 1);
    lemma_cut_whole(key, '=');
    lemma_cut_joined(key, rest, '=');
    assert(line =~= key.push('=') + rest);
}

// A line that has a `=` has a first one.
proof fn lemma_first_equals(line: Seq<char>) -> (at: int)
    requires
        line.contains('='),
    ensures
        spec_first_equals(line, at),
    decreases line.len(),
{
    let short = line.drop_last();
    if short.contains('=') {
        let at = lemma_first_equals(short);
        assert(line[at] == short[at]);
        assert forall|k: int| 0 <= k < at implies #[trigger] line[k] != '=' by {
            assert(line[k] == short[k]);
        }
        at
    } else {
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] line[k] != '=' by {
            assert(line[k] == short[k]);
        }
        line.len() - 1
    }
}

// KL-24. Whether a line has a value for a key, under whatever header it stands.
spec fn spec_says_key(line: Seq<char>, key: Seq<char>) -> bool {
    line.contains('=') && spec_trim(spec_cut(line, '=')[0]) == key
}

// What a line ends with, without a literal.
proof fn lemma_line_end(line: Seq<char>)
    ensures
        ({
            let ends = line.len() > 0 && line.last() == '\r';
            &&& spec_line_end(line).len() == if ends {
                1int
            } else {
                0
            }
            &&& spec_line_body(line) == if ends {
                line.drop_last()
            } else {
                line
            }
            &&& spec_line_body(line) + spec_line_end(line) == line
        }),
{
    reveal_strlit("\r");
    reveal_strlit("");
    if !(line.len() > 0 && line.last() == '\r') {
        assert(line.take(line.len() as int) =~= line);
    }
    assert(spec_line_body(line) + spec_line_end(line) =~= line);
}

// The place that counts is an entry, and none comes after it.
proof fn lemma_entry(lines: Seq<Seq<char>>, n: int, header: Seq<char>, key: Seq<char>)
    ensures
        match spec_entry(lines, n, header, key) {
            Some(at) => 0 <= at < n && spec_is_entry(lines, at, header, key) && forall|k: int|
                at < k < n ==> !#[trigger] spec_is_entry(lines, k, header, key),
            None => forall|k: int| 0 <= k < n ==> !#[trigger] spec_is_entry(lines, k, header, key),
        },
    decreases n,
{
    if n > 0 {
        lemma_entry(lines, n - 1, header, key);
    }
}

// The pieces that name something: `spec_named`'s filter without a closure.
spec fn spec_kept(pieces: Seq<Seq<char>>) -> Seq<Seq<char>>
    decreases pieces.len(),
{
    if pieces.len() == 0 {
        Seq::empty()
    } else if spec_says_something(pieces.last()) {
        spec_kept(pieces.drop_last()).push(pieces.last())
    } else {
        spec_kept(pieces.drop_last())
    }
}

// A filter that asks what `spec_named` asks is `spec_kept`.
proof fn lemma_filter(pieces: Seq<Seq<char>>, asks: spec_fn(Seq<char>) -> bool)
    requires
        forall|piece: Seq<char>| #[trigger] asks(piece) == spec_says_something(piece),
    ensures
        pieces.filter(asks) == spec_kept(pieces),
    decreases pieces.len(),
{
    reveal(Seq::filter);
    if pieces.len() > 0 {
        lemma_filter(pieces.drop_last(), asks);
    }
}

proof fn lemma_kept_holds(pieces: Seq<Seq<char>>, name: Seq<char>)
    ensures
        spec_kept(pieces).contains(name) <==> pieces.contains(name) && spec_says_something(name),
    decreases pieces.len(),
{
    if pieces.len() > 0 {
        let short = pieces.drop_last();
        lemma_kept_holds(short, name);
        assert(pieces =~= short.push(pieces.last()));
        lemma_push_holds(short, pieces.last(), name);
        lemma_push_holds(spec_kept(short), pieces.last(), name);
    }
}

proof fn lemma_push_holds(names: Seq<Seq<char>>, last: Seq<char>, name: Seq<char>)
    ensures
        names.push(last).contains(name) <==> names.contains(name) || last == name,
{
    let more = names.push(last);
    if names.contains(name) {
        let k = choose|k: int| 0 <= k < names.len() && names[k] == name;
        assert(more[k] == name);
    }
    if last == name {
        assert(more[names.len() as int] == name);
    }
    if more.contains(name) {
        let k = choose|k: int| 0 <= k < more.len() && more[k] == name;
        if k < names.len() {
            assert(names[k] == name);
        }
    }
}

// What a line names, by its pieces.
proof fn lemma_named(line: Seq<char>, name: Seq<char>)
    ensures
        spec_named(line) == spec_kept(spec_pieces(spec_line_value(line))),
        spec_named(line).contains(name) <==> spec_pieces(spec_line_value(line)).contains(name)
            && spec_says_something(name),
{
    let pieces = spec_pieces(spec_line_value(line));
    assert forall|asks: spec_fn(Seq<char>) -> bool|
        (forall|piece: Seq<char>| #[trigger]
            asks(piece) == spec_says_something(piece)) implies #[trigger] pieces.filter(asks)
        == spec_kept(pieces) by {
        lemma_filter(pieces, asks);
    }
    lemma_kept_holds(pieces, name);
}

// Kyubi's name as its characters.
spec fn spec_kyubi() -> Seq<char> {
    seq!['k', 'y', 'u', 'b', 'i', '-', 'l', 'i', 'n', 'k', 's'] + spelled_ending()
}

// Kyubi's name is one piece, names something and escapes nothing.
proof fn lemma_kyubi()
    ensures
        DESKTOP_FILE@ == spec_kyubi(),
        DESKTOP_FILE@.len() == 19,
        DESKTOP_FILE@[0] == 'k',
        spec_pieces(DESKTOP_FILE@) == seq![DESKTOP_FILE@],
        spec_says_something(DESKTOP_FILE@),
        !spec_escapes(DESKTOP_FILE@),
{
    reveal_strlit("kyubi-links.desktop");
    assert(DESKTOP_FILE@ =~= spec_kyubi());
    assert(spec_pieces(spec_kyubi()) =~= seq![spec_kyubi()]) by (compute_only);
}

// What the headers and the keys are made of.
proof fn lemma_header(list: LinkList)
    ensures
        spec_header(list).len() > 0,
        spec_header(list)[0] == '[',
        spec_trim(spec_header(list)) == spec_header(list),
        !spec_header(list).contains('='),
        !spec_header(list).contains('x'),
        spec_naming_header(spec_header(list)),
{
    reveal_strlit("[Added Associations]");
    reveal_strlit("[Default Applications]");
}

proof fn lemma_key(scheme: LinkScheme)
    ensures
        spec_key(scheme).len() > 0,
        spec_key(scheme)[0] == 'x',
        spec_trim(spec_key(scheme)) == spec_key(scheme),
        !spec_key(scheme).contains('='),
{
    reveal_strlit("x-scheme-handler/matrix");
    reveal_strlit("x-scheme-handler/kyubi");
}

// The blanks before a text, counted.
proof fn lemma_after_blanks(text: Seq<char>) -> (at: int)
    ensures
        0 <= at <= text.len(),
        spec_after_blanks(text) == text.skip(at),
        forall|k: int| 0 <= k < at ==> spec_blank(#[trigger] text[k]),
        at < text.len() ==> !spec_blank(text[at]),
    decreases text.len(),
{
    hide(spec_blank);
    if text.len() > 0 && spec_blank(text[0]) {
        let rest = text.skip(1);
        let at = lemma_after_blanks(rest);
        assert(rest.skip(at) =~= text.skip(at + 1));
        assert forall|k: int| 0 <= k < at + 1 implies spec_blank(#[trigger] text[k]) by {
            if k > 0 {
                assert(rest[k - 1] == text[k]);
            }
        }
        at + 1
    } else {
        assert(text.skip(0) =~= text);
        0
    }
}

// Where a text's first character that is no blank stands, its blanks end.
proof fn lemma_blanks_end(text: Seq<char>, at: int)
    requires
        0 <= at <= text.len(),
        forall|k: int| 0 <= k < at ==> spec_blank(#[trigger] text[k]),
        at < text.len() ==> !spec_blank(text[at]),
    ensures
        spec_after_blanks(text) == text.skip(at),
{
    hide(spec_blank);
    let found = lemma_after_blanks(text);
    assert(found == at);
}

// The blanks around a text, counted.
proof fn lemma_trim(text: Seq<char>) -> (ends: (int, int))
    ensures
        0 <= ends.0 <= ends.1 <= text.len(),
        spec_trim(text) == text.subrange(ends.0, ends.1),
        forall|k: int|
            0 <= k < ends.0 || ends.1 <= k < text.len() ==> spec_blank(#[trigger] text[k]),
        ends.0 < ends.1 ==> !spec_blank(text[ends.0]) && !spec_blank(text[ends.1 - 1]),
    decreases text.len(),
{
    hide(spec_blank);
    if text.len() == 0 {
        assert(text.subrange(0, 0) =~= text);
        (0, 0)
    } else if spec_blank(text[0]) {
        let rest = text.skip(1);
        let ends = lemma_trim(rest);
        assert(rest.subrange(ends.0, ends.1) =~= text.subrange(ends.0 + 1, ends.1 + 1));
        assert forall|k: int|
            0 <= k < ends.0 + 1 || ends.1 + 1 <= k < text.len() implies spec_blank(
            #[trigger] text[k],
        ) by {
            if k > 0 {
                assert(rest[k - 1] == text[k]);
            }
        }
        (ends.0 + 1, ends.1 + 1)
    } else if spec_blank(text.last()) {
        let rest = text.drop_last();
        let ends = lemma_trim(rest);
        assert(rest.subrange(ends.0, ends.1) =~= text.subrange(ends.0, ends.1));
        assert forall|k: int| 0 <= k < ends.0 || ends.1 <= k < text.len() implies spec_blank(
            #[trigger] text[k],
        ) by {
            if k < rest.len() {
                assert(rest[k] == text[k]);
            }
        }
        ends
    } else {
        assert(text.subrange(0, text.len() as int) =~= text);
        (0, text.len() as int)
    }
}

// A line that has a value for a key begins like the key, but for blanks, and holds it,
// with a blank or the `=` after it.
proof fn lemma_says_key(line: Seq<char>, key: Seq<char>) -> (at: int)
    requires
        spec_says_key(line, key),
        key.len() > 0,
    ensures
        spec_trim(line).len() > 0,
        spec_trim(line)[0] == key[0],
        0 <= at < line.len() - key.len(),
        line.subrange(at, at + key.len()) == key,
        spec_blank(line[at + key.len()]) || line[at + key.len()] == '=',
{
    let equals = lemma_first_equals(line);
    lemma_before_equals(line, equals);
    let before = line.take(equals);
    let (from, to) = lemma_trim(before);
    assert(before.subrange(from, to) =~= line.subrange(from, to));
    assert(line[from] == before[from]);
    assert(key[0] == line[from]);
    if to < equals {
        assert(line[to] == before[to]);
    }
    let (first, end) = lemma_trim(line);
    if first < from {
        assert(line[first] == before[first]);
    }
    assert(first == from);
    from
}

// The last of the first `n` lines that begins like a header, as it stands there.
spec fn spec_over(lines: Seq<Seq<char>>, n: int) -> Option<Seq<char>>
    decreases n,
{
    if n <= 0 {
        None
    } else if spec_plain(lines[n - 1]) {
        spec_over(lines, n - 1)
    } else {
        Some(lines[n - 1])
    }
}

// Whether what stands after the first `n` lines stands under a header.
spec fn spec_under(lines: Seq<Seq<char>>, n: int, header: Seq<char>) -> bool {
    spec_over(lines, n) matches Some(line) && spec_trim(line) == header
}

// Whether a line does not begin like a header.
spec fn spec_plain(line: Seq<char>) -> bool {
    !(spec_trim(line).len() > 0 && spec_trim(line)[0] == '[')
}

// Both ways to ask what a line stands under ask it of that header.
proof fn lemma_over(lines: Seq<Seq<char>>, n: int)
    ensures
        forall|header: Seq<char>| #[trigger]
            spec_in_group(lines, n, header) <==> spec_under(lines, n, header),
        spec_elsewhere(lines, n) <==> (spec_over(lines, n) matches Some(line) && spec_clear_header(
            line,
        ) && !spec_naming_header(spec_trim(line))),
        spec_over(lines, n) matches Some(line) ==> !spec_plain(line),
    decreases n,
{
    if n > 0 {
        lemma_over(lines, n - 1);
        assert forall|header: Seq<char>| #[trigger]
            spec_in_group(lines, n, header) <==> spec_under(lines, n, header) by {
            assert(spec_in_group(lines, n - 1, header) <==> spec_under(lines, n - 1, header));
        }
    }
}

// Lines that differ only where neither begins like a header stand under the same ones.
proof fn lemma_over_same(one: Seq<Seq<char>>, other: Seq<Seq<char>>, n: int)
    requires
        forall|k: int|
            0 <= k < n ==> #[trigger] one[k] == other[k] || spec_plain(one[k]) && spec_plain(
                other[k],
            ),
    ensures
        forall|m: int| m <= n ==> #[trigger] spec_over(one, m) == spec_over(other, m),
    decreases n,
{
    if n > 0 {
        lemma_over_same(one, other, n - 1);
        assert(one[n - 1] == other[n - 1] || spec_plain(one[n - 1]) && spec_plain(other[n - 1]));
        assert(spec_over(one, n - 1) == spec_over(other, n - 1));
        assert(spec_over(one, n) == spec_over(other, n));
    }
    assert forall|m: int| m <= n implies #[trigger] spec_over(one, m) == spec_over(other, m) by {
        if 0 < m < n {
            assert(m <= n - 1);
        }
    }
}

// Where the same lines are entries, the same one counts.
proof fn lemma_entry_same(
    one: Seq<Seq<char>>,
    other: Seq<Seq<char>>,
    n: int,
    header: Seq<char>,
    key: Seq<char>,
)
    requires
        forall|k: int|
            0 <= k < n ==> #[trigger] spec_is_entry(one, k, header, key) == spec_is_entry(
                other,
                k,
                header,
                key,
            ),
    ensures
        spec_entry(one, n, header, key) == spec_entry(other, n, header, key),
    decreases n,
{
    if n > 0 {
        lemma_entry_same(one, other, n - 1, header, key);
        assert(spec_is_entry(one, n - 1, header, key) == spec_is_entry(other, n - 1, header, key));
    }
}

// KL-24. A line that says something for the same key in the place of one: what the one
// line names changes, and nothing else.
proof fn lemma_replaced(lines: Seq<Seq<char>>, at: int, new: Seq<char>, key: Seq<char>)
    requires
        0 <= at < lines.len(),
        spec_says_key(lines[at], key),
        spec_says_key(new, key),
        key.len() > 0 && key[0] != '[',
    ensures
        ({
            let after = lines.update(at, new);
            let n = lines.len() as int;
            &&& forall|header: Seq<char>, other: Seq<char>| #[trigger]
                spec_programs(after, header, other) == if spec_entry(lines, n, header, other)
                    == Some(at) {
                    spec_named(new)
                } else {
                    spec_programs(lines, header, other)
                }
            &&& forall|m: int| m <= n ==> #[trigger] spec_over(after, m) == spec_over(lines, m)
        }),
{
    let after = lines.update(at, new);
    let n = lines.len() as int;
    lemma_says_key(lines[at], key);
    lemma_says_key(new, key);
    lemma_over_same(after, lines, n);
    assert forall|header: Seq<char>, other: Seq<char>| #[trigger]
        spec_programs(after, header, other) == if spec_entry(lines, n, header, other) == Some(at) {
            spec_named(new)
        } else {
            spec_programs(lines, header, other)
        } by {
        assert forall|k: int| 0 <= k < n implies #[trigger] spec_is_entry(after, k, header, other)
            == spec_is_entry(lines, k, header, other) by {
            lemma_over(after, k);
            lemma_over(lines, k);
            assert(spec_over(after, k) == spec_over(lines, k));
        }
        lemma_entry_same(after, lines, n, header, other);
        lemma_entry(lines, n, header, other);
    }
}

// The line that counts after one was put in between.
proof fn lemma_entry_inserted(
    lines: Seq<Seq<char>>,
    at: int,
    new: Seq<char>,
    n: int,
    header: Seq<char>,
    key: Seq<char>,
)
    requires
        0 <= at <= n <= lines.len(),
        spec_plain(new),
    ensures
        ({
            let after = lines.insert(at, new);
            &&& spec_over(after, n + 1) == spec_over(lines, n)
            &&& spec_over(after, at) == spec_over(lines, at)
            &&& spec_entry(after, n + 1, header, key) == match spec_entry(lines, n, header, key) {
                Some(k) if k >= at => Some(k + 1),
                other => if spec_is_entry(after, at, header, key) {
                    Some(at)
                } else {
                    other
                },
            }
        }),
    decreases n,
{
    let after = lines.insert(at, new);
    lemma_over(after, n);
    if n == at {
        lemma_over_same(after, lines, at);
        assert forall|k: int| 0 <= k < at implies #[trigger] spec_is_entry(after, k, header, key)
            == spec_is_entry(lines, k, header, key) by {
            lemma_over(after, k);
            lemma_over(lines, k);
            assert(spec_over(after, k) == spec_over(lines, k));
        }
        lemma_entry_same(after, lines, at, header, key);
        lemma_entry(lines, at, header, key);
    } else {
        lemma_entry_inserted(lines, at, new, n - 1, header, key);
        lemma_over(lines, n - 1);
        assert(after[n] == lines[n - 1]);
    }
}

// KL-24. What the lists say after a line was put in between.
proof fn lemma_inserted(lines: Seq<Seq<char>>, at: int, new: Seq<char>)
    requires
        0 <= at <= lines.len(),
        spec_plain(new),
    ensures
        ({
            let after = lines.insert(at, new);
            forall|header: Seq<char>, key: Seq<char>| #[trigger]
                spec_programs(after, header, key) == match spec_entry(
                    lines,
                    lines.len() as int,
                    header,
                    key,
                ) {
                    Some(k) if k >= at => spec_programs(lines, header, key),
                    _ => if spec_is_entry(after, at, header, key) {
                        spec_named(new)
                    } else {
                        spec_programs(lines, header, key)
                    },
                }
        }),
{
    let after = lines.insert(at, new);
    let n = lines.len() as int;
    assert forall|header: Seq<char>, key: Seq<char>| #[trigger]
        spec_programs(after, header, key) == match spec_entry(lines, n, header, key) {
            Some(k) if k >= at => spec_programs(lines, header, key),
            _ => if spec_is_entry(after, at, header, key) {
                spec_named(new)
            } else {
                spec_programs(lines, header, key)
            },
        } by {
        lemma_entry_inserted(lines, at, new, n, header, key);
        lemma_entry(lines, n, header, key);
        if let Some(k) = spec_entry(lines, n, header, key) {
            assert(lines[k] == after[if k >= at {
                k + 1
            } else {
                k
            }]);
        }
    }
}

// What a line that has a value is made of.
proof fn lemma_value(line: Seq<char>) -> (equals: int)
    requires
        line.contains('='),
    ensures
        ({
            let value = spec_line_value(line);
            &&& spec_first_equals(line, equals)
            &&& spec_cut(line, '=')[0] == line.take(equals)
            &&& equals < spec_value_at(line) <= spec_line_body(line).len()
            &&& forall|k: int| equals < k < spec_value_at(line) ==> spec_blank(#[trigger] line[k])
            &&& value.len() > 0 ==> !spec_blank(value[0])
            &&& spec_line_body(line) == line.take(spec_value_at(line)) + value
        }),
{
    hide(spec_blank);
    let equals = lemma_first_equals(line);
    lemma_before_equals(line, equals);
    lemma_line_end(line);
    let body = spec_line_body(line);
    let rest = body.skip(equals + 1);
    let blanks = lemma_after_blanks(rest);
    assert(spec_value_at(line) == equals + 1 + blanks);
    assert forall|k: int| equals < k < spec_value_at(line) implies spec_blank(
        #[trigger] line[k],
    ) by {
        assert(rest[k - equals - 1] == line[k]);
    }
    let value = spec_line_value(line);
    if value.len() > 0 {
        assert(value[0] == rest[blanks]);
    }
    assert(body =~= line.take(spec_value_at(line)) + value);
    equals
}

// KL-24. A line with another value, which begins with no blank and would not lose its
// end: the key is the same, and that is the value.
proof fn lemma_new_value(old: Seq<char>, value: Seq<char>)
    requires
        old.contains('='),
        value.len() > 0 ==> !spec_blank(value[0]),
        value.len() > 0 && spec_line_end(old).len() == 0 ==> value.last() != '\r',
    ensures
        ({
            let new = old.take(spec_value_at(old)) + value + spec_line_end(old);
            &&& spec_line_value(new) == value
            &&& forall|key: Seq<char>| #[trigger] spec_says_key(new, key) == spec_says_key(old, key)
        }),
{
    hide(spec_blank);
    hide(spec_cut);
    hide(spec_trim);
    hide(spec_after_blanks);
    hide(spec_value_at);
    hide(spec_line_value);
    hide(spec_line_body);
    hide(spec_line_end);
    let at = spec_value_at(old);
    let end = spec_line_end(old);
    let head = old.take(at);
    let new = head + value + end;
    let equals = lemma_value(old);
    lemma_line_end(old);
    lemma_line_end(new);
    lemma_same_key(old, new, equals, at);
    let body = spec_line_body(new);
    if value.len() > 0 {
        assert(new.last() == '\r' <==> end.len() > 0);
        assert(body =~= head + value);
        assert(body.skip(at) =~= value);
        lemma_value_begins(new, equals, at);
    } else {
        assert(new =~= head + end);
        assert(body.skip(body.len() as int) =~= value);
        lemma_value_begins(new, equals, body.len() as int);
    }
}

// Two lines that are the same up to a place after their first `=`.
proof fn lemma_same_key(old: Seq<char>, new: Seq<char>, equals: int, at: int)
    requires
        spec_first_equals(old, equals),
        equals < at <= old.len(),
        at <= new.len(),
        forall|k: int| 0 <= k < at ==> #[trigger] new[k] == old[k],
    ensures
        spec_first_equals(new, equals),
        forall|key: Seq<char>| #[trigger] spec_says_key(new, key) == spec_says_key(old, key),
{
    lemma_before_equals(old, equals);
    assert(new[equals] == old[equals]);
    lemma_before_equals(new, equals);
    assert(new.take(equals) =~= old.take(equals));
}

// Where the value of a line begins.
proof fn lemma_value_begins(line: Seq<char>, equals: int, at: int)
    requires
        spec_first_equals(line, equals),
        equals < at <= spec_line_body(line).len(),
        forall|k: int| equals < k < at ==> spec_blank(#[trigger] line[k]),
        at < spec_line_body(line).len() ==> !spec_blank(spec_line_body(line)[at]),
    ensures
        spec_line_value(line) == spec_line_body(line).skip(at),
{
    hide(spec_blank);
    lemma_before_equals(line, equals);
    lemma_line_end(line);
    let rest = spec_line_body(line).skip(equals + 1);
    assert forall|k: int| 0 <= k < at - equals - 1 implies spec_blank(#[trigger] rest[k]) by {
        assert(rest[k] == line[equals + 1 + k]);
    }
    lemma_blanks_end(rest, at - equals - 1);
}

// After what escapes nothing, a text escapes what it does alone.
proof fn lemma_escapes(one: Seq<char>, other: Seq<char>)
    requires
        !spec_escapes(one),
    ensures
        spec_escapes(one + other) == spec_escapes(other),
    decreases other.len(),
{
    if other.len() == 0 {
        assert(one + other =~= one);
    } else {
        lemma_escapes(one, other.drop_last());
        assert((one + other).drop_last() =~= one + other.drop_last());
    }
}

// KL-24. Two values with a `;` between them that nothing takes the meaning of have the
// pieces of the one and then of the other.
proof fn lemma_pieces_joined(one: Seq<char>, other: Seq<char>)
    requires
        !spec_escapes(one),
    ensures
        spec_pieces(one.push(';') + other) == spec_pieces(one) + spec_pieces(other),
        spec_pieces(other).len() > 0,
    decreases other.len(),
{
    let cut = one.push(';');
    let whole = cut + other;
    assert(cut.drop_last() =~= one);
    if other.len() == 0 {
        assert(whole =~= cut);
        assert(spec_pieces(whole) =~= spec_pieces(one) + spec_pieces(other));
    } else {
        let short = other.drop_last();
        lemma_pieces_joined(one, short);
        lemma_escapes(cut, short);
        assert(whole.drop_last() =~= cut + short);
        assert(spec_pieces(whole) =~= spec_pieces(one) + spec_pieces(other));
    }
}

// Whether each text is one piece, and none takes the meaning of what follows it.
spec fn spec_whole(pieces: Seq<Seq<char>>) -> bool {
    forall|k: int|
        0 <= k < pieces.len() ==> spec_pieces(#[trigger] pieces[k]) == seq![pieces[k]]
            && !spec_escapes(pieces[k])
}

// KL-24. A value is its pieces with `;` between them, and each is one piece.
proof fn lemma_pieces(value: Seq<char>)
    ensures
        ({
            let pieces = spec_pieces(value);
            &&& pieces.len() > 0
            &&& spec_join(pieces) == value
            &&& spec_whole(pieces.drop_last())
            &&& spec_pieces(pieces.last()) == seq![pieces.last()]
            &&& spec_escapes(pieces.last()) == spec_escapes(value)
        }),
    decreases value.len(),
{
    let pieces = spec_pieces(value);
    if value.len() == 0 {
        assert(value =~= Seq::empty());
    } else {
        let short = value.drop_last();
        let before = spec_pieces(short);
        lemma_pieces(short);
        if value.last() == ';' && !spec_escapes(short) {
            assert(pieces.drop_last() =~= before);
            assert forall|k: int| 0 <= k < before.len() implies spec_pieces(#[trigger] before[k])
                == seq![before[k]] && !spec_escapes(before[k]) by {
                if k < before.len() - 1 {
                    assert(before.drop_last()[k] == before[k]);
                }
            }
            assert(spec_join(pieces) =~= value);
        } else {
            let last = pieces.last();
            assert(last.drop_last() =~= before.last());
            assert(pieces.drop_last() =~= before.drop_last());
            assert(seq![before.last()].drop_last().push(last) =~= seq![last]);
            assert(seq![before.last()].last() == before.last());
            if pieces.len() == 1 {
                assert(before[0] == short);
                assert(pieces[0] == last);
                assert(spec_join(pieces) =~= value);
            } else {
                let joined = spec_join(before.drop_last()) + seq![';'];
                assert(joined + last =~= (joined + before.last()).push(value.last()));
                assert(short.push(value.last()) =~= value);
            }
        }
    }
}

// KL-24. Texts that are one piece each, joined, have themselves as their pieces.
proof fn lemma_join(pieces: Seq<Seq<char>>)
    requires
        pieces.len() > 0,
        spec_whole(pieces.drop_last()),
        spec_pieces(pieces.last()) == seq![pieces.last()],
    ensures
        spec_pieces(spec_join(pieces)) == pieces,
        spec_escapes(spec_join(pieces)) == spec_escapes(pieces.last()),
    decreases pieces.len(),
{
    if pieces.len() == 1 {
        assert(seq![pieces[0]] =~= pieces);
    } else {
        let short = pieces.drop_last();
        let last = pieces.last();
        assert(short[short.len() - 1] == short.last());
        assert forall|k: int| 0 <= k < short.len() - 1 implies spec_pieces(
            #[trigger] short.drop_last()[k],
        ) == seq![short.drop_last()[k]] && !spec_escapes(short.drop_last()[k]) by {
            assert(short.drop_last()[k] == short[k]);
        }
        lemma_join(short);
        let joined = spec_join(short);
        lemma_pieces_joined(joined, last);
        lemma_escapes(joined.push(';'), last);
        assert(joined.push(';').drop_last() =~= joined);
        assert(joined + seq![';'] + last =~= joined.push(';') + last);
        assert(short + seq![last] =~= pieces);
    }
}

// How joined pieces begin and end.
proof fn lemma_join_ends(pieces: Seq<Seq<char>>)
    requires
        pieces.len() > 0,
    ensures
        ({
            let joined = spec_join(pieces);
            &&& pieces[0].len() > 0 ==> joined.len() > 0 && joined[0] == pieces[0][0]
            &&& pieces.last().len() > 0 ==> joined.len() > 0 && joined.last()
                == pieces.last().last()
            &&& pieces[0].len() == 0 && joined.len() > 0 ==> joined[0] == ';'
            &&& pieces.last().len() == 0 && joined.len() > 0 ==> joined.last() == ';'
        }),
    decreases pieces.len(),
{
    if pieces.len() > 1 {
        lemma_join_ends(pieces.drop_last());
    }
}

proof fn lemma_kept_joined(one: Seq<Seq<char>>, other: Seq<Seq<char>>)
    ensures
        spec_kept(one + other) == spec_kept(one) + spec_kept(other),
    decreases other.len(),
{
    if other.len() == 0 {
        assert(one + other =~= one);
        assert(spec_kept(one) + spec_kept(other) =~= spec_kept(one));
    } else {
        lemma_kept_joined(one, other.drop_last());
        assert((one + other).drop_last() =~= one + other.drop_last());
        assert(spec_kept(one + other) =~= spec_kept(one) + spec_kept(other));
    }
}

// The pieces that are not Kyubi: `spec_others` without a closure.
spec fn spec_without(pieces: Seq<Seq<char>>) -> Seq<Seq<char>>
    decreases pieces.len(),
{
    if pieces.len() == 0 {
        Seq::empty()
    } else if pieces.last() != DESKTOP_FILE@ {
        spec_without(pieces.drop_last()).push(pieces.last())
    } else {
        spec_without(pieces.drop_last())
    }
}

proof fn lemma_others(pieces: Seq<Seq<char>>)
    ensures
        spec_others(pieces) == spec_without(pieces),
{
    assert forall|asks: spec_fn(Seq<char>) -> bool|
        (forall|piece: Seq<char>| #[trigger]
            asks(piece) == (piece != DESKTOP_FILE@)) implies #[trigger] pieces.filter(asks)
        == spec_without(pieces) by {
        lemma_other_filter(pieces, asks);
    }
}

proof fn lemma_other_filter(pieces: Seq<Seq<char>>, asks: spec_fn(Seq<char>) -> bool)
    requires
        forall|piece: Seq<char>| #[trigger] asks(piece) == (piece != DESKTOP_FILE@),
    ensures
        pieces.filter(asks) == spec_without(pieces),
    decreases pieces.len(),
{
    reveal(Seq::filter);
    if pieces.len() > 0 {
        lemma_other_filter(pieces.drop_last(), asks);
    }
}

// Which pieces say something and are not Kyubi, asked in either order; and whether there
// is one.
proof fn lemma_kept_without(pieces: Seq<Seq<char>>)
    ensures
        spec_kept(spec_without(pieces)) == spec_without(spec_kept(pieces)),
        spec_without(spec_kept(pieces)).len() == 0 <==> spec_no_other(pieces, DESKTOP_FILE@),
    decreases pieces.len(),
{
    if pieces.len() > 0 {
        let short = pieces.drop_last();
        let last = pieces.last();
        lemma_kept_without(short);
        assert(spec_without(short).push(last).drop_last() =~= spec_without(short));
        assert(spec_kept(short).push(last).drop_last() =~= spec_kept(short));
        assert(spec_no_other(pieces, DESKTOP_FILE@) <==> spec_no_other(short, DESKTOP_FILE@) && (
        !spec_says_something(last) || last == DESKTOP_FILE@)) by {
            if spec_no_other(pieces, DESKTOP_FILE@) {
                assert forall|k: int| 0 <= k < short.len() implies !spec_says_something(
                    #[trigger] short[k],
                ) || short[k] == DESKTOP_FILE@ by {
                    assert(short[k] == pieces[k]);
                }
                assert(pieces[pieces.len() - 1] == last);
            }
            if spec_no_other(short, DESKTOP_FILE@) {
                assert forall|k: int| 0 <= k < short.len() implies !spec_says_something(
                    #[trigger] pieces[k],
                ) || pieces[k] == DESKTOP_FILE@ by {
                    assert(short[k] == pieces[k]);
                }
            }
        }
    }
}

// What is not there is not taken out.
proof fn lemma_without_none(pieces: Seq<Seq<char>>)
    requires
        !pieces.contains(DESKTOP_FILE@),
    ensures
        spec_without(pieces) == pieces,
    decreases pieces.len(),
{
    if pieces.len() > 0 {
        let short = pieces.drop_last();
        lemma_push_holds(short, pieces.last(), DESKTOP_FILE@);
        assert(short.push(pieces.last()) =~= pieces);
        lemma_without_none(short);
    } else {
        assert(pieces =~= Seq::empty());
    }
}

proof fn lemma_without_whole(pieces: Seq<Seq<char>>)
    requires
        spec_whole(pieces),
    ensures
        spec_whole(spec_without(pieces)),
    decreases pieces.len(),
{
    if pieces.len() > 0 {
        let short = pieces.drop_last();
        assert forall|k: int| 0 <= k < short.len() implies spec_pieces(#[trigger] short[k]) == seq![
            short[k],
        ] && !spec_escapes(short[k]) by {
            assert(short[k] == pieces[k]);
        }
        lemma_without_whole(short);
        assert(pieces[pieces.len() - 1] == pieces.last());
    }
}

// KL-24. The line of a list that names Kyubi alone.
spec fn spec_own_line(scheme: LinkScheme) -> Seq<char> {
    spec_key(scheme) + "="@ + DESKTOP_FILE@ + ";"@
}

proof fn lemma_own_line(scheme: LinkScheme)
    ensures
        spec_says_key(spec_own_line(scheme), spec_key(scheme)),
        spec_named(spec_own_line(scheme)) == seq![DESKTOP_FILE@],
{
    let key = spec_key(scheme);
    let line = spec_own_line(scheme);
    let value = DESKTOP_FILE@.push(';');
    let equals = key.len() as int;
    lemma_key(scheme);
    lemma_kyubi();
    reveal_strlit("=");
    reveal_strlit(";");
    assert(line =~= key.push('=') + value);
    assert forall|k: int| 0 <= k < key.len() implies #[trigger] line[k] != '=' by {
        assert(line[k] == key[k]);
    }
    assert(spec_first_equals(line, equals));
    lemma_before_equals(line, equals);
    assert(line.take(equals) =~= key);
    lemma_line_end(line);
    assert(line[equals + 1] == value[0]);
    lemma_value_begins(line, equals, equals + 1);
    assert(line.skip(equals + 1) =~= value);
    lemma_named(line, DESKTOP_FILE@);
    lemma_pieces_joined(DESKTOP_FILE@, Seq::empty());
    assert(value + Seq::empty() =~= value);
    lemma_kept_kyubi();
}

// Kyubi and an empty piece name Kyubi.
proof fn lemma_kept_kyubi()
    ensures
        spec_kept(seq![DESKTOP_FILE@] + seq![Seq::empty()]) == seq![DESKTOP_FILE@],
{
    lemma_kyubi();
    lemma_kept_joined(seq![DESKTOP_FILE@], seq![Seq::empty()]);
    lemma_kept_one(DESKTOP_FILE@);
    lemma_kept_one(Seq::empty());
    assert(seq![DESKTOP_FILE@] + Seq::empty() =~= seq![DESKTOP_FILE@]);
}

proof fn lemma_kept_one(piece: Seq<char>)
    ensures
        spec_kept(seq![piece]) == if spec_says_something(piece) {
            seq![piece]
        } else {
            Seq::empty()
        },
{
    assert(seq![piece].drop_last() =~= Seq::empty());
    assert(seq![piece].last() == piece);
    assert(spec_kept(Seq::empty()) =~= Seq::empty());
    assert(Seq::empty().push(piece) =~= seq![piece]);
}

// KL-24. A value with Kyubi at its end.
spec fn spec_with_kyubi(value: Seq<char>) -> Seq<char> {
    value + (if value.len() == 0 || value.last() == ';' && !spec_escapes(value.drop_last()) {
        ""@
    } else {
        ";"@
    }) + DESKTOP_FILE@ + ";"@
}

// KL-24. It names Kyubi after what it named.
proof fn lemma_with_kyubi(value: Seq<char>)
    requires
        !spec_escapes(value),
    ensures
        spec_kept(spec_pieces(spec_with_kyubi(value))) == spec_kept(spec_pieces(value)).push(
            DESKTOP_FILE@,
        ),
{
    let kyubi = DESKTOP_FILE@;
    let own = kyubi.push(';');
    let more = spec_with_kyubi(value);
    let before = spec_kept(spec_pieces(value));
    let empty = Seq::<char>::empty();
    reveal_strlit("");
    reveal_strlit(";");
    lemma_kyubi();
    lemma_kept_kyubi();
    lemma_pieces_joined(kyubi, empty);
    assert(own + empty =~= own);
    let named = seq![kyubi] + seq![empty];
    assert(spec_pieces(own) == named);
    lemma_kept_one(empty);
    assert(before + seq![kyubi] =~= before.push(kyubi));
    if value.len() == 0 {
        assert(more =~= own);
        assert(value =~= empty);
        assert(before + seq![kyubi] =~= seq![kyubi]);
    } else {
        let cut = value.last() == ';' && !spec_escapes(value.drop_last());
        let head = if cut {
            value.drop_last()
        } else {
            value
        };
        assert(more =~= head.push(';') + own);
        lemma_pieces_joined(head, own);
        lemma_kept_joined(spec_pieces(head), named);
        if cut {
            lemma_kept_joined(spec_pieces(head), seq![empty]);
            assert(spec_pieces(value) =~= spec_pieces(head) + seq![empty]);
            assert(spec_kept(spec_pieces(head)) + Seq::empty() =~= spec_kept(spec_pieces(head)));
        }
    }
}

// KL-24. Where a value's last backslash takes the meaning of the `;`, it would name with
// Kyubi something else than it did.
proof fn lemma_with_kyubi_broken(value: Seq<char>)
    requires
        spec_escapes(value),
    ensures
        spec_kept(spec_pieces(spec_with_kyubi(value))) != spec_kept(spec_pieces(value)),
{
    let kyubi = DESKTOP_FILE@;
    let more = spec_with_kyubi(value);
    let pieces = spec_pieces(value);
    let empty = Seq::<char>::empty();
    let first = pieces.drop_last();
    let last = pieces.last();
    let tail = kyubi.push(';');
    reveal_strlit("");
    reveal_strlit(";");
    lemma_kyubi();
    lemma_pieces(value);
    let line = value.push(';');
    assert(line.drop_last() =~= value);
    assert(spec_pieces(line) == first.push(last.push(';')));
    assert(first.push(last.push(';')).drop_last() =~= first);
    lemma_pieces_longer(line, kyubi);
    let long = last.push(';') + kyubi;
    assert(spec_pieces(line + kyubi) == first.push(long));
    assert((line + kyubi).last() == 'p');
    assert(!spec_escapes(line + kyubi));
    lemma_pieces_joined(line + kyubi, empty);
    assert(more =~= (line + kyubi).push(';') + empty);
    lemma_kept_joined(first.push(long), seq![empty]);
    lemma_kept_one(empty);
    let ends = lemma_trim(last);
    assert(last[last.len() - 1] == '\\');
    let ends = lemma_trim(long);
    assert(long[last.len() - 1] == '\\');
    assert(first.push(long).drop_last() =~= first);
    assert(spec_kept(first.push(long)) == spec_kept(first).push(long));
    assert(spec_kept(spec_pieces(more)) =~= spec_kept(first).push(long));
    assert(spec_kept(pieces) == spec_kept(first).push(last));
    assert(spec_kept(first).push(long).last() == long);
    assert(spec_kept(first).push(last).last() == last);
}

// KL-24. A text without a `;` makes the last piece longer.
proof fn lemma_pieces_longer(value: Seq<char>, more: Seq<char>)
    requires
        !more.contains(';'),
    ensures
        ({
            let pieces = spec_pieces(value);
            spec_pieces(value + more) == pieces.drop_last().push(pieces.last() + more)
        }),
    decreases more.len(),
{
    hide(spec_escapes);
    hide(spec_join);
    hide(spec_whole);
    lemma_pieces(value);
    let pieces = spec_pieces(value);
    if more.len() == 0 {
        assert(value + more =~= value);
        assert(pieces.last() + more =~= pieces.last());
        assert(pieces.drop_last().push(pieces.last()) =~= pieces);
    } else {
        let short = more.drop_last();
        assert(more[more.len() - 1] != ';');
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] short[k] != ';' by {
            assert(short[k] == more[k]);
        }
        lemma_pieces_longer(value, short);
        assert((value + more).drop_last() =~= value + short);
        assert(pieces.last() + more =~= (pieces.last() + short).push(more.last()));
        assert(pieces.drop_last().push(pieces.last() + short).drop_last() =~= pieces.drop_last());
    }
}

// KL-24. The line that names Kyubi after what a line names.
proof fn lemma_longer_line(old: Seq<char>, new: Seq<char>)
    requires
        old.contains('='),
        new == spec_line_body(old) + (if spec_line_value(old).len() == 0 || spec_line_value(
            old,
        ).last() == ';' && !spec_escapes(spec_line_value(old).drop_last()) {
            ""@
        } else {
            ";"@
        }) + DESKTOP_FILE@ + ";"@ + spec_line_end(old),
    ensures
        forall|key: Seq<char>| #[trigger] spec_says_key(new, key) == spec_says_key(old, key),
        spec_escapes(spec_line_value(old)) ==> spec_named(new) != spec_named(old),
        !spec_escapes(spec_line_value(old)) ==> spec_named(new) == spec_named(old).push(
            DESKTOP_FILE@,
        ),
{
    hide(spec_cut);
    hide(spec_trim);
    hide(spec_after_blanks);
    hide(spec_pieces);
    hide(spec_kept);
    hide(spec_value_at);
    hide(spec_escapes);
    hide(spec_named);
    hide(spec_says_key);
    let value = spec_line_value(old);
    let more = spec_with_kyubi(value);
    let equals = lemma_value(old);
    lemma_kyubi();
    reveal_strlit("");
    reveal_strlit(";");
    assert(new =~= old.take(spec_value_at(old)) + more + spec_line_end(old));
    assert(more[0] == if value.len() > 0 {
        value[0]
    } else {
        'k'
    });
    assert(more.last() == ';');
    lemma_new_value(old, more);
    if spec_escapes(value) {
        lemma_with_kyubi_broken(value);
    } else {
        lemma_with_kyubi(value);
    }
    lemma_named(old, DESKTOP_FILE@);
    lemma_named(new, DESKTOP_FILE@);
}

// KL-24. Kyubi put in at the end of the line that counts.
proof fn lemma_put_replaces(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    at: int,
    new: Seq<char>,
)
    requires
        spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme)) == Some(at),
        forall|key: Seq<char>| #[trigger] spec_says_key(new, key) == spec_says_key(lines[at], key),
    ensures
        ({
            let after = lines.update(at, new);
            &&& spec_programs(after, spec_header(list), spec_key(scheme)) == spec_named(new)
            &&& spec_rest_stays(lines, after, list, scheme)
            &&& forall|m: int|
                m <= lines.len() ==> #[trigger] spec_over(after, m) == spec_over(lines, m)
        }),
{
    let after = lines.update(at, new);
    let n = lines.len() as int;
    let header = spec_header(list);
    let key = spec_key(scheme);
    lemma_entry(lines, n, header, key);
    lemma_key(scheme);
    assert(spec_says_key(lines[at], key));
    lemma_replaced(lines, at, new, key);
    lemma_over(lines, at);
    assert forall|h: Seq<char>, k: Seq<char>|
        h != header || k != key implies #[trigger] spec_programs(after, h, k) == spec_programs(
        lines,
        h,
        k,
    ) by {
        lemma_entry(lines, n, h, k);
    }
}

// KL-24. A new line right after the group's last header.
proof fn lemma_put_inserts(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
)
    requires
        edit matches ListEdit::Insert { at, line } && 0 < at <= lines.len() && spec_trim(
            lines[at - 1],
        ) == spec_header(list) && line@ == spec_own_line(scheme) && forall|k: int|
            at <= k < lines.len() ==> spec_trim(#[trigger] lines[k]) != spec_header(list),
        spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme)) is None,
    ensures
        spec_puts_in(lines, list, scheme, edit),
{
    let header = spec_header(list);
    let key = spec_key(scheme);
    if let ListEdit::Insert { at, line } = edit {
        let at = at as int;
        let new = line@;
        let after = lines.insert(at, new);
        lemma_header(list);
        lemma_key(scheme);
        lemma_own_line(scheme);
        let begins = lemma_says_key(new, key);
        lemma_inserted(lines, at, new);
        lemma_entry_inserted(lines, at, new, at, header, key);
        lemma_over(after, at);
        assert(after[at] == new);
        assert(spec_under(lines, at, header));
        assert forall|h: Seq<char>, k: Seq<char>| #[trigger]
            spec_is_entry(after, at, h, k) <==> h == header && k == key by {
            assert(spec_in_group(after, at, h) <==> h == header);
        }
        assert(spec_programs(after, header, key) == seq![DESKTOP_FILE@]);
        assert(Seq::empty().push(DESKTOP_FILE@) =~= seq![DESKTOP_FILE@]);
        assert(spec_rest_stays(lines, after, list, scheme));
    }
}

// KL-24. A new group after the last line.
proof fn lemma_appended(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    h: Seq<char>,
    k: Seq<char>,
)
    requires
        forall|k: int| 0 <= k < lines.len() ==> spec_trim(#[trigger] lines[k]) != spec_header(list),
    ensures
        ({
            let after = lines + seq![spec_header(list), spec_own_line(scheme), Seq::empty()];
            spec_programs(after, h, k) == if h == spec_header(list) && k == spec_key(scheme) {
                spec_programs(lines, h, k).push(DESKTOP_FILE@)
            } else {
                spec_programs(lines, h, k)
            }
        }),
        spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme)) is None,
{
    let header = spec_header(list);
    let key = spec_key(scheme);
    let new = spec_own_line(scheme);
    let after = lines + seq![header, new, Seq::empty()];
    let n = lines.len() as int;
    lemma_header(list);
    lemma_key(scheme);
    lemma_own_line(scheme);
    let begins = lemma_says_key(new, key);
    lemma_over_same(after, lines, n);
    assert forall|j: int| 0 <= j < n implies #[trigger] spec_is_entry(after, j, h, k)
        == spec_is_entry(lines, j, h, k) by {
        lemma_over(after, j);
        lemma_over(lines, j);
        assert(spec_over(after, j) == spec_over(lines, j));
    }
    lemma_entry_same(after, lines, n, h, k);
    assert(after[n] == header && after[n + 1] == new && after[n + 2] == Seq::<char>::empty());
    assert(!spec_is_entry(after, n, h, k));
    lemma_over(after, n + 1);
    assert(spec_over(after, n + 1) == Some(header));
    assert(spec_is_entry(after, n + 1, h, k) <==> h == header && k == key);
    assert(!spec_is_entry(after, n + 2, h, k));
    assert(spec_entry(after, n + 1, h, k) == spec_entry(lines, n, h, k));
    assert(spec_entry(after, n + 2, h, k) == if h == header && k == key {
        Some(n + 1)
    } else {
        spec_entry(lines, n, h, k)
    });
    assert(spec_entry(after, n + 3, h, k) == spec_entry(after, n + 2, h, k));
    lemma_entry(lines, n, h, k);
    lemma_entry(lines, n, header, key);
    if let Some(at) = spec_entry(lines, n, header, key) {
        lemma_over(lines, at);
        lemma_over_is_one(lines, at);
    }
    if let Some(at) = spec_entry(lines, n, h, k) {
        assert(after[at] == lines[at]);
    }
    assert(Seq::empty().push(DESKTOP_FILE@) =~= seq![DESKTOP_FILE@]);
}

// What a line stands under is one of the lines before it.
proof fn lemma_over_is_one(lines: Seq<Seq<char>>, n: int)
    requires
        n <= lines.len(),
    ensures
        spec_over(lines, n) matches Some(line) ==> exists|k: int|
            0 <= k < n && #[trigger] lines[k] == line,
    decreases n,
{
    if n > 0 {
        lemma_over_is_one(lines, n - 1);
    }
}

// KL-24. A value without Kyubi names what it named, without Kyubi, and begins and ends so
// that a line keeps it.
proof fn lemma_value_without(value: Seq<char>)
    ensures
        ({
            let less = spec_value_without(value);
            &&& spec_kept(spec_pieces(less)) == spec_without(spec_kept(spec_pieces(value)))
            &&& less.len() > 0 ==> !spec_blank(less[0])
            &&& less.len() > 0 ==> less.last() == ';' || value.len() > 0 && less.last()
                == value.last()
        }),
{
    let kyubi = DESKTOP_FILE@;
    let less = spec_value_without(value);
    let pieces = spec_pieces(value);
    let empty = Seq::<char>::empty();
    let first = pieces.drop_last();
    lemma_pieces(value);
    lemma_others(pieces);
    lemma_kept_without(pieces);
    lemma_without_whole(first);
    let last = if pieces.last() == kyubi {
        empty
    } else {
        pieces.last()
    };
    let left = spec_without(first).push(last);
    assert(left.drop_last() =~= spec_without(first));
    let joined = spec_join(left);
    lemma_join(left);
    lemma_join_ends(left);
    lemma_join_ends(pieces);
    assert(spec_kept(left) == spec_kept(spec_without(pieces)));
    reveal_strlit("");
    reveal_strlit(";");
    if left[0].len() > 0 && spec_blank(left[0][0]) {
        assert(less =~= empty.push(';') + joined);
        lemma_pieces_joined(empty, joined);
        lemma_kept_joined(seq![empty], left);
        lemma_kept_one(empty);
        assert(Seq::empty() + spec_kept(left) =~= spec_kept(left));
    } else {
        assert(less =~= joined);
    }
}

// KL-24. The line that counts goes.
proof fn lemma_take_removes(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme, at: int)
    requires
        spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme)) == Some(at),
        spec_entry(lines, at, spec_header(list), spec_key(scheme)) is None,
    ensures
        spec_programs(lines.remove(at), spec_header(list), spec_key(scheme)).len() == 0,
        spec_rest_stays(lines, lines.remove(at), list, scheme),
{
    let header = spec_header(list);
    let key = spec_key(scheme);
    lemma_key(scheme);
    lemma_entry(lines, lines.len() as int, header, key);
    let old = lines[at];
    let less = lines.remove(at);
    let n = less.len() as int;
    assert(spec_says_key(old, key));
    let begins = lemma_says_key(old, key);
    assert(less.insert(at, old) =~= lines);
    lemma_inserted(less, at, old);
    lemma_entry_inserted(less, at, old, n, header, key);
    lemma_entry(less, n, header, key);
    if let Some(k) = spec_entry(less, n, header, key) {
        assert(k < at);
        lemma_over_same(less, lines, at);
        lemma_over(less, k);
        lemma_over(lines, k);
        assert(spec_over(less, k) == spec_over(lines, k));
        lemma_entry(lines, at, header, key);
        assert(spec_is_entry(lines, k, header, key));
    }
    lemma_over(lines, at);
    assert forall|h: Seq<char>, k: Seq<char>|
        h != header || k != key implies #[trigger] spec_programs(less, h, k) == spec_programs(
        lines,
        h,
        k,
    ) by {
        assert(!spec_is_entry(lines, at, h, k));
    }
}

/// KL-24. Put in and taken out again, Kyubi leaves every list with the programs it had,
/// in their order, where it was not among them before; and put in twice, it is there
/// once.
pub proof fn lemma_kl24_out_after_in_gives_back(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    first: ListEdit,
    again: ListEdit,
    out: ListEdit,
)
    requires
        spec_puts_in(lines, list, scheme, first),
        spec_puts_in(spec_edited(lines, first), list, scheme, again),
        spec_takes_out(spec_edited(lines, first), list, scheme, out),
        !spec_programs(lines, spec_header(list), spec_key(scheme)).contains(DESKTOP_FILE@),
    ensures
        again is Keep,
        forall|header: Seq<char>, key: Seq<char>| #[trigger]
            spec_programs(spec_edited(spec_edited(lines, first), out), header, key)
                == spec_programs(lines, header, key),
{
    let kyubi = DESKTOP_FILE@;
    let own = spec_header(list);
    let own_key = spec_key(scheme);
    let programs = spec_programs(lines, own, own_key);
    let one = spec_edited(lines, first);
    let two = spec_edited(one, out);
    lemma_others(programs);
    lemma_without_none(programs);
    if spec_broken(lines, list, scheme) {
        lemma_nothing_put_in(lines, list, scheme, first);
        lemma_nothing_put_in(lines, list, scheme, again);
    } else {
        assert(programs.push(kyubi)[programs.len() as int] == kyubi);
        lemma_nothing_put_in(one, list, scheme, again);
        lemma_others(programs.push(kyubi));
        assert(programs.push(kyubi).drop_last() =~= programs);
    }
    assert forall|header: Seq<char>, key: Seq<char>| #[trigger]
        spec_programs(two, header, key) == spec_programs(lines, header, key) by {
        if header != own || key != own_key {
            assert(spec_programs(two, header, key) == spec_programs(one, header, key));
        }
    }
}

// KL-24. Whether the line that counts ends with a lone backslash.
spec fn spec_broken(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme) -> bool {
    spec_entry(lines, lines.len() as int, spec_header(list), spec_key(scheme)) matches Some(at)
        && spec_escapes(spec_line_value(lines[at]))
}

// KL-24. Where Kyubi is there, or cannot be put in, nothing is done.
proof fn lemma_nothing_put_in(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
)
    requires
        spec_puts_in(lines, list, scheme, edit),
        spec_programs(lines, spec_header(list), spec_key(scheme)).contains(DESKTOP_FILE@)
            || spec_broken(lines, list, scheme),
    ensures
        edit is Keep,
{
    let header = spec_header(list);
    let key = spec_key(scheme);
    lemma_entry(lines, lines.len() as int, header, key);
    match edit {
        ListEdit::Replace { at, line } => {
            let old = lines[at as int];
            lemma_longer_line(old, line@);
            lemma_put_replaces(lines, list, scheme, at as int, line@);
            assert(spec_named(old).push(DESKTOP_FILE@).len() != spec_named(old).len());
        },
        ListEdit::Append { .. } => {
            lemma_appended(lines, list, scheme, header, key);
        },
        _ => {},
    }
}

/// KL-24, KL-25. Where no other program is named, putting Kyubi in names none: an edit
/// of Kyubi's own is never taken for another program's at the next start.
pub proof fn lemma_kl25_kyubi_is_not_another(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
    k: int,
)
    requires
        spec_puts_in(lines, list, scheme, edit),
        forall|at: int|
            0 <= at < lines.len() ==> !#[trigger] spec_names_another(
                lines,
                at,
                NamingFile::List,
                scheme,
            ),
        0 <= k < spec_edited(lines, edit).len(),
    ensures
        !spec_names_another(spec_edited(lines, edit), k, NamingFile::List, scheme),
{
    match edit {
        ListEdit::Replace { at, line } => {
            lemma_replaced_is_not_another(lines, list, scheme, edit, k);
        },
        ListEdit::Insert { at, line } => {
            lemma_inserted_is_not_another(lines, list, scheme, at as int, k);
        },
        ListEdit::Append { header, line } => {
            lemma_appended_is_not_another(lines, list, scheme, k);
        },
        _ => {
            assert(!spec_names_another(lines, k, NamingFile::List, scheme));
        },
    }
}

// KL-25. Whether no line may name another program.
spec fn spec_none_other(lines: Seq<Seq<char>>, scheme: LinkScheme) -> bool {
    forall|at: int|
        0 <= at < lines.len() ==> !#[trigger] spec_names_another(
            lines,
            at,
            NamingFile::List,
            scheme,
        )
}

// KL-25. A line that is the same under the same header names what it did.
proof fn lemma_same_line(
    lines: Seq<Seq<char>>,
    k: int,
    after: Seq<Seq<char>>,
    m: int,
    scheme: LinkScheme,
)
    requires
        spec_none_other(lines, scheme),
        0 <= k < lines.len(),
        lines[k] == after[m],
        spec_over(lines, k) == spec_over(after, m),
    ensures
        !spec_names_another(after, m, NamingFile::List, scheme),
{
    lemma_over(lines, k);
    lemma_over(after, m);
    assert(!spec_names_another(lines, k, NamingFile::List, scheme));
}

proof fn lemma_replaced_is_not_another(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
    k: int,
)
    requires
        spec_puts_in(lines, list, scheme, edit),
        edit is Replace,
        spec_none_other(lines, scheme),
        0 <= k < lines.len(),
    ensures
        !spec_names_another(spec_edited(lines, edit), k, NamingFile::List, scheme),
{
    hide(spec_mentions);
    hide(spec_trim);
    hide(spec_cut);
    let header = spec_header(list);
    let key = spec_key(scheme);
    lemma_entry(lines, lines.len() as int, header, key);
    if spec_broken(lines, list, scheme) {
        lemma_nothing_put_in(lines, list, scheme, edit);
    }
    if let ListEdit::Replace { at, line } = edit {
        let at = at as int;
        lemma_longer_line(lines[at], line@);
        lemma_put_replaces(lines, list, scheme, at, line@);
        let after = lines.update(at, line@);
        assert(spec_over(after, k) == spec_over(lines, k));
        if k == at {
            lemma_header(list);
            assert(!spec_names_another(lines, at, NamingFile::List, scheme));
            lemma_entry_names(lines, at, header, scheme);
            assert(spec_says_key(line@, key));
            assert(spec_only_kyubi(line@, scheme));
        } else {
            lemma_same_line(lines, k, after, k, scheme);
        }
    }
}

// KL-25. The line that names Kyubi alone names no other, wherever it stands.
proof fn lemma_own_line_is_not_another(lines: Seq<Seq<char>>, k: int, scheme: LinkScheme)
    requires
        lines[k] == spec_own_line(scheme),
    ensures
        !spec_names_another(lines, k, NamingFile::List, scheme),
        spec_plain(lines[k]),
{
    hide(spec_mentions);
    hide(spec_cut);
    lemma_key(scheme);
    lemma_own_line(scheme);
    let begins = lemma_says_key(lines[k], spec_key(scheme));
    assert(spec_only_kyubi(lines[k], scheme));
}

proof fn lemma_inserted_is_not_another(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    at: int,
    k: int,
)
    requires
        spec_none_other(lines, scheme),
        0 <= at <= lines.len(),
        0 <= k <= lines.len(),
    ensures
        !spec_names_another(lines.insert(at, spec_own_line(scheme)), k, NamingFile::List, scheme),
{
    hide(spec_names_another);
    hide(spec_own_line);
    let new = spec_own_line(scheme);
    let after = lines.insert(at, new);
    lemma_own_line_is_not_another(after, at, scheme);
    if k > at {
        lemma_entry_inserted(lines, at, new, k - 1, spec_header(list), spec_key(scheme));
        lemma_same_line(lines, k - 1, after, k, scheme);
    } else if k < at {
        lemma_over_same(after, lines, k);
        assert(spec_over(after, k) == spec_over(lines, k));
        lemma_same_line(lines, k, after, k, scheme);
    }
}

proof fn lemma_appended_is_not_another(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    k: int,
)
    requires
        spec_none_other(lines, scheme),
        0 <= k < lines.len() + 3,
    ensures
        ({
            let after = lines + seq![spec_header(list), spec_own_line(scheme), Seq::empty()];
            !spec_names_another(after, k, NamingFile::List, scheme)
        }),
{
    hide(spec_mentions);
    hide(spec_cut);
    let n = lines.len() as int;
    let after = lines + seq![spec_header(list), spec_own_line(scheme), Seq::empty()];
    if k < n {
        lemma_over_same(after, lines, k);
        assert(spec_over(after, k) == spec_over(lines, k));
        lemma_same_line(lines, k, after, k, scheme);
    } else if k == n + 1 {
        lemma_own_line_is_not_another(after, k, scheme);
    } else {
        lemma_header(list);
        assert(!after[k].contains('x'));
        if spec_mentions(after[k], scheme) {
            lemma_mentions(after[k], scheme);
        }
    }
}

// What follows has the lists and the readings in values: the same functions once more,
// without a literal, an `exists` or a comparison of characters, which `compute_only` does
// not work out, and each text as its characters.
// The end of a desktop file's name.
spec fn spelled_ending() -> Seq<char> {
    seq!['.', 'd', 'e', 's', 'k', 't', 'o', 'p']
}

// A scheme's key.
spec fn spelled_key(scheme: LinkScheme) -> Seq<char> {
    seq!['x', '-', 's', 'c', 'h', 'e', 'm', 'e', '-', 'h', 'a', 'n', 'd', 'l'] + seq!['e', 'r', '/']
        + match scheme {
        LinkScheme::Matrix => seq!['m', 'a', 't', 'r', 'i', 'x'],
        LinkScheme::Kyubi => seq!['k', 'y', 'u', 'b', 'i'],
    }
}

// The header of a list's group.
spec fn spelled_header(list: LinkList) -> Seq<char> {
    match list {
        LinkList::Added => seq![
            '[',
            'A',
            'd',
            'd',
            'e',
            'd',
            ' ',
            'A',
            's',
            's',
            'o',
            'c',
            'i',
            'a',
        ] + seq!['t', 'i', 'o', 'n', 's', ']'],
        LinkList::Default => seq![
            '[',
            'D',
            'e',
            'f',
            'a',
            'u',
            'l',
            't',
            ' ',
            'A',
            'p',
            'p',
            'l',
            'i',
        ] + seq!['c', 'a', 't', 'i', 'o', 'n', 's', ']'],
    }
}

proof fn lemma_spelled()
    ensures
        forall|scheme: LinkScheme| #[trigger] spec_key(scheme) == spelled_key(scheme),
        forall|list: LinkList| #[trigger] spec_header(list) == spelled_header(list),
{
    assert forall|scheme: LinkScheme| #[trigger] spec_key(scheme) == spelled_key(scheme) by {
        reveal_strlit("x-scheme-handler/matrix");
        reveal_strlit("x-scheme-handler/kyubi");
        assert(spec_key(scheme) =~= spelled_key(scheme));
    }
    assert forall|list: LinkList| #[trigger] spec_header(list) == spelled_header(list) by {
        reveal_strlit("[Added Associations]");
        reveal_strlit("[Default Applications]");
        assert(spec_header(list) =~= spelled_header(list));
    }
}

// The value of a line.
spec fn computed_value(line: Seq<char>) -> Seq<char> {
    let body = if line.len() > 0 && line.last() == '\r' {
        line.drop_last()
    } else {
        line
    };
    spec_after_blanks(body.skip(spec_cut(line, '=')[0].len() as int + 1))
}

spec fn computed_named(line: Seq<char>) -> Seq<Seq<char>> {
    spec_kept(spec_pieces(computed_value(line)))
}

proof fn lemma_computed_value(line: Seq<char>)
    ensures
        line.contains('=') <==> spec_cut(line, '=').len() > 1,
        line.contains('=') ==> computed_value(line) == spec_line_value(line) && computed_named(line)
            == spec_named(line),
{
    hide(spec_pieces);
    hide(spec_trim);
    hide(spec_kept);
    hide(spec_after_blanks);
    hide(spec_escapes);
    if line.contains('=') {
        let equals = lemma_first_equals(line);
        lemma_before_equals(line, equals);
        lemma_equals_cuts(line, equals);
        lemma_line_end(line);
        let rest = spec_line_body(line).skip(equals + 1);
        let blanks = lemma_after_blanks(rest);
        assert(spec_line_body(line).skip(spec_value_at(line)) =~= rest.skip(blanks));
        lemma_named(line, DESKTOP_FILE@);
    } else {
        lemma_cut_whole(line, '=');
    }
}

proof fn lemma_equals_cuts(line: Seq<char>, equals: int)
    requires
        spec_first_equals(line, equals),
    ensures
        spec_cut(line, '=').len() > 1,
{
    let key = line.take(equals);
    let rest = line.skip(equals + 1);
    lemma_cut_joined(key, rest, '=');
    lemma_cut_whole(key, '=');
    assert(line =~= key.push('=') + rest);
}

// Whether a name is one of these.
spec fn computed_holds(names: Seq<Seq<char>>, name: Seq<char>) -> bool
    decreases names.len(),
{
    names.len() > 0 && (names.last() == name || computed_holds(names.drop_last(), name))
}

proof fn lemma_computed_holds(names: Seq<Seq<char>>, name: Seq<char>)
    ensures
        computed_holds(names, name) == names.contains(name),
    decreases names.len(),
{
    if names.len() > 0 {
        lemma_computed_holds(names.drop_last(), name);
        lemma_push_holds(names.drop_last(), names.last(), name);
        assert(names.drop_last().push(names.last()) =~= names);
    }
}

// Whether a line that has a value names Kyubi.
spec fn computed_kyubi_in(line: Seq<char>) -> Option<bool> {
    if spec_cut(line, '=').len() > 1 {
        Some(computed_holds(computed_named(line), spec_kyubi()))
    } else {
        None
    }
}

proof fn lemma_computed_kyubi_in(line: Seq<char>)
    ensures
        computed_kyubi_in(line) matches Some(is) ==> is == spec_named(line).contains(DESKTOP_FILE@)
            && spec_named(line) == computed_named(line),
{
    lemma_kyubi();
    lemma_computed_value(line);
    lemma_computed_holds(computed_named(line), spec_kyubi());
}

// The place of the line that counts.
spec fn computed_entry(lines: Seq<Seq<char>>, n: int, header: Seq<char>, key: Seq<char>) -> Option<
    int,
>
    decreases n,
{
    if n <= 0 {
        None
    } else {
        let cut = spec_cut(lines[n - 1], '=');
        if cut.len() > 1 && spec_trim(cut[0]) == key && spec_in_group(lines, n - 1, header) {
            Some(n - 1)
        } else {
            computed_entry(lines, n - 1, header, key)
        }
    }
}

proof fn lemma_computed_entry(lines: Seq<Seq<char>>, n: int, header: Seq<char>, key: Seq<char>)
    ensures
        computed_entry(lines, n, header, key) == spec_entry(lines, n, header, key),
    decreases n,
{
    if n > 0 {
        lemma_computed_entry(lines, n - 1, header, key);
        lemma_computed_value(lines[n - 1]);
    }
}

// What a list has for a scheme.
spec fn computed_programs(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme) -> Seq<
    Seq<char>,
> {
    let entry = computed_entry(
        lines,
        lines.len() as int,
        spelled_header(list),
        spelled_key(scheme),
    );
    match entry {
        Some(at) => computed_named(lines[at]),
        None => Seq::empty(),
    }
}

proof fn lemma_computed_programs(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme)
    ensures
        spec_programs(lines, spec_header(list), spec_key(scheme)) == computed_programs(
            lines,
            list,
            scheme,
        ),
{
    let n = lines.len() as int;
    lemma_spelled();
    lemma_computed_entry(lines, n, spec_header(list), spec_key(scheme));
    lemma_entry(lines, n, spec_header(list), spec_key(scheme));
    if let Some(at) = spec_entry(lines, n, spec_header(list), spec_key(scheme)) {
        lemma_computed_value(lines[at]);
    }
}

// The last of the first `n` lines that is a header.
spec fn computed_header(lines: Seq<Seq<char>>, n: int, header: Seq<char>) -> Option<int>
    decreases n,
{
    if n <= 0 {
        None
    } else if spec_trim(lines[n - 1]) == header {
        Some(n - 1)
    } else {
        computed_header(lines, n - 1, header)
    }
}

proof fn lemma_computed_header(lines: Seq<Seq<char>>, n: int, header: Seq<char>)
    ensures
        match computed_header(lines, n, header) {
            Some(at) => 0 <= at < n && spec_trim(lines[at]) == header && forall|k: int|
                at < k < n ==> spec_trim(#[trigger] lines[k]) != header,
            None => forall|k: int| 0 <= k < n ==> spec_trim(#[trigger] lines[k]) != header,
        },
    decreases n,
{
    if n > 0 {
        lemma_computed_header(lines, n - 1, header);
    }
}

// What a line ends with that is no part of it.
spec fn computed_end(line: Seq<char>) -> Seq<char> {
    if line.len() > 0 && line.last() == '\r' {
        seq!['\r']
    } else {
        seq![]
    }
}

proof fn lemma_computed_end(line: Seq<char>)
    ensures
        computed_end(line) == spec_line_end(line),
{
    reveal_strlit("\r");
    reveal_strlit("");
    assert(computed_end(line) =~= spec_line_end(line));
}

// The lines after Kyubi was put in.
spec fn computed_put_in(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme) -> Seq<
    Seq<char>,
> {
    let n = lines.len() as int;
    let header = spelled_header(list);
    let key = spelled_key(scheme);
    let own = key + seq!['='] + spec_kyubi() + seq![';'];
    match computed_entry(lines, n, header, key) {
        Some(at) => {
            let old = lines[at];
            let value = computed_value(old);
            let end = computed_end(old);
            if computed_holds(computed_named(old), spec_kyubi()) || spec_escapes(value) {
                lines
            } else {
                lines.update(
                    at,
                    old.take(old.len() - end.len()) + (if value.len() == 0 || value.last() == ';'
                        && !spec_escapes(value.drop_last()) {
                        seq![]
                    } else {
                        seq![';']
                    }) + spec_kyubi() + seq![';'] + end,
                )
            }
        },
        None => match computed_header(lines, n, header) {
            Some(at) => lines.insert(at + 1, own),
            None => lines + seq![header, own, Seq::empty()],
        },
    }
}

proof fn lemma_computed_put_in(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
)
    ensures
        spec_puts_in(lines, list, scheme, edit) ==> spec_edited(lines, edit) == computed_put_in(
            lines,
            list,
            scheme,
        ),
{
    hide(spec_pieces);
    hide(spec_cut);
    hide(spec_kept);
    hide(spec_after_blanks);
    if spec_puts_in(lines, list, scheme, edit) {
        let n = lines.len() as int;
        let header = spec_header(list);
        let key = spec_key(scheme);
        lemma_spelled();
        lemma_kyubi();
        reveal_strlit("");
        reveal_strlit(";");
        reveal_strlit("=");
        lemma_computed_entry(lines, n, header, key);
        lemma_entry(lines, n, header, key);
        lemma_computed_header(lines, n, header);
        assert(""@ =~= Seq::empty());
        assert(";"@ =~= seq![';']);
        assert("="@ =~= seq!['=']);
        if let Some(at) = spec_entry(lines, n, header, key) {
            let old = lines[at];
            lemma_computed_value(old);
            lemma_computed_end(old);
            lemma_computed_holds(computed_named(old), spec_kyubi());
            if spec_named(old).contains(DESKTOP_FILE@) || spec_escapes(spec_line_value(old)) {
                lemma_nothing_put_in(lines, list, scheme, edit);
            } else if edit is Append {
                lemma_appended(lines, list, scheme, header, key);
            }
        } else if let ListEdit::Insert { at, line } = edit {
            let last = computed_header(lines, n, header);
            assert(lines[at - 1] == lines[last.unwrap()]);
            assert(last == Some(at - 1));
        } else if let ListEdit::Append { header: first, line } = edit {
            assert(computed_header(lines, n, header) is None);
        }
    }
}

// The pieces that are not Kyubi.
spec fn computed_without(pieces: Seq<Seq<char>>) -> Seq<Seq<char>>
    decreases pieces.len(),
{
    if pieces.len() == 0 {
        Seq::empty()
    } else if pieces.last() != spec_kyubi() {
        computed_without(pieces.drop_last()).push(pieces.last())
    } else {
        computed_without(pieces.drop_last())
    }
}

proof fn lemma_computed_without(pieces: Seq<Seq<char>>)
    ensures
        computed_without(pieces) == spec_without(pieces),
    decreases pieces.len(),
{
    lemma_kyubi();
    if pieces.len() > 0 {
        lemma_computed_without(pieces.drop_last());
    }
}

// A value without Kyubi.
spec fn computed_value_without(value: Seq<char>) -> Seq<char> {
    let pieces = spec_pieces(value);
    let kept = computed_without(pieces);
    let left = if pieces.last() == spec_kyubi() {
        kept.push(Seq::empty())
    } else {
        kept
    };
    (if left[0].len() > 0 && spec_blank(left[0][0]) {
        seq![';']
    } else {
        seq![]
    }) + spec_join(left)
}

proof fn lemma_computed_value_without(value: Seq<char>)
    ensures
        computed_value_without(value) == spec_value_without(value),
{
    lemma_kyubi();
    lemma_others(spec_pieces(value));
    lemma_computed_without(spec_pieces(value));
    reveal_strlit("");
    reveal_strlit(";");
    assert(""@ =~= Seq::empty());
    assert(";"@ =~= seq![';']);
}

// The lines after Kyubi was taken out.
spec fn computed_take_out(lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme) -> Seq<
    Seq<char>,
> {
    let header = spelled_header(list);
    let key = spelled_key(scheme);
    match computed_entry(lines, lines.len() as int, header, key) {
        Some(at) => {
            let old = lines[at];
            let value = computed_value(old);
            let end = computed_end(old);
            let named = computed_named(old);
            if !computed_holds(named, spec_kyubi()) {
                lines
            } else if computed_without(named).len() == 0 && computed_entry(
                lines,
                at,
                header,
                key,
            ) is None {
                lines.remove(at)
            } else {
                lines.update(
                    at,
                    old.take(old.len() - end.len() - value.len()) + computed_value_without(value)
                        + end,
                )
            }
        },
        None => lines,
    }
}

proof fn lemma_computed_take_out(
    lines: Seq<Seq<char>>,
    list: LinkList,
    scheme: LinkScheme,
    edit: ListEdit,
)
    ensures
        spec_takes_out(lines, list, scheme, edit) ==> spec_edited(lines, edit) == computed_take_out(
            lines,
            list,
            scheme,
        ),
{
    hide(spec_pieces);
    hide(spec_cut);
    hide(spec_trim);
    hide(spec_kept);
    hide(spec_without);
    hide(spec_after_blanks);
    if spec_takes_out(lines, list, scheme, edit) {
        let n = lines.len() as int;
        let header = spec_header(list);
        let key = spec_key(scheme);
        lemma_spelled();
        lemma_kyubi();
        lemma_computed_entry(lines, n, header, key);
        lemma_entry(lines, n, header, key);
        if let Some(at) = spec_entry(lines, n, header, key) {
            let old = lines[at];
            let equals = lemma_value(old);
            lemma_line_end(old);
            lemma_computed_value(old);
            lemma_computed_end(old);
            lemma_computed_holds(computed_named(old), spec_kyubi());
            lemma_computed_entry(lines, at, header, key);
            lemma_others(spec_named(old));
            lemma_computed_without(spec_named(old));
            lemma_computed_value_without(spec_line_value(old));
        }
    }
}

// The lines of the readings below, and what two of them name.
spec fn reading(n: int) -> Seq<char> {
    if n == 0 {
        seq!['k', '='] + spec_kyubi()
    } else if n == 1 {
        seq!['k', ' ', '=', ' ', '\t', '\u{B}', '\u{C}'] + spec_kyubi() + seq![';', 'a']
            + spelled_ending()
    } else if n == 2 {
        seq!['k', '=', 'a'] + spelled_ending() + seq![';'] + spec_kyubi() + seq!['\r']
    } else if n == 3 {
        seq!['k', '=', 'a'] + spelled_ending() + seq!['\\', '\\', ';'] + spec_kyubi() + seq![';']
    } else if n == 4 {
        seq!['k', '=', 'a'] + spelled_ending() + seq![';', ' '] + spec_kyubi()
    } else if n == 5 {
        seq!['k', '=', 'a'] + spelled_ending() + seq![';'] + spec_kyubi() + seq![' ', ';']
    } else if n == 6 {
        seq!['k', '=', 'a'] + spelled_ending() + seq![';'] + spec_kyubi() + seq!['\r', '\r']
    } else if n == 7 {
        seq!['k', '='] + spec_kyubi() + seq!['.', 'b', ';']
    } else if n == 8 {
        seq!['k', '=']
    } else if n == 9 {
        seq!['k', '=', 'x', '\\', ';'] + spec_kyubi()
    } else if n == 10 {
        seq!['x', '\\', ';'] + spec_kyubi()
    } else if n == 11 {
        seq!['k', '=', ';', 'a'] + spelled_ending() + seq![';', ';', ' ', ';', 'b']
            + spelled_ending() + seq!['\r']
    } else if n == 12 {
        seq!['a'] + spelled_ending()
    } else {
        seq!['b'] + spelled_ending()
    }
}

proof fn lemma_reading()
    ensures
        "k=kyubi-links.desktop"@ == reading(0),
        "k = \t\u{B}\u{C}kyubi-links.desktop;a.desktop"@ == reading(1),
        "k=a.desktop;kyubi-links.desktop\r"@ == reading(2),
        "k=a.desktop\\\\;kyubi-links.desktop;"@ == reading(3),
        "k=a.desktop; kyubi-links.desktop"@ == reading(4),
        "k=a.desktop;kyubi-links.desktop ;"@ == reading(5),
        "k=a.desktop;kyubi-links.desktop\r\r"@ == reading(6),
        "k=kyubi-links.desktop.b;"@ == reading(7),
        "k="@ == reading(8),
        "k=x\\;kyubi-links.desktop"@ == reading(9),
        "x\\;kyubi-links.desktop"@ == reading(10),
        "k=;a.desktop;; ;b.desktop\r"@ == reading(11),
        "a.desktop"@ == reading(12),
        "b.desktop"@ == reading(13),
{
    hide(reading);
    lemma_reading_a();
    lemma_reading_b();
    lemma_reading_c();
}

proof fn lemma_reading_a()
    ensures
        "k=kyubi-links.desktop"@ == reading(0),
        "k = \t\u{B}\u{C}kyubi-links.desktop;a.desktop"@ == reading(1),
        "k=a.desktop;kyubi-links.desktop\r"@ == reading(2),
        "k=a.desktop\\\\;kyubi-links.desktop;"@ == reading(3),
        "k=a.desktop; kyubi-links.desktop"@ == reading(4),
{
    hide(reading);
    assert("k=kyubi-links.desktop"@ =~= reading(0)) by {
        reveal(reading);
        reveal_strlit("k=kyubi-links.desktop");
    }
    assert("k = \t\u{B}\u{C}kyubi-links.desktop;a.desktop"@ =~= reading(1)) by {
        reveal(reading);
        reveal_strlit("k = \t\u{B}\u{C}kyubi-links.desktop;a.desktop");
    }
    assert("k=a.desktop;kyubi-links.desktop\r"@ =~= reading(2)) by {
        reveal(reading);
        reveal_strlit("k=a.desktop;kyubi-links.desktop\r");
    }
    assert("k=a.desktop\\\\;kyubi-links.desktop;"@ =~= reading(3)) by {
        reveal(reading);
        reveal_strlit("k=a.desktop\\\\;kyubi-links.desktop;");
    }
    assert("k=a.desktop; kyubi-links.desktop"@ =~= reading(4)) by {
        reveal(reading);
        reveal_strlit("k=a.desktop; kyubi-links.desktop");
    }
}

proof fn lemma_reading_b()
    ensures
        "k=a.desktop;kyubi-links.desktop ;"@ == reading(5),
        "k=a.desktop;kyubi-links.desktop\r\r"@ == reading(6),
        "k=kyubi-links.desktop.b;"@ == reading(7),
        "k="@ == reading(8),
        "k=x\\;kyubi-links.desktop"@ == reading(9),
{
    hide(reading);
    assert("k=a.desktop;kyubi-links.desktop ;"@ =~= reading(5)) by {
        reveal(reading);
        reveal_strlit("k=a.desktop;kyubi-links.desktop ;");
    }
    assert("k=a.desktop;kyubi-links.desktop\r\r"@ =~= reading(6)) by {
        reveal(reading);
        reveal_strlit("k=a.desktop;kyubi-links.desktop\r\r");
    }
    assert("k=kyubi-links.desktop.b;"@ =~= reading(7)) by {
        reveal(reading);
        reveal_strlit("k=kyubi-links.desktop.b;");
    }
    assert("k="@ =~= reading(8)) by {
        reveal(reading);
        reveal_strlit("k=");
    }
    assert("k=x\\;kyubi-links.desktop"@ =~= reading(9)) by {
        reveal(reading);
        reveal_strlit("k=x\\;kyubi-links.desktop");
    }
}

proof fn lemma_reading_c()
    ensures
        "x\\;kyubi-links.desktop"@ == reading(10),
        "k=;a.desktop;; ;b.desktop\r"@ == reading(11),
        "a.desktop"@ == reading(12),
        "b.desktop"@ == reading(13),
{
    hide(reading);
    assert("x\\;kyubi-links.desktop"@ =~= reading(10)) by {
        reveal(reading);
        reveal_strlit("x\\;kyubi-links.desktop");
    }
    assert("k=;a.desktop;; ;b.desktop\r"@ =~= reading(11)) by {
        reveal(reading);
        reveal_strlit("k=;a.desktop;; ;b.desktop\r");
    }
    assert("a.desktop"@ =~= reading(12)) by {
        reveal(reading);
        reveal_strlit("a.desktop");
    }
    assert("b.desktop"@ =~= reading(13)) by {
        reveal(reading);
        reveal_strlit("b.desktop");
    }
}

/// KL-24, in values: how a line is read. Blanks before the value are none of it, blanks
/// around a name are part of it, `\;` cuts nothing and `\\;` does, and one `\r` ends a
/// line and no more.
pub proof fn lemma_kl24_readings_in_values()
    ensures
        ({
            let kyubi_in = |line: Seq<char>| spec_named(line).contains(DESKTOP_FILE@);
            &&& kyubi_in("k=kyubi-links.desktop"@)
            &&& kyubi_in("k = \t\u{B}\u{C}kyubi-links.desktop;a.desktop"@)
            &&& kyubi_in("k=a.desktop;kyubi-links.desktop\r"@)
            &&& kyubi_in("k=a.desktop\\\\;kyubi-links.desktop;"@)
            &&& !kyubi_in("k=a.desktop; kyubi-links.desktop"@)
            &&& !kyubi_in("k=a.desktop;kyubi-links.desktop ;"@)
            &&& !kyubi_in("k=a.desktop;kyubi-links.desktop\r\r"@)
            &&& !kyubi_in("k=kyubi-links.desktop.b;"@)
            &&& !kyubi_in("k="@)
            &&& spec_named("k=x\\;kyubi-links.desktop"@) == seq!["x\\;kyubi-links.desktop"@]
            &&& spec_named("k=;a.desktop;; ;b.desktop\r"@) == seq!["a.desktop"@, "b.desktop"@]
        }),
{
    hide(reading);
    hide(spec_pieces);
    hide(spec_kept);
    lemma_kyubi();
    lemma_reading();
    assert(computed_kyubi_in(reading(0)) == Some(true)) by (compute_only);
    assert(computed_kyubi_in(reading(1)) == Some(true)) by (compute_only);
    assert(computed_kyubi_in(reading(2)) == Some(true)) by (compute_only);
    assert(computed_kyubi_in(reading(3)) == Some(true)) by (compute_only);
    assert(computed_kyubi_in(reading(4)) == Some(false)) by (compute_only);
    assert(computed_kyubi_in(reading(5)) == Some(false)) by (compute_only);
    assert(computed_kyubi_in(reading(6)) == Some(false)) by (compute_only);
    assert(computed_kyubi_in(reading(7)) == Some(false)) by (compute_only);
    assert(computed_kyubi_in(reading(8)) == Some(false)) by (compute_only);
    assert(computed_kyubi_in(reading(9)) is Some) by (compute_only);
    assert(computed_kyubi_in(reading(11)) is Some) by (compute_only);
    assert(computed_named(reading(9)) == seq![reading(10)]) by (compute_only);
    assert(computed_named(reading(11)) == seq![reading(12), reading(13)]) by (compute_only);
    lemma_computed_kyubi_in(reading(0));
    lemma_computed_kyubi_in(reading(1));
    lemma_computed_kyubi_in(reading(2));
    lemma_computed_kyubi_in(reading(3));
    lemma_computed_kyubi_in(reading(4));
    lemma_computed_kyubi_in(reading(5));
    lemma_computed_kyubi_in(reading(6));
    lemma_computed_kyubi_in(reading(7));
    lemma_computed_kyubi_in(reading(8));
    lemma_computed_kyubi_in(reading(9));
    lemma_computed_kyubi_in(reading(11));
}

// The lines of the lists below, and what they name.
spec fn listed_line(n: int) -> Seq<char> {
    if n == 0 {
        spelled_header(LinkList::Added)
    } else if n == 1 {
        seq!['#', ' '] + spelled_key(LinkScheme::Kyubi) + seq!['=', 'a'] + spelled_ending()
    } else if n == 2 {
        spelled_key(LinkScheme::Matrix) + seq![' ', '=', ' ', 'b'] + spelled_ending() + seq![
            ';',
            ' ',
            'c',
        ] + spelled_ending() + seq![';', 'b'] + spelled_ending()
    } else if n == 3 {
        spelled_key(LinkScheme::Matrix) + seq!['2', '=', 'd'] + spelled_ending() + seq![';']
    } else if n == 4 {
        seq![]
    } else if n == 5 {
        seq![' '] + spelled_header(LinkList::Default) + seq!['\r']
    } else if n == 6 {
        spelled_key(LinkScheme::Matrix) + seq!['=', 'e'] + spelled_ending() + seq![';']
    } else if n == 7 {
        seq!['t', 'e', 'x', 't', '/', 'p', 'l', 'a', 'i', 'n', '=', 'f'] + spelled_ending()
    } else if n == 8 {
        spelled_key(LinkScheme::Matrix) + seq!['=', 'g'] + spelled_ending() + seq![';']
            + spec_kyubi() + seq![';', 'h'] + spelled_ending()
    } else if n == 9 {
        spelled_header(LinkList::Default)
    } else if n == 10 {
        spelled_key(LinkScheme::Kyubi) + seq!['='] + spec_kyubi() + seq![';']
    } else if n == 11 {
        spelled_header(LinkList::Default) + seq!['\r']
    } else if n == 12 {
        spelled_key(LinkScheme::Kyubi) + seq!['=', 'a'] + spelled_ending() + seq![';', '\r']
    } else if n == 13 {
        spelled_key(LinkScheme::Kyubi) + seq!['='] + spec_kyubi() + seq![';', ' ', 'a']
            + spelled_ending() + seq![';'] + spec_kyubi()
    } else if n == 14 {
        seq!['b'] + spelled_ending()
    } else if n == 15 {
        seq![' ', 'c'] + spelled_ending()
    } else if n == 16 {
        seq!['g'] + spelled_ending()
    } else if n == 17 {
        seq!['h'] + spelled_ending()
    } else if n == 18 {
        spelled_key(LinkScheme::Matrix) + seq![' ', '=', ' ', 'b'] + spelled_ending() + seq![
            ';',
            ' ',
            'c',
        ] + spelled_ending() + seq![';', 'b'] + spelled_ending() + seq![';'] + spec_kyubi() + seq![
            ';',
        ]
    } else if n == 19 {
        spelled_key(LinkScheme::Matrix) + seq!['=', 'g'] + spelled_ending() + seq![';', 'h']
            + spelled_ending()
    } else if n == 20 {
        spelled_key(LinkScheme::Kyubi) + seq!['=', 'a'] + spelled_ending() + seq![';']
            + spec_kyubi() + seq![';', '\r']
    } else {
        spelled_key(LinkScheme::Kyubi) + seq!['=', ';', ' ', 'a'] + spelled_ending() + seq![';']
    }
}

proof fn lemma_listed_line()
    ensures
        "[Added Associations]"@ == listed_line(0),
        "# x-scheme-handler/kyubi=a.desktop"@ == listed_line(1),
        "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop"@ == listed_line(2),
        "x-scheme-handler/matrix2=d.desktop;"@ == listed_line(3),
        ""@ == listed_line(4),
        " [Default Applications]\r"@ == listed_line(5),
        "x-scheme-handler/matrix=e.desktop;"@ == listed_line(6),
        "text/plain=f.desktop"@ == listed_line(7),
        "x-scheme-handler/matrix=g.desktop;kyubi-links.desktop;h.desktop"@ == listed_line(8),
        "[Default Applications]"@ == listed_line(9),
        "x-scheme-handler/kyubi=kyubi-links.desktop;"@ == listed_line(10),
        "[Default Applications]\r"@ == listed_line(11),
        "x-scheme-handler/kyubi=a.desktop;\r"@ == listed_line(12),
        "x-scheme-handler/kyubi=kyubi-links.desktop; a.desktop;kyubi-links.desktop"@ == listed_line(
            13,
        ),
        "b.desktop"@ == listed_line(14),
        " c.desktop"@ == listed_line(15),
        "g.desktop"@ == listed_line(16),
        "h.desktop"@ == listed_line(17),
        "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop;kyubi-links.desktop;"@
            == listed_line(18),
        "x-scheme-handler/matrix=g.desktop;h.desktop"@ == listed_line(19),
        "x-scheme-handler/kyubi=a.desktop;kyubi-links.desktop;\r"@ == listed_line(20),
        "x-scheme-handler/kyubi=; a.desktop;"@ == listed_line(21),
{
    hide(listed_line);
    lemma_listed_line_a();
    lemma_listed_line_b();
    lemma_listed_line_c();
    lemma_listed_line_d();
    lemma_listed_line_e();
}

proof fn lemma_listed_line_a()
    ensures
        "[Added Associations]"@ == listed_line(0),
        "# x-scheme-handler/kyubi=a.desktop"@ == listed_line(1),
        "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop"@ == listed_line(2),
        "x-scheme-handler/matrix2=d.desktop;"@ == listed_line(3),
        ""@ == listed_line(4),
{
    hide(listed_line);
    assert("[Added Associations]"@ =~= listed_line(0)) by {
        reveal(listed_line);
        reveal_strlit("[Added Associations]");
    }
    assert("# x-scheme-handler/kyubi=a.desktop"@ =~= listed_line(1)) by {
        reveal(listed_line);
        reveal_strlit("# x-scheme-handler/kyubi=a.desktop");
    }
    assert("x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop"@ =~= listed_line(2)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop");
    }
    assert("x-scheme-handler/matrix2=d.desktop;"@ =~= listed_line(3)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/matrix2=d.desktop;");
    }
    assert(""@ =~= listed_line(4)) by {
        reveal(listed_line);
        reveal_strlit("");
    }
}

proof fn lemma_listed_line_b()
    ensures
        " [Default Applications]\r"@ == listed_line(5),
        "x-scheme-handler/matrix=e.desktop;"@ == listed_line(6),
        "text/plain=f.desktop"@ == listed_line(7),
        "x-scheme-handler/matrix=g.desktop;kyubi-links.desktop;h.desktop"@ == listed_line(8),
        "[Default Applications]"@ == listed_line(9),
{
    hide(listed_line);
    assert(" [Default Applications]\r"@ =~= listed_line(5)) by {
        reveal(listed_line);
        reveal_strlit(" [Default Applications]\r");
    }
    assert("x-scheme-handler/matrix=e.desktop;"@ =~= listed_line(6)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/matrix=e.desktop;");
    }
    assert("text/plain=f.desktop"@ =~= listed_line(7)) by {
        reveal(listed_line);
        reveal_strlit("text/plain=f.desktop");
    }
    assert("x-scheme-handler/matrix=g.desktop;kyubi-links.desktop;h.desktop"@ =~= listed_line(8))
        by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/matrix=g.desktop;kyubi-links.desktop;h.desktop");
    }
    assert("[Default Applications]"@ =~= listed_line(9)) by {
        reveal(listed_line);
        reveal_strlit("[Default Applications]");
    }
}

proof fn lemma_listed_line_c()
    ensures
        "x-scheme-handler/kyubi=kyubi-links.desktop;"@ == listed_line(10),
        "[Default Applications]\r"@ == listed_line(11),
        "x-scheme-handler/kyubi=a.desktop;\r"@ == listed_line(12),
        "x-scheme-handler/kyubi=kyubi-links.desktop; a.desktop;kyubi-links.desktop"@ == listed_line(
            13,
        ),
        "b.desktop"@ == listed_line(14),
{
    hide(listed_line);
    assert("x-scheme-handler/kyubi=kyubi-links.desktop;"@ =~= listed_line(10)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/kyubi=kyubi-links.desktop;");
    }
    assert("[Default Applications]\r"@ =~= listed_line(11)) by {
        reveal(listed_line);
        reveal_strlit("[Default Applications]\r");
    }
    assert("x-scheme-handler/kyubi=a.desktop;\r"@ =~= listed_line(12)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/kyubi=a.desktop;\r");
    }
    assert("x-scheme-handler/kyubi=kyubi-links.desktop; a.desktop;kyubi-links.desktop"@
        =~= listed_line(13)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/kyubi=kyubi-links.desktop; a.desktop;kyubi-links.desktop");
    }
    assert("b.desktop"@ =~= listed_line(14)) by {
        reveal(listed_line);
        reveal_strlit("b.desktop");
    }
}

proof fn lemma_listed_line_d()
    ensures
        " c.desktop"@ == listed_line(15),
        "g.desktop"@ == listed_line(16),
        "h.desktop"@ == listed_line(17),
        "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop;kyubi-links.desktop;"@
            == listed_line(18),
        "x-scheme-handler/matrix=g.desktop;h.desktop"@ == listed_line(19),
{
    hide(listed_line);
    assert(" c.desktop"@ =~= listed_line(15)) by {
        reveal(listed_line);
        reveal_strlit(" c.desktop");
    }
    assert("g.desktop"@ =~= listed_line(16)) by {
        reveal(listed_line);
        reveal_strlit("g.desktop");
    }
    assert("h.desktop"@ =~= listed_line(17)) by {
        reveal(listed_line);
        reveal_strlit("h.desktop");
    }
    assert("x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop;kyubi-links.desktop;"@
        =~= listed_line(18)) by {
        reveal(listed_line);
        reveal_strlit(
            "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop;kyubi-links.desktop;",
        );
    }
    assert("x-scheme-handler/matrix=g.desktop;h.desktop"@ =~= listed_line(19)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/matrix=g.desktop;h.desktop");
    }
}

proof fn lemma_listed_line_e()
    ensures
        "x-scheme-handler/kyubi=a.desktop;kyubi-links.desktop;\r"@ == listed_line(20),
        "x-scheme-handler/kyubi=; a.desktop;"@ == listed_line(21),
{
    hide(listed_line);
    assert("x-scheme-handler/kyubi=a.desktop;kyubi-links.desktop;\r"@ =~= listed_line(20)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/kyubi=a.desktop;kyubi-links.desktop;\r");
    }
    assert("x-scheme-handler/kyubi=; a.desktop;"@ =~= listed_line(21)) by {
        reveal(listed_line);
        reveal_strlit("x-scheme-handler/kyubi=; a.desktop;");
    }
}

// The files below.
spec fn listed_file() -> Seq<Seq<char>> {
    seq![
        listed_line(0),
        listed_line(1),
        listed_line(2),
        listed_line(3),
        listed_line(4),
        listed_line(5),
        listed_line(6),
        listed_line(7),
        listed_line(8),
    ]
}

spec fn listed_ours() -> Seq<Seq<char>> {
    seq![listed_line(9), listed_line(10)]
}

spec fn listed_windows() -> Seq<Seq<char>> {
    seq![listed_line(11), listed_line(12)]
}

spec fn listed_first() -> Seq<Seq<char>> {
    seq![listed_line(9), listed_line(13)]
}

/// KL-24, in values: a file with two groups, a remark, a scheme that both have, blanks,
/// a program named twice and a line that is there twice. What each list has; and how
/// Kyubi is put in and taken out, where a line names others, where only Kyubi's is
/// there, where a line ends with `\r`, and where a group or a line is missing.
pub proof fn lemma_kl24_lists_in_values(edit: ListEdit)
    ensures
        ({
            let matrix = LinkScheme::Matrix;
            let kyubi = LinkScheme::Kyubi;
            let has = |lines: Seq<Seq<char>>, list: LinkList, scheme: LinkScheme|
                spec_programs(lines, spec_header(list), spec_key(scheme));
            let file = seq![
                "[Added Associations]"@,
                "# x-scheme-handler/kyubi=a.desktop"@,
                "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop"@,
                "x-scheme-handler/matrix2=d.desktop;"@,
                ""@,
                " [Default Applications]\r"@,
                "x-scheme-handler/matrix=e.desktop;"@,
                "text/plain=f.desktop"@,
                "x-scheme-handler/matrix=g.desktop;kyubi-links.desktop;h.desktop"@,
            ];
            let ours = seq![
                "[Default Applications]"@,
                "x-scheme-handler/kyubi=kyubi-links.desktop;"@,
            ];
            let windows = seq!["[Default Applications]\r"@, "x-scheme-handler/kyubi=a.desktop;\r"@];
            let first = seq![
                "[Default Applications]"@,
                "x-scheme-handler/kyubi=kyubi-links.desktop; a.desktop;kyubi-links.desktop"@,
            ];
            let nothing = seq![""@];
            &&& has(file, LinkList::Added, matrix) == seq![
                "b.desktop"@,
                " c.desktop"@,
                "b.desktop"@,
            ]
            &&& has(file, LinkList::Added, kyubi) == Seq::<Seq<char>>::empty()
            &&& has(file, LinkList::Default, matrix) == seq![
                "g.desktop"@,
                DESKTOP_FILE@,
                "h.desktop"@,
            ]
            &&& has(file, LinkList::Default, kyubi) == Seq::<Seq<char>>::empty()
            &&& spec_puts_in(file, LinkList::Added, matrix, edit) ==> spec_edited(file, edit)
                == file.update(
                2,
                "x-scheme-handler/matrix = b.desktop; c.desktop;b.desktop;kyubi-links.desktop;"@,
            )
            &&& spec_puts_in(file, LinkList::Added, kyubi, edit) ==> spec_edited(file, edit)
                == file.insert(1, "x-scheme-handler/kyubi=kyubi-links.desktop;"@)
            &&& spec_puts_in(file, LinkList::Default, matrix, edit) ==> edit is Keep
            &&& spec_takes_out(file, LinkList::Default, matrix, edit) ==> spec_edited(file, edit)
                == file.update(8, "x-scheme-handler/matrix=g.desktop;h.desktop"@)
            &&& spec_takes_out(file, LinkList::Added, matrix, edit) ==> edit is Keep
            &&& spec_takes_out(ours, LinkList::Default, kyubi, edit) ==> spec_edited(ours, edit)
                == ours.take(1)
            &&& spec_puts_in(windows, LinkList::Default, kyubi, edit) ==> spec_edited(windows, edit)
                == windows.update(1, "x-scheme-handler/kyubi=a.desktop;kyubi-links.desktop;\r"@)
            &&& spec_takes_out(first, LinkList::Default, kyubi, edit) ==> spec_edited(first, edit)
                == first.update(1, "x-scheme-handler/kyubi=; a.desktop;"@)
            &&& spec_puts_in(nothing, LinkList::Default, kyubi, edit) ==> spec_edited(nothing, edit)
                == nothing + ours + seq![""@]
        }),
{
    hide(listed_line);
    hide(spec_named);
    hide(computed_programs);
    hide(computed_put_in);
    hide(computed_take_out);
    lemma_kyubi();
    lemma_listed_line();
    let file = listed_file();
    let nothing = seq![listed_line(4)];
    assert(computed_programs(listed_file(), LinkList::Added, LinkScheme::Matrix) == seq![
        listed_line(14),
        listed_line(15),
        listed_line(14),
    ]) by (compute_only);
    lemma_computed_programs(file, LinkList::Added, LinkScheme::Matrix);
    assert(computed_programs(listed_file(), LinkList::Added, LinkScheme::Kyubi) == Seq::<
        Seq<char>,
    >::empty()) by (compute_only);
    lemma_computed_programs(file, LinkList::Added, LinkScheme::Kyubi);
    assert(computed_programs(listed_file(), LinkList::Default, LinkScheme::Matrix) == seq![
        listed_line(16),
        spec_kyubi(),
        listed_line(17),
    ]) by (compute_only);
    lemma_computed_programs(file, LinkList::Default, LinkScheme::Matrix);
    assert(computed_programs(listed_file(), LinkList::Default, LinkScheme::Kyubi) == Seq::<
        Seq<char>,
    >::empty()) by (compute_only);
    lemma_computed_programs(file, LinkList::Default, LinkScheme::Kyubi);
    assert(computed_put_in(listed_file(), LinkList::Added, LinkScheme::Matrix)
        == listed_file().update(2, listed_line(18))) by (compute_only);
    lemma_computed_put_in(listed_file(), LinkList::Added, LinkScheme::Matrix, edit);
    assert(computed_put_in(listed_file(), LinkList::Added, LinkScheme::Kyubi)
        == listed_file().insert(1, listed_line(10))) by (compute_only);
    lemma_computed_put_in(listed_file(), LinkList::Added, LinkScheme::Kyubi, edit);
    assert(computed_put_in(listed_windows(), LinkList::Default, LinkScheme::Kyubi)
        == listed_windows().update(1, listed_line(20))) by (compute_only);
    lemma_computed_put_in(listed_windows(), LinkList::Default, LinkScheme::Kyubi, edit);
    assert(computed_put_in(seq![listed_line(4)], LinkList::Default, LinkScheme::Kyubi) == seq![
        listed_line(4),
    ] + listed_ours() + seq![listed_line(4)]) by (compute_only);
    lemma_computed_put_in(seq![listed_line(4)], LinkList::Default, LinkScheme::Kyubi, edit);
    assert(computed_take_out(listed_file(), LinkList::Default, LinkScheme::Matrix)
        == listed_file().update(8, listed_line(19))) by (compute_only);
    lemma_computed_take_out(listed_file(), LinkList::Default, LinkScheme::Matrix, edit);
    assert(computed_take_out(listed_ours(), LinkList::Default, LinkScheme::Kyubi)
        == listed_ours().take(1)) by (compute_only);
    lemma_computed_take_out(listed_ours(), LinkList::Default, LinkScheme::Kyubi, edit);
    assert(computed_take_out(listed_first(), LinkList::Default, LinkScheme::Kyubi)
        == listed_first().update(1, listed_line(21))) by (compute_only);
    lemma_computed_take_out(listed_first(), LinkList::Default, LinkScheme::Kyubi, edit);
    lemma_computed_holds(
        computed_programs(file, LinkList::Default, LinkScheme::Matrix),
        spec_kyubi(),
    );
    assert(computed_holds(
        computed_programs(listed_file(), LinkList::Default, LinkScheme::Matrix),
        spec_kyubi(),
    )) by (compute_only);
    if spec_puts_in(file, LinkList::Default, LinkScheme::Matrix, edit) {
        lemma_nothing_put_in(file, LinkList::Default, LinkScheme::Matrix, edit);
    }
    lemma_computed_holds(
        computed_programs(file, LinkList::Added, LinkScheme::Matrix),
        spec_kyubi(),
    );
    assert(!computed_holds(
        computed_programs(listed_file(), LinkList::Added, LinkScheme::Matrix),
        spec_kyubi(),
    )) by (compute_only);
}

// The header of a list's group for what the user took out.
spec fn other_removed() -> Seq<char> {
    seq!['[', 'R', 'e', 'm', 'o', 'v', 'e', 'd', ' ', 'A', 's', 's', 'o', 'c'] + seq![
        'i',
        'a',
        't',
        'i',
        'o',
        'n',
        's',
        ']',
    ]
}

// The lines of the files below.
spec fn other_line(n: int) -> Seq<char> {
    if n == 0 {
        spelled_header(LinkList::Default)
    } else if n == 1 {
        other_removed()
    } else if n == 2 {
        spelled_key(LinkScheme::Matrix) + seq!['=', 'c', 'h', 'a', 't'] + spelled_ending()
    } else if n == 3 {
        spelled_header(LinkList::Added) + seq!['\r']
    } else if n == 4 {
        seq!['[', 'M', 'I', 'M', 'E', ' ', 'C', 'a', 'c', 'h', 'e', ']']
    } else if n == 5 {
        seq![]
    } else if n == 6 {
        seq!['[', 'R', 'e', 'm', 'o', 'v', 'e', 'd', ' ', 'A', 's', 's', 'o', 'c'] + seq![
            'i',
            'a',
            't',
            'i',
            'o',
            'n',
            's',
        ]
    } else if n == 7 {
        spelled_header(LinkList::Default) + seq![
            ' ',
            '[',
            'R',
            'e',
            'm',
            'o',
            'v',
            'e',
            'd',
            ' ',
            'A',
            's',
            's',
            'o',
        ] + seq!['c', 'i', 'a', 't', 'i', 'o', 'n', 's', ']']
    } else if n == 8 {
        spelled_key(LinkScheme::Matrix) + seq!['='] + spec_kyubi() + seq![';', 'c', 'h', 'a', 't']
            + spelled_ending() + seq![';']
    } else if n == 9 {
        spelled_key(LinkScheme::Matrix) + seq!['='] + spec_kyubi() + seq![' ', ';']
    } else if n == 10 {
        spelled_key(LinkScheme::Matrix) + seq!['='] + spec_kyubi() + seq![';', '\\']
    } else if n == 11 {
        spelled_key(LinkScheme::Matrix) + seq![':', ' ', 'c', 'h', 'a', 't'] + spelled_ending()
    } else if n == 12 {
        spelled_key(LinkScheme::Matrix) + seq!['='] + spec_kyubi() + seq![';']
    } else if n == 13 {
        seq![' '] + spelled_key(LinkScheme::Matrix) + seq![' ', '=', ' '] + spec_kyubi() + seq![
            '\r',
        ]
    } else if n == 14 {
        spelled_key(LinkScheme::Matrix) + seq!['=']
    } else if n == 15 {
        spelled_key(LinkScheme::Matrix) + seq!['2', '=', 'c', 'h', 'a', 't'] + spelled_ending()
    } else if n == 16 {
        spelled_key(LinkScheme::Kyubi) + seq!['=', 'c', 'h', 'a', 't'] + spelled_ending()
    } else if n == 17 {
        seq![' ', '#', ' '] + spelled_key(LinkScheme::Matrix) + seq!['=', 'c', 'h', 'a', 't']
            + spelled_ending()
    } else if n == 18 {
        seq!['[', 'D', 'e', 's', 'k', 't', 'o', 'p', ' ', 'E', 'n', 't', 'r', 'y'] + seq![']']
    } else if n == 19 {
        seq!['M', 'i', 'm', 'e', 'T', 'y', 'p', 'e', '=', 't', 'e', 'x', 't', '/'] + seq![
            'p',
            'l',
            'a',
            'i',
            'n',
            ';',
        ] + spelled_key(LinkScheme::Matrix) + seq![';']
    } else if n == 20 {
        seq!['N', 'a', 'm', 'e', '=', 'C', 'h', 'a', 't']
    } else if n == 21 {
        seq!['[', 'D', 'e', 's', 'k', 't', 'o', 'p', ' ', 'A', 'c', 't', 'i', 'o'] + seq![
            'n',
            ' ',
            'n',
            'e',
            'w',
            ']',
        ]
    } else if n == 22 {
        seq!['M', 'i', 'm', 'e', 'T', 'y', 'p', 'e', '='] + spelled_key(LinkScheme::Matrix) + seq![
            ';',
        ]
    } else if n == 23 {
        seq!['T', 'y', 'p', 'e', '=', 'A', 'p', 'p', 'l', 'i', 'c', 'a', 't', 'i'] + seq!['o', 'n']
    } else if n == 24 {
        seq!['N', 'a', 'm', 'e', '=', 'K', 'y', 'u', 'b', 'i']
    } else if n == 25 {
        seq!['N', 'o', 'D', 'i', 's', 'p', 'l', 'a', 'y', '=', 't', 'r', 'u', 'e']
    } else if n == 27 {
        seq![' '] + other_removed()
    } else if n == 28 {
        other_removed() + seq![' ', '\t', '\r']
    } else if n == 29 {
        other_removed() + seq!['\r', ' ']
    } else if n == 30 {
        spelled_header(LinkList::Default) + seq!['x']
    } else {
        seq!['E', 'x', 'e', 'c', '=', '"', '/', 'h', 'o', 'm', 'e', '/', 'a', ' '] + seq![
            'b',
            '/',
            'k',
            'y',
            'u',
            'b',
            'i',
            '"',
            ' ',
            '-',
            '-',
            'o',
            'p',
            'e',
        ] + seq!['n', '-', 'l', 'i', 'n', 'k', ' ', '%', 'u']
    }
}

proof fn lemma_other_line()
    ensures
        "[Default Applications]"@ == other_line(0),
        "[Removed Associations]"@ == other_line(1),
        "x-scheme-handler/matrix=chat.desktop"@ == other_line(2),
        "[Added Associations]\r"@ == other_line(3),
        "[MIME Cache]"@ == other_line(4),
        ""@ == other_line(5),
        "[Removed Associations"@ == other_line(6),
        "[Default Applications] [Removed Associations]"@ == other_line(7),
        "x-scheme-handler/matrix=kyubi-links.desktop;chat.desktop;"@ == other_line(8),
        "x-scheme-handler/matrix=kyubi-links.desktop ;"@ == other_line(9),
        r"x-scheme-handler/matrix=kyubi-links.desktop;\"@ == other_line(10),
        "x-scheme-handler/matrix: chat.desktop"@ == other_line(11),
        "x-scheme-handler/matrix=kyubi-links.desktop;"@ == other_line(12),
        " x-scheme-handler/matrix = kyubi-links.desktop\r"@ == other_line(13),
        "x-scheme-handler/matrix="@ == other_line(14),
        "x-scheme-handler/matrix2=chat.desktop"@ == other_line(15),
        "x-scheme-handler/kyubi=chat.desktop"@ == other_line(16),
        " # x-scheme-handler/matrix=chat.desktop"@ == other_line(17),
        "[Desktop Entry]"@ == other_line(18),
        "MimeType=text/plain;x-scheme-handler/matrix;"@ == other_line(19),
        "Name=Chat"@ == other_line(20),
        "[Desktop Action new]"@ == other_line(21),
        "MimeType=x-scheme-handler/matrix;"@ == other_line(22),
        "Type=Application"@ == other_line(23),
        "Name=Kyubi"@ == other_line(24),
        "NoDisplay=true"@ == other_line(25),
        "Exec=\"/home/a b/kyubi\" --open-link %u"@ == other_line(26),
        " [Removed Associations]"@ == other_line(27),
        "[Removed Associations] \t\r"@ == other_line(28),
        "[Removed Associations]\r "@ == other_line(29),
        "[Default Applications]x"@ == other_line(30),
{
    hide(other_line);
    lemma_other_line_g();
    lemma_other_line_a();
    lemma_other_line_b();
    lemma_other_line_c();
    lemma_other_line_d();
    lemma_other_line_e();
    lemma_other_line_f();
}

proof fn lemma_other_line_a()
    ensures
        "[Default Applications]"@ == other_line(0),
        "[Removed Associations]"@ == other_line(1),
        "x-scheme-handler/matrix=chat.desktop"@ == other_line(2),
        "[Added Associations]\r"@ == other_line(3),
        "[MIME Cache]"@ == other_line(4),
{
    hide(other_line);
    assert("[Default Applications]"@ =~= other_line(0)) by {
        reveal(other_line);
        reveal_strlit("[Default Applications]");
    }
    assert("[Removed Associations]"@ =~= other_line(1)) by {
        reveal(other_line);
        reveal_strlit("[Removed Associations]");
    }
    assert("x-scheme-handler/matrix=chat.desktop"@ =~= other_line(2)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix=chat.desktop");
    }
    assert("[Added Associations]\r"@ =~= other_line(3)) by {
        reveal(other_line);
        reveal_strlit("[Added Associations]\r");
    }
    assert("[MIME Cache]"@ =~= other_line(4)) by {
        reveal(other_line);
        reveal_strlit("[MIME Cache]");
    }
}

proof fn lemma_other_line_b()
    ensures
        ""@ == other_line(5),
        "[Removed Associations"@ == other_line(6),
        "[Default Applications] [Removed Associations]"@ == other_line(7),
        "x-scheme-handler/matrix=kyubi-links.desktop;chat.desktop;"@ == other_line(8),
        "x-scheme-handler/matrix=kyubi-links.desktop ;"@ == other_line(9),
{
    hide(other_line);
    assert(""@ =~= other_line(5)) by {
        reveal(other_line);
        reveal_strlit("");
    }
    assert("[Removed Associations"@ =~= other_line(6)) by {
        reveal(other_line);
        reveal_strlit("[Removed Associations");
    }
    assert("[Default Applications] [Removed Associations]"@ =~= other_line(7)) by {
        reveal(other_line);
        reveal_strlit("[Default Applications] [Removed Associations]");
    }
    assert("x-scheme-handler/matrix=kyubi-links.desktop;chat.desktop;"@ =~= other_line(8)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix=kyubi-links.desktop;chat.desktop;");
    }
    assert("x-scheme-handler/matrix=kyubi-links.desktop ;"@ =~= other_line(9)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix=kyubi-links.desktop ;");
    }
}

proof fn lemma_other_line_c()
    ensures
        r"x-scheme-handler/matrix=kyubi-links.desktop;\"@ == other_line(10),
        "x-scheme-handler/matrix: chat.desktop"@ == other_line(11),
        "x-scheme-handler/matrix=kyubi-links.desktop;"@ == other_line(12),
        " x-scheme-handler/matrix = kyubi-links.desktop\r"@ == other_line(13),
        "x-scheme-handler/matrix="@ == other_line(14),
{
    hide(other_line);
    assert(r"x-scheme-handler/matrix=kyubi-links.desktop;\"@ =~= other_line(10)) by {
        reveal(other_line);
        reveal_strlit(r"x-scheme-handler/matrix=kyubi-links.desktop;\");
    }
    assert("x-scheme-handler/matrix: chat.desktop"@ =~= other_line(11)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix: chat.desktop");
    }
    assert("x-scheme-handler/matrix=kyubi-links.desktop;"@ =~= other_line(12)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix=kyubi-links.desktop;");
    }
    assert(" x-scheme-handler/matrix = kyubi-links.desktop\r"@ =~= other_line(13)) by {
        reveal(other_line);
        reveal_strlit(" x-scheme-handler/matrix = kyubi-links.desktop\r");
    }
    assert("x-scheme-handler/matrix="@ =~= other_line(14)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix=");
    }
}

proof fn lemma_other_line_d()
    ensures
        "x-scheme-handler/matrix2=chat.desktop"@ == other_line(15),
        "x-scheme-handler/kyubi=chat.desktop"@ == other_line(16),
        " # x-scheme-handler/matrix=chat.desktop"@ == other_line(17),
        "[Desktop Entry]"@ == other_line(18),
        "MimeType=text/plain;x-scheme-handler/matrix;"@ == other_line(19),
{
    hide(other_line);
    assert("x-scheme-handler/matrix2=chat.desktop"@ =~= other_line(15)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/matrix2=chat.desktop");
    }
    assert("x-scheme-handler/kyubi=chat.desktop"@ =~= other_line(16)) by {
        reveal(other_line);
        reveal_strlit("x-scheme-handler/kyubi=chat.desktop");
    }
    assert(" # x-scheme-handler/matrix=chat.desktop"@ =~= other_line(17)) by {
        reveal(other_line);
        reveal_strlit(" # x-scheme-handler/matrix=chat.desktop");
    }
    assert("[Desktop Entry]"@ =~= other_line(18)) by {
        reveal(other_line);
        reveal_strlit("[Desktop Entry]");
    }
    assert("MimeType=text/plain;x-scheme-handler/matrix;"@ =~= other_line(19)) by {
        reveal(other_line);
        reveal_strlit("MimeType=text/plain;x-scheme-handler/matrix;");
    }
}

proof fn lemma_other_line_e()
    ensures
        "Name=Chat"@ == other_line(20),
        "[Desktop Action new]"@ == other_line(21),
        "MimeType=x-scheme-handler/matrix;"@ == other_line(22),
        "Type=Application"@ == other_line(23),
        "Name=Kyubi"@ == other_line(24),
{
    hide(other_line);
    assert("Name=Chat"@ =~= other_line(20)) by {
        reveal(other_line);
        reveal_strlit("Name=Chat");
    }
    assert("[Desktop Action new]"@ =~= other_line(21)) by {
        reveal(other_line);
        reveal_strlit("[Desktop Action new]");
    }
    assert("MimeType=x-scheme-handler/matrix;"@ =~= other_line(22)) by {
        reveal(other_line);
        reveal_strlit("MimeType=x-scheme-handler/matrix;");
    }
    assert("Type=Application"@ =~= other_line(23)) by {
        reveal(other_line);
        reveal_strlit("Type=Application");
    }
    assert("Name=Kyubi"@ =~= other_line(24)) by {
        reveal(other_line);
        reveal_strlit("Name=Kyubi");
    }
}

proof fn lemma_other_line_f()
    ensures
        "NoDisplay=true"@ == other_line(25),
        "Exec=\"/home/a b/kyubi\" --open-link %u"@ == other_line(26),
{
    hide(other_line);
    assert("NoDisplay=true"@ =~= other_line(25)) by {
        reveal(other_line);
        reveal_strlit("NoDisplay=true");
    }
    assert("Exec=\"/home/a b/kyubi\" --open-link %u"@ =~= other_line(26)) by {
        reveal(other_line);
        reveal_strlit("Exec=\"/home/a b/kyubi\" --open-link %u");
    }
}

proof fn lemma_other_line_g()
    ensures
        " [Removed Associations]"@ == other_line(27),
        "[Removed Associations] \t\r"@ == other_line(28),
        "[Removed Associations]\r "@ == other_line(29),
        "[Default Applications]x"@ == other_line(30),
{
    hide(other_line);
    assert(" [Removed Associations]"@ =~= other_line(27)) by {
        reveal(other_line);
        reveal_strlit(" [Removed Associations]");
    }
    assert("[Removed Associations] \t\r"@ =~= other_line(28)) by {
        reveal(other_line);
        reveal_strlit("[Removed Associations] \t\r");
    }
    assert("[Removed Associations]\r "@ =~= other_line(29)) by {
        reveal(other_line);
        reveal_strlit("[Removed Associations]\r ");
    }
    assert("[Default Applications]x"@ =~= other_line(30)) by {
        reveal(other_line);
        reveal_strlit("[Default Applications]x");
    }
}

// Whether a line is a header beyond doubt, read from `n` on: inside its brackets, and
// behind them.
spec fn computed_clear(line: Seq<char>, n: int, inside: bool) -> bool
    decreases line.len() - n,
{
    if n >= line.len() {
        !inside
    } else if inside {
        line[n] != '[' && computed_clear(line, n + 1, line[n] != ']')
    } else {
        (line[n] == ' ' || line[n] == '\t' || line[n] == '\r' && n == line.len() - 1)
            && computed_clear(line, n + 1, false)
    }
}

proof fn lemma_computed_behind(line: Seq<char>, n: int)
    ensures
        computed_clear(line, n, false) <==> forall|k: int|
            n <= k < line.len() ==> #[trigger] line[k] == ' ' || line[k] == '\t' || line[k] == '\r'
                && k == line.len() - 1,
    decreases line.len() - n,
{
    if n < line.len() {
        lemma_computed_behind(line, n + 1);
        assert(line[n] == line[n]);
    }
}

proof fn lemma_computed_clear(line: Seq<char>, n: int)
    requires
        1 <= n,
        line.len() > 0 && line[0] == '[',
        forall|k: int| 1 <= k < n ==> #[trigger] line[k] != '[' && line[k] != ']',
    ensures
        computed_clear(line, n, true) == spec_clear_header(line),
    decreases line.len() - n,
{
    if spec_clear_header(line) {
        let at = choose|at: int| spec_header_to(line, at);
        assert(line[at] == ']');
        assert(n <= at < line.len());
    }
    if n < line.len() {
        if line[n] == ']' {
            lemma_computed_behind(line, n + 1);
            if spec_clear_header(line) {
                let at = choose|at: int| spec_header_to(line, at);
                assert(at == n);
            }
            if computed_clear(line, n + 1, false) {
                assert(spec_header_to(line, n));
            }
        } else if line[n] != '[' {
            lemma_computed_clear(line, n + 1);
        } else if spec_clear_header(line) {
            let at = choose|at: int| spec_header_to(line, at);
            assert(n == at || n < at);
        }
    }
}

// The headers of a list that name programs.
spec fn computed_naming(header: Seq<char>) -> bool {
    header == spelled_header(LinkList::Default) || header == spelled_header(LinkList::Added)
        || header == other_line(4)
}

// Whether what stands after the first `n` lines names no program.
spec fn computed_elsewhere(lines: Seq<Seq<char>>, n: int) -> bool {
    match spec_over(lines, n) {
        Some(line) => line.len() > 0 && line[0] == '[' && computed_clear(line, 1, true)
            && !computed_naming(spec_trim(line)),
        None => false,
    }
}

proof fn lemma_computed_elsewhere(lines: Seq<Seq<char>>, n: int)
    ensures
        computed_elsewhere(lines, n) == spec_elsewhere(lines, n),
{
    lemma_spelled();
    lemma_other_line();
    lemma_over(lines, n);
    if let Some(line) = spec_over(lines, n) {
        if line.len() > 0 && line[0] == '[' {
            lemma_computed_clear(line, 1);
        }
        assert(spec_naming_header(spec_trim(line)) == computed_naming(spec_trim(line))) by {
            assert(spec_header(LinkList::Default) == "[Default Applications]"@);
            assert(spec_header(LinkList::Added) == "[Added Associations]"@);
        }
    }
}

// Whether a type stands in a text before the place `n`, with a character after it that no
// scheme's name holds, or none.
spec fn computed_mentions(text: Seq<char>, key: Seq<char>, n: int) -> bool
    decreases n,
{
    n > 0 && (({
        let end = n - 1 + key.len();
        &&& text.subrange(n - 1, end) == key
        &&& end == text.len() || text[end] == '=' || text[end] == ':' || text[end] == ';'
    }) || computed_mentions(text, key, n - 1))
}

// Whether a type stands in a text before the place `n` only as the beginning of the one
// with a `2` at its end.
spec fn computed_no_mention(text: Seq<char>, key: Seq<char>, n: int) -> bool
    decreases n,
{
    n <= 0 || (({
        let end = n - 1 + key.len();
        text.subrange(n - 1, end) == key ==> end < text.len() && text[end] == '2'
    }) && computed_no_mention(text, key, n - 1))
}

proof fn lemma_computed_mentions(text: Seq<char>, scheme: LinkScheme, n: int)
    requires
        n <= text.len() - spec_key(scheme).len() + 1,
    ensures
        computed_mentions(text, spec_key(scheme), n) ==> spec_mentions(text, scheme),
        computed_no_mention(text, spec_key(scheme), n) ==> forall|i: int|
            0 <= i < n && #[trigger] text.subrange(i, i + spec_key(scheme).len()) == spec_key(
                scheme,
            ) ==> i + spec_key(scheme).len() < text.len() && text[i + spec_key(scheme).len()]
                == '2',
    decreases n,
{
    if n > 0 {
        let key = spec_key(scheme);
        lemma_computed_mentions(text, scheme, n - 1);
        assert(text.subrange(n - 1, n - 1 + key.len()) == key || text.subrange(
            n - 1,
            n - 1 + key.len(),
        ) != key);
    }
}

// Whether a line names Kyubi alone for a scheme, or nobody.
spec fn computed_only_kyubi(line: Seq<char>, scheme: LinkScheme) -> bool {
    let cut = spec_cut(line, '=');
    cut.len() > 1 && spec_trim(cut[0]) == spelled_key(scheme) && computed_without(
        computed_named(line),
    ).len() == 0
}

proof fn lemma_computed_only_kyubi(line: Seq<char>, scheme: LinkScheme)
    ensures
        computed_only_kyubi(line, scheme) == spec_only_kyubi(line, scheme),
{
    lemma_spelled();
    lemma_computed_value(line);
    lemma_computed_without(computed_named(line));
    lemma_only(computed_named(line));
}

// Whether the line at `k` names another program for a scheme, or surely none. Of a text
// that neither function of its type knows, both say no.
spec fn computed_other(
    lines: Seq<Seq<char>>,
    k: int,
    file: NamingFile,
    scheme: LinkScheme,
) -> Option<bool> {
    let line = lines[k];
    let key = spelled_key(scheme);
    let n = line.len() - key.len() + 1;
    if computed_no_mention(line, key, n) || (match file {
        NamingFile::List => spec_trim(line).len() > 0 && spec_trim(line)[0] == '#'
            || computed_elsewhere(lines, k) || computed_only_kyubi(line, scheme),
        NamingFile::Desktop => false,
    }) {
        Some(false)
    } else if computed_mentions(line, key, n) {
        Some(true)
    } else {
        None
    }
}

proof fn lemma_computed_other(lines: Seq<Seq<char>>, k: int, file: NamingFile, scheme: LinkScheme)
    ensures
        computed_other(lines, k, file, scheme) matches Some(other) ==> other == spec_names_another(
            lines,
            k,
            file,
            scheme,
        ),
{
    let line = lines[k];
    let key = spec_key(scheme);
    lemma_spelled();
    lemma_key(scheme);
    lemma_computed_mentions(line, scheme, line.len() - key.len() + 1);
    lemma_computed_elsewhere(lines, k);
    lemma_computed_only_kyubi(line, scheme);
    if spec_mentions(line, scheme) {
        lemma_mentions(line, scheme);
        assert(spec_scheme_char('2'));
    }
}

// Whether one of the first `n` lines names another program; nothing where one is not known.
spec fn computed_another(
    lines: Seq<Seq<char>>,
    n: int,
    file: NamingFile,
    scheme: LinkScheme,
) -> Option<bool>
    decreases n,
{
    if n <= 0 {
        Some(false)
    } else {
        match (
            computed_another(lines, n - 1, file, scheme),
            computed_other(lines, n - 1, file, scheme),
        ) {
            (Some(before), Some(this)) => Some(before || this),
            _ => None,
        }
    }
}

proof fn lemma_computed_another(lines: Seq<Seq<char>>, n: int, file: NamingFile, scheme: LinkScheme)
    ensures
        computed_another(lines, n, file, scheme) matches Some(another) ==> (another <==> exists|
            k: int,
        |
            0 <= k < n && #[trigger] spec_names_another(lines, k, file, scheme)),
    decreases n,
{
    if n > 0 {
        lemma_computed_another(lines, n - 1, file, scheme);
        lemma_computed_other(lines, n - 1, file, scheme);
        assert(spec_names_another(lines, n - 1, file, scheme) || !spec_names_another(
            lines,
            n - 1,
            file,
            scheme,
        ));
    }
}

/// KL-25, in values: lines of a list file, each under a header or none, that name another
/// program for `matrix:` links or do not; a list that only Kyubi's own edits name the
/// scheme in, but for what the user took out; and desktop files that name the scheme under
/// their own header, under an action's and in a remark, one that names another scheme, and
/// Kyubi's own.
pub proof fn lemma_kl25_others_in_values()
    ensures
        ({
            let another = |lines: Seq<Seq<char>>, file: NamingFile, scheme: LinkScheme|
                exists|k: int|
                    0 <= k < lines.len() && #[trigger] spec_names_another(lines, k, file, scheme);
            let list = |header: Seq<char>, line: Seq<char>|
                another(seq![header, line], NamingFile::List, LinkScheme::Matrix);
            let desktop = |lines: Seq<Seq<char>>, scheme: LinkScheme|
                another(lines, NamingFile::Desktop, scheme);
            let defaults = "[Default Applications]"@;
            let removed = "[Removed Associations]"@;
            let chat = "x-scheme-handler/matrix=chat.desktop"@;
            let kyubi = "x-scheme-handler/matrix=kyubi-links.desktop;"@;
            &&& list(defaults, chat)
            &&& list("[Added Associations]\r"@, chat)
            &&& list("[MIME Cache]"@, chat)
            &&& !list(removed, chat)
            &&& list(""@, chat)
            &&& list("[Removed Associations"@, chat)
            &&& list("[Default Applications] [Removed Associations]"@, chat)
            &&& list(" [Removed Associations]"@, chat)
            &&& !list("[Removed Associations] \t\r"@, chat)
            &&& list("[Removed Associations]\r "@, chat)
            &&& list("[Default Applications]x"@, chat)
            &&& !list(removed, kyubi)
            &&& !list(" [Removed Associations]"@, kyubi)
            &&& list(defaults, "x-scheme-handler/matrix=kyubi-links.desktop;chat.desktop;"@)
            &&& list(defaults, "x-scheme-handler/matrix=kyubi-links.desktop ;"@)
            &&& list(defaults, r"x-scheme-handler/matrix=kyubi-links.desktop;\"@)
            &&& list(defaults, "x-scheme-handler/matrix: chat.desktop"@)
            &&& !list(defaults, kyubi)
            &&& !another(
                seq![defaults, kyubi, removed, chat, ""@, "[Added Associations]"@, kyubi, ""@],
                NamingFile::List,
                LinkScheme::Matrix,
            )
            &&& !list(defaults, " x-scheme-handler/matrix = kyubi-links.desktop\r"@)
            &&& !list(defaults, "x-scheme-handler/matrix="@)
            &&& !list(defaults, "x-scheme-handler/matrix2=chat.desktop"@)
            &&& !list(defaults, "x-scheme-handler/kyubi=chat.desktop"@)
            &&& !list(defaults, " # x-scheme-handler/matrix=chat.desktop"@)
            &&& ({
                let program = seq![
                    "[Desktop Entry]"@,
                    "MimeType=text/plain;x-scheme-handler/matrix;"@,
                ];
                desktop(program, LinkScheme::Matrix) && !desktop(program, LinkScheme::Kyubi)
            })
            &&& desktop(
                seq![
                    "[Desktop Entry]"@,
                    "Name=Chat"@,
                    "[Desktop Action new]"@,
                    "MimeType=x-scheme-handler/matrix;"@,
                ],
                LinkScheme::Matrix,
            )
            &&& desktop(
                seq!["[Desktop Entry]"@, " # x-scheme-handler/matrix=chat.desktop"@],
                LinkScheme::Matrix,
            )
            &&& !desktop(
                seq!["[Desktop Entry]"@, "x-scheme-handler/matrix2=chat.desktop"@],
                LinkScheme::Matrix,
            )
            &&& !desktop(
                seq![
                    "[Desktop Entry]"@,
                    "Type=Application"@,
                    "Name=Kyubi"@,
                    "NoDisplay=true"@,
                    "Exec=\"/home/a b/kyubi\" --open-link %u"@,
                    ""@,
                ],
                LinkScheme::Matrix,
            )
        }),
{
    hide(other_line);
    hide(computed_another);
    hide(spec_names_another);
    lemma_other_line();
    assert(computed_another(
        seq![other_line(0), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(3), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(3), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(4), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(4), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(1), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(1), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(5), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(5), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(6), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(6), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(7), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(7), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(8)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(8)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(9)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(9)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(10)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(10)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(11)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(11)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(13)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(13)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(14)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(14)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(15)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(15)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(16)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(16)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(0), other_line(17)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(0), other_line(17)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(18), other_line(19)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(18), other_line(19)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(18), other_line(19)],
        2,
        NamingFile::Desktop,
        LinkScheme::Kyubi,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(18), other_line(19)],
        2,
        NamingFile::Desktop,
        LinkScheme::Kyubi,
    );
    assert(computed_another(
        seq![other_line(18), other_line(20), other_line(21), other_line(22)],
        4,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(18), other_line(20), other_line(21), other_line(22)],
        4,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![
            other_line(18),
            other_line(23),
            other_line(24),
            other_line(25),
            other_line(26),
            other_line(5),
        ],
        6,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![
            other_line(18),
            other_line(23),
            other_line(24),
            other_line(25),
            other_line(26),
            other_line(5),
        ],
        6,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(27), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(27), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(28), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(28), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(29), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(29), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(30), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(30), other_line(2)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(1), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(1), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(27), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(27), other_line(12)],
        2,
        NamingFile::List,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(18), other_line(17)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    ) == Some(true)) by (compute_only);
    lemma_computed_another(
        seq![other_line(18), other_line(17)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    );
    assert(computed_another(
        seq![other_line(18), other_line(15)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(
        seq![other_line(18), other_line(15)],
        2,
        NamingFile::Desktop,
        LinkScheme::Matrix,
    );
    lemma_our_list_in_values();
    assert(our_list() =~= seq![
        "[Default Applications]"@,
        "x-scheme-handler/matrix=kyubi-links.desktop;"@,
        "[Removed Associations]"@,
        "x-scheme-handler/matrix=chat.desktop"@,
        ""@,
        "[Added Associations]"@,
        "x-scheme-handler/matrix=kyubi-links.desktop;"@,
        ""@,
    ]);
}

// A list with both of Kyubi's edits, and another program among what the user took out.
spec fn our_list() -> Seq<Seq<char>> {
    seq![
        "[Default Applications]"@,
        "x-scheme-handler/matrix=kyubi-links.desktop;"@,
        "[Removed Associations]"@,
        "x-scheme-handler/matrix=chat.desktop"@,
        ""@,
        "[Added Associations]"@,
        "x-scheme-handler/matrix=kyubi-links.desktop;"@,
        ""@,
    ]
}

proof fn lemma_our_list_in_values()
    ensures
        !exists|k: int|
            0 <= k < our_list().len() && #[trigger] spec_names_another(
                our_list(),
                k,
                NamingFile::List,
                LinkScheme::Matrix,
            ),
{
    hide(other_line);
    hide(computed_another);
    hide(spec_names_another);
    lemma_other_line();
    lemma_spelled();
    assert(spec_header(LinkList::Added) == "[Added Associations]"@);
    assert(computed_another(
        seq![
            other_line(0),
            other_line(12),
            other_line(1),
            other_line(2),
            other_line(5),
            spelled_header(LinkList::Added),
            other_line(12),
            other_line(5),
        ],
        8,
        NamingFile::List,
        LinkScheme::Matrix,
    ) == Some(false)) by (compute_only);
    lemma_computed_another(our_list(), 8, NamingFile::List, LinkScheme::Matrix);
}

} // verus!
