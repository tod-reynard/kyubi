// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! App links: the addresses that open a place in Kyubi, such as
//! `kyubi://settings/appearance.colours.theme`.
//!
//! Component 141 of [verification.md](../../../docs/verification.md),
//! properties KL-1 to KL-12 (D710).
//!
//! [`parse`] says what an address names, [`setting_link`] writes the one of a
//! setting, and [`app_links`] says where they stand in a text that somebody
//! typed. A stranger writes such an address, so what it can say is kept small:
//! the key of a setting, which holds small ASCII letters, digits, `_` and dots
//! alone, or nothing that this version knows. No value, path, account or room
//! fits into it. A [`SettingKey`] has a private field and one maker, [`parse`]
//! (a copy has the same key), so who holds one holds a key that was read from an
//! address and nothing else.
//!
//! The rule is written twice, on purpose. `spec_app_link`, `spec_key` and
//! `spec_links_before` go over a text from the left, by D710's lists in D710's
//! order. The clauses say of the finished answer what stands at each place
//! (`spec_reads_as_link`, `spec_reads_as_typed`, by the codes from the lowest to
//! the highest) and of a key what its characters are (`spec_key_text`).
//!
//! The sanitizer asks [`parse`] about the target of an `a` (HS-3).
//!
//! [`guarded`] is another matter: it keeps a key or a click that was meant for
//! something else from changing the setting that a link opened (KL-9 to KL-12).
//!
//! Links that come from outside Kyubi are [`crate::outside_link`]'s (KL-13 to
//! KL-17, D711), and what the system is told so that it hands them over is
//! [`crate::link_registration`]'s (KL-18 and KL-19, D712).
use crate::message_text::Address;
use vstd::prelude::*;

verus! {

/// What an app link opens, as a spec value.
pub ghost enum AppLinkModel {
    /// The setting with this key.
    Setting {
        /// The key.
        key: Seq<char>,
    },
    /// Nothing that this version knows.
    Unknown,
}

/// The code points of a text, as [`app_links`] takes them.
pub open spec fn spec_codes(text: Seq<char>) -> Seq<u32> {
    Seq::new(text.len(), |k: int| text[k] as u32)
}

/// KL-1. Whether a character may stand in an app link's rest: an ASCII letter or
/// digit, or one of `.`, `_`, `~`, `%`, `/`, `?`, `=`, `&`, `+` and `-`.
pub closed spec fn spec_link_char(code: u32) -> bool {
    ||| spec_letter_or_digit(code)
    ||| code == 0x2E
    ||| code == 0x5F
    ||| code == 0x7E
    ||| code == 0x25
    ||| code == 0x2F
    ||| code == 0x3F
    ||| code == 0x3D
    ||| code == 0x26
    ||| code == 0x2B
    ||| code == 0x2D
}

/// KL-1, KL-6. Whether a code point is an ASCII letter or digit.
pub closed spec fn spec_letter_or_digit(code: u32) -> bool {
    ||| 0x61 <= code <= 0x7A
    ||| 0x41 <= code <= 0x5A
    ||| 0x30 <= code <= 0x39
}

/// KL-1. Whether a character may stand in an app link's kind: a small ASCII
/// letter, a digit or `-`.
pub closed spec fn spec_kind_char(code: u32) -> bool {
    ||| 0x61 <= code <= 0x7A
    ||| 0x30 <= code <= 0x39
    ||| code == 0x2D
}

/// KL-1. A code point with an ASCII capital letter made small, and every other
/// one unchanged.
pub closed spec fn spec_small(code: u32) -> u32 {
    if 0x41 <= code <= 0x5A {
        (code + 0x20) as u32
    } else {
        code
    }
}

/// KL-1. Whether `kyubi://` stands at `at`, in any ASCII case.
pub closed spec fn spec_scheme(text: Seq<u32>, at: int) -> bool {
    &&& 0 <= at
    &&& at + 8 <= text.len()
    &&& spec_small(text[at]) == 0x6B
    &&& spec_small(text[at + 1]) == 0x79
    &&& spec_small(text[at + 2]) == 0x75
    &&& spec_small(text[at + 3]) == 0x62
    &&& spec_small(text[at + 4]) == 0x69
    &&& text[at + 5] == 0x3A
    &&& text[at + 6] == 0x2F
    &&& text[at + 7] == 0x2F
}

/// KL-1. The first place at or after `at` with no character of a kind.
pub closed spec fn spec_kind_end(text: Seq<u32>, at: int) -> int
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_kind_char(text[at]) {
        spec_kind_end(text, at + 1)
    } else {
        at
    }
}

/// KL-5. Whether the character at `at` belongs to one of the stretches `taken`.
/// One that ends where it starts, or before, holds none.
pub closed spec fn spec_taken(taken: Seq<Address>, at: int) -> bool
    decreases taken.len(),
{
    if taken.len() == 0 {
        false
    } else {
        (taken.last().from <= at && at < taken.last().to) || spec_taken(taken.drop_last(), at)
    }
}

/// KL-1, KL-6. The first place at or after `at` with no character of an app link:
/// the text is over, the character is none, or it is taken.
pub closed spec fn spec_run_end(text: Seq<u32>, taken: Seq<Address>, at: int) -> int
    decreases text.len() - at,
{
    if 0 <= at < text.len() && spec_link_char(text[at]) && !spec_taken(taken, at) {
        spec_run_end(text, taken, at + 1)
    } else {
        at
    }
}

/// KL-1. Whether a whole text is an app link: `kyubi://`, a kind of one to 32
/// characters, `/`, and a rest of one or more characters up to the text's end,
/// all together at most 1,024. Each of them is ASCII, so they are as many bytes.
pub closed spec fn spec_app_link(text: Seq<u32>) -> bool {
    let slash = spec_kind_end(text, 8);
    &&& text.len() <= 1024
    &&& spec_scheme(text, 0)
    &&& 1 <= slash - 8 <= 32
    &&& slash + 1 < text.len()
    &&& text[slash] == 0x2F
    &&& spec_run_end(text, Seq::empty(), slash + 1) == text.len()
}

/// KL-2. Whether a text from `at` on is names divided by single dots, each of one
/// or more small ASCII letters, digits and `_`. `fresh` says that a name has to
/// start at `at`.
pub closed spec fn spec_names(text: Seq<u32>, at: int, fresh: bool) -> bool
    decreases text.len() - at,
{
    if at < 0 || at >= text.len() {
        !fresh
    } else if text[at] == 0x2E {
        !fresh && spec_names(text, at + 1, true)
    } else {
        (0x61 <= text[at] <= 0x7A || 0x30 <= text[at] <= 0x39 || text[at] == 0x5F) && spec_names(
            text,
            at + 1,
            false,
        )
    }
}

/// KL-2. Whether a text is the key of a setting as the settings files spell one:
/// at most 128 characters, in names divided by dots.
pub closed spec fn spec_key(text: Seq<u32>) -> bool {
    text.len() <= 128 && spec_names(text, 0, true)
}

/// KL-2. The kind `settings`.
pub closed spec fn spec_settings_kind() -> Seq<u32> {
    seq![0x73u32, 0x65u32, 0x74u32, 0x74u32, 0x69u32, 0x6Eu32, 0x67u32, 0x73u32]
}

/// KL-1, KL-2. What a text opens when it is an app link, and nothing when it is
/// none: the setting whose key is the rest, when the kind is `settings` and the
/// rest is a key; and otherwise nothing that this version knows.
pub closed spec fn spec_parse(text: Seq<char>) -> Option<AppLinkModel> {
    let codes = spec_codes(text);
    let slash = spec_kind_end(codes, 8);
    if !spec_app_link(codes) {
        None
    } else if codes.subrange(8, slash) == spec_settings_kind() && spec_key(codes.skip(slash + 1)) {
        Some(AppLinkModel::Setting { key: text.skip(slash + 1) })
    } else {
        Some(AppLinkModel::Unknown)
    }
}

/// KL-6. Whether no character from `from` up to and without `to` is taken.
pub closed spec fn spec_clear(taken: Seq<Address>, from: int, to: int) -> bool
    decreases to - from,
{
    to <= from || (!spec_taken(taken, from) && spec_clear(taken, from + 1, to))
}

/// KL-6. Whether an app link can start at `at`: `kyubi://` stands there, outside
/// the stretches `taken`, and no ASCII letter or digit stands right before it.
pub closed spec fn spec_start(text: Seq<u32>, taken: Seq<Address>, at: int) -> bool {
    &&& spec_scheme(text, at)
    &&& spec_clear(taken, at, at + 8)
    &&& !(at > 0 && spec_letter_or_digit(text[at - 1]))
}

/// KL-6. Where a stretch from `from` up to `to` ends once it has given back, one
/// by one, every last `.` and `?`.
pub closed spec fn spec_kept(text: Seq<u32>, from: int, to: int) -> int
    decreases to - from,
{
    if to <= from {
        from
    } else if text[to - 1] == 0x2E || text[to - 1] == 0x3F {
        spec_kept(text, from, to - 1)
    } else {
        to
    }
}

/// KL-6. The end of the stretch that starts at `at`: the place after its last
/// character.
pub closed spec fn spec_to(text: Seq<u32>, taken: Seq<Address>, at: int) -> int {
    spec_kept(text, at + 8, spec_run_end(text, taken, at + 8))
}

/// KL-7. The app links that start before place `upto`, each as its start and its
/// end, scanning from the left: a place where one can start begins one when its
/// stretch is an app link by itself, unless it is inside the one before.
pub closed spec fn spec_links_before(text: Seq<u32>, taken: Seq<Address>, upto: int) -> Seq<
    (int, int),
>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let at = upto - 1;
        let to = spec_to(text, taken, at);
        let found = spec_links_before(text, taken, at);
        if spec_start(text, taken, at) && spec_app_link(text.subrange(at, to)) && (found.len() == 0
            || found.last().1 <= at) {
            found.push((at, to))
        } else {
            found
        }
    }
}

/// KL-5 to KL-7. The app links of a text outside the stretches `taken`.
pub closed spec fn spec_links(text: Seq<u32>, taken: Seq<Address>) -> Seq<(int, int)> {
    spec_links_before(text, taken, text.len() as int)
}

/// The starts and ends of an answer, as numbers.
pub open spec fn spec_places(found: Seq<Address>) -> Seq<(int, int)> {
    Seq::new(found.len(), |k: int| (found[k].from as int, found[k].to as int))
}

/// KL-2, KL-3, a second time: whether a text is the key of a setting. It has one
/// to 128 characters, each a small ASCII letter, a digit, `_` or a dot, and a dot
/// is neither the first nor the last and has no other right after it.
pub open spec fn spec_key_text(key: Seq<char>) -> bool {
    &&& 1 <= key.len() <= 128
    &&& forall|k: int|
        0 <= k < key.len() ==> 'a' <= #[trigger] key[k] <= 'z' || '0' <= key[k] <= '9' || key[k]
            == '_' || key[k] == '.'
    &&& forall|k: int|
        0 <= k < key.len() && #[trigger] key[k] == '.' ==> 0 < k < key.len() - 1 && key[k + 1]
            != '.'
}

/// KL-1, a second time: whether an app link may hold a character after its
/// scheme, by its code, from the lowest to the highest.
pub closed spec fn spec_holds(code: u32) -> bool {
    ||| 0x25 <= code <= 0x26
    ||| code == 0x2B
    ||| 0x2D <= code <= 0x39
    ||| code == 0x3D
    ||| code == 0x3F
    ||| 0x41 <= code <= 0x5A
    ||| code == 0x5F
    ||| 0x61 <= code <= 0x7A
    ||| code == 0x7E
}

/// KL-1, a second time: whether a kind may hold a character, by its code, from
/// the lowest to the highest.
pub closed spec fn spec_kind_holds(code: u32) -> bool {
    ||| code == 0x2D
    ||| 0x30 <= code <= 0x39
    ||| 0x61 <= code <= 0x7A
}

/// KL-1, a second time: whether a `/` stands at `at`.
pub closed spec fn spec_slash(text: Seq<u32>, at: int) -> bool {
    text[at] == 0x2F
}

/// KL-1, a second time: whether the characters from `from` up to and without `to`
/// are an app link:
///
/// - eleven to 1,024 characters, of which the first eight are `kyubi://`, each
///   letter small or not;
/// - a `/` with one to 32 characters of a kind between the scheme and it, and at
///   least one character after it;
/// - after the scheme nothing that an app link does not hold.
pub closed spec fn spec_reads_as_link(text: Seq<u32>, from: int, to: int) -> bool {
    &&& 0 <= from
    &&& from + 11 <= to <= from + 1024
    &&& to <= text.len()
    &&& text[from] == 0x4B || text[from] == 0x6B
    &&& text[from + 1] == 0x59 || text[from + 1] == 0x79
    &&& text[from + 2] == 0x55 || text[from + 2] == 0x75
    &&& text[from + 3] == 0x42 || text[from + 3] == 0x62
    &&& text[from + 4] == 0x49 || text[from + 4] == 0x69
    &&& text[from + 5] == 0x3A
    &&& text[from + 6] == 0x2F
    &&& text[from + 7] == 0x2F
    &&& exists|slash: int|
        from + 9 <= slash <= from + 40 && slash < to - 1 && #[trigger] spec_slash(text, slash) && (
        forall|at: int| from + 8 <= at < slash ==> spec_kind_holds(#[trigger] text[at]))
    &&& forall|at: int| from + 8 <= at < to ==> spec_holds(#[trigger] text[at])
}

/// KL-5, a second time: whether the character at `at` belongs to none of the
/// stretches `taken`.
pub closed spec fn spec_free(taken: Seq<Address>, at: int) -> bool {
    forall|j: int| 0 <= j < taken.len() ==> !((#[trigger] taken[j]).from <= at < taken[j].to)
}

/// KL-6, a second time: whether an app link cannot go on at `at`: the text is
/// over, no app link holds the character, or it is taken.
pub closed spec fn spec_stops(text: Seq<u32>, taken: Seq<Address>, at: int) -> bool {
    ||| at >= text.len()
    ||| !spec_holds(text[at])
    ||| !spec_free(taken, at)
}

/// KL-6, a second time: whether only full stops and question marks stand between
/// `to` and a place where an app link cannot go on.
pub closed spec fn spec_leaves_none_out(text: Seq<u32>, taken: Seq<Address>, to: int) -> bool {
    exists|stop: int|
        to <= stop <= text.len() && #[trigger] spec_stops(text, taken, stop) && (forall|at: int|
            to <= at < stop ==> (#[trigger] text[at] == 0x2E || text[at] == 0x3F) && spec_free(
                taken,
                at,
            ))
}

/// KL-6, a second time: whether the characters from `from` up to and without `to`
/// are an app link that somebody typed in the text:
///
/// - they are an app link (`spec_reads_as_link`), and none of them is taken;
/// - no ASCII letter or digit stands right before them;
/// - the last one is no full stop and no question mark, and only such marks were
///   left out behind it.
pub closed spec fn spec_reads_as_typed(
    text: Seq<u32>,
    taken: Seq<Address>,
    from: int,
    to: int,
) -> bool {
    &&& spec_reads_as_link(text, from, to)
    &&& forall|at: int| from <= at < to ==> #[trigger] spec_free(taken, at)
    &&& from > 0 ==> !(0x30 <= text[from - 1] <= 0x39 || 0x41 <= text[from - 1] <= 0x5A || 0x61
        <= text[from - 1] <= 0x7A)
    &&& text[to - 1] != 0x2E
    &&& text[to - 1] != 0x3F
    &&& spec_leaves_none_out(text, taken, to)
}

/// KL-7, a second time: whether the place `at` lies in one of the app links, its
/// first character among them.
pub closed spec fn spec_in_a_link(found: Seq<Address>, at: int) -> bool {
    exists|k: int| 0 <= k < found.len() && (#[trigger] found[k]).from <= at < found[k].to
}

/// KL-3. The key of a setting, read from an app link. Only [`parse`] makes one,
/// and its type says what it can hold: names of small ASCII letters, digits and
/// `_`, divided by single dots, 128 characters at most. So it has room for no
/// value, path, account or room, and draws as it is written.
#[derive(PartialEq, Eq)]
pub struct SettingKey {
    text: String,
}

impl View for SettingKey {
    type V = Seq<char>;

    closed spec fn view(&self) -> Seq<char> {
        self.text@
    }
}

impl SettingKey {
    /// KL-3. It is a key.
    #[verifier::type_invariant]
    closed spec fn is_a_key(&self) -> bool {
        spec_key_text(self.text@)
    }

    /// The key, as the settings files spell it.
    pub fn as_str(&self) -> (key: &str)
        ensures
            key@ == self@,
            spec_key_text(key@),
    {
        proof {
            use_type_invariant(self);
        }
        self.text.as_str()
    }
}

impl Clone for SettingKey {
    /// KL-3. The same key: a copy names nothing that was not read from a link.
    fn clone(&self) -> (copy: Self)
        ensures
            copy@ == self@,
    {
        proof {
            use_type_invariant(self);
        }
        SettingKey { text: self.text.clone() }
    }
}

/// What an app link opens (D710). Opening one shows something in Kyubi and does
/// nothing else.
#[derive(Clone, PartialEq, Eq)]
pub enum AppLink {
    /// The setting with this key. Whether this version has a setting of that name
    /// is the shell's to look up.
    Setting {
        /// The key.
        key: SettingKey,
    },
    /// An app link that this version does not know: one of another kind, or one of
    /// the kind `settings` whose rest is no key.
    Unknown,
}

impl View for AppLink {
    type V = AppLinkModel;

    closed spec fn view(&self) -> AppLinkModel {
        match *self {
            AppLink::Setting { key } => AppLinkModel::Setting { key: key@ },
            AppLink::Unknown => AppLinkModel::Unknown,
        }
    }
}

// What follows up to `parse` is the exec helpers of the three functions, each
// proved against the specification function it computes, and the proof's own
// specification functions and lemmas.
// KL-1. `spec_link_char`.
fn link_char(code: u32) -> (r: bool)
    ensures
        r == spec_link_char(code),
{
    matches!(
        code,
        0x25 | 0x26 | 0x2B | 0x2D..=0x39 | 0x3D | 0x3F | 0x41..=0x5A | 0x5F | 0x61..=0x7A | 0x7E
    )
}

// KL-6. `spec_letter_or_digit`.
fn letter_or_digit(code: u32) -> (r: bool)
    ensures
        r == spec_letter_or_digit(code),
{
    matches!(code, 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A)
}

// KL-1. `spec_kind_char`.
fn kind_char(code: u32) -> (r: bool)
    ensures
        r == spec_kind_char(code),
{
    matches!(code, 0x2D | 0x30..=0x39 | 0x61..=0x7A)
}

// KL-1. `spec_small`.
fn small(code: u32) -> (r: u32)
    ensures
        r == spec_small(code),
{
    match code {
        0x41..=0x5A => code + 0x20,
        _ => code,
    }
}

// KL-1. `spec_scheme`.
fn scheme_at(text: &[u32], at: usize) -> (r: bool)
    requires
        at <= text.len(),
    ensures
        r == spec_scheme(text@, at as int),
{
    text.len() - at >= 8 && small(text[at]) == 0x6B && small(text[at + 1]) == 0x79 && small(
        text[at + 2],
    ) == 0x75 && small(text[at + 3]) == 0x62 && small(text[at + 4]) == 0x69 && text[at + 5] == 0x3A
        && text[at + 6] == 0x2F && text[at + 7] == 0x2F
}

// KL-1. `spec_app_link` of the characters from `from` up to `to`, and the place
// of the `/` behind the kind, counted from `from`.
fn link_in(text: &[u32], from: usize, to: usize) -> (slash: Option<usize>)
    requires
        from <= to <= text.len(),
    ensures
        slash is Some <==> spec_app_link(text@.subrange(from as int, to as int)),
        slash matches Some(place) ==> place == spec_kind_end(
            text@.subrange(from as int, to as int),
            8,
        ),
{
    let ghost cut = text@.subrange(from as int, to as int);
    let len = to - from;
    if len > 1024 {
        return None;
    }
    if len < 8 || !scheme_at(text, from) {
        return None;
    }
    let mut slash: usize = 8;
    while slash < len && kind_char(text[from + slash])
        invariant
            from + len == to <= text@.len(),
            cut == text@.subrange(from as int, to as int),
            8 <= slash <= len,
            spec_kind_end(cut, slash as int) == spec_kind_end(cut, 8),
        decreases len - slash,
    {
        slash += 1;
    }
    if slash == 8 || slash > 40 || slash + 1 >= len || text[from + slash] != 0x2F {
        return None;
    }
    let mut at = slash + 1;
    while at < len && link_char(text[from + at])
        invariant
            from + len == to <= text@.len(),
            cut == text@.subrange(from as int, to as int),
            slash < at <= len,
            spec_run_end(cut, Seq::empty(), at as int) == spec_run_end(
                cut,
                Seq::empty(),
                slash + 1,
            ),
        decreases len - at,
    {
        at += 1;
    }
    if at == len {
        Some(slash)
    } else {
        None
    }
}

// KL-2. `spec_key` of the characters from `first` on.
fn key_from(text: &[u32], first: usize) -> (r: bool)
    requires
        first <= text.len(),
    ensures
        r == spec_key(text@.skip(first as int)),
{
    let ghost rest = text@.skip(first as int);
    if text.len() - first > 128 {
        return false;
    }
    let mut at = first;
    let mut fresh = true;
    while at < text.len()
        invariant
            first <= at <= text@.len(),
            rest == text@.skip(first as int),
            spec_names(rest, at - first, fresh) == spec_names(rest, 0, true),
        decreases text@.len() - at,
    {
        let code = text[at];
        if code == 0x2E {
            if fresh {
                return false;
            }
            fresh = true;
        } else if matches!(code, 0x30..=0x39 | 0x5F | 0x61..=0x7A) {
            fresh = false;
        } else {
            return false;
        }
        at += 1;
    }
    !fresh
}

// The code points of an ASCII text of at most `most` characters, and nothing for
// every other text.
fn ascii_codes(text: &str, most: usize) -> (codes: Option<Vec<u32>>)
    ensures
        codes is Some <==> vstd::utf8::is_ascii_chars(text@) && text@.len() <= most,
        codes matches Some(codes) ==> codes@ == spec_codes(text@),
{
    if !text.is_ascii() {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes.len() > most {
        return None;
    }
    let mut codes: Vec<u32> = Vec::new();
    let mut at: usize = 0;
    while at < bytes.len()
        invariant
            at <= bytes@.len(),
            bytes@.len() == text@.len(),
            vstd::utf8::is_ascii_chars(text@),
            forall|k: int| 0 <= k < text@.len() ==> #[trigger] bytes@[k] == text@[k] as u8,
            codes@ == spec_codes(text@).take(at as int),
        decreases bytes@.len() - at,
    {
        codes.push(u32::from(bytes[at]));
        at += 1;
    }
    Some(codes)
}

// KL-5. For each place of a text of `count` characters, whether it is taken:
// `spec_taken`. The stretches are gone over once here, not once for each
// character.
fn taken_places(count: usize, taken: &[Address]) -> (marks: Vec<bool>)
    ensures
        marks@.len() == count,
        forall|at: int| 0 <= at < count ==> #[trigger] marks@[at] == spec_taken(taken@, at),
{
    let mut marks: Vec<bool> = Vec::new();
    while marks.len() < count
        invariant
            marks@.len() <= count,
            forall|at: int| 0 <= at < marks@.len() ==> !(#[trigger] marks@[at]),
        decreases count - marks@.len(),
    {
        marks.push(false);
    }
    let mut j: usize = 0;
    while j < taken.len()
        invariant
            j <= taken@.len(),
            marks@.len() == count,
            forall|at: int|
                0 <= at < count ==> #[trigger] marks@[at] == spec_taken(taken@.take(j as int), at),
        decreases taken@.len() - j,
    {
        let stretch = taken[j];
        let ghost before = marks@;
        let mut at = stretch.from;
        while at < stretch.to && at < count
            invariant
                stretch.from <= at,
                at <= stretch.to || at == stretch.from,
                marks@.len() == count,
                before.len() == count,
                forall|i: int|
                    0 <= i < count ==> #[trigger] marks@[i] == (before[i] || stretch.from <= i
                        < at),
            decreases count - at,
        {
            marks[at] = true;
            at += 1;
        }
        proof {
            assert(taken@.take(j + 1).drop_last() =~= taken@.take(j as int));
        }
        j += 1;
    }
    proof {
        assert(taken@.take(taken@.len() as int) =~= taken@);
    }
    marks
}

// KL-6. `spec_start`.
fn starts_at(text: &[u32], marks: &[bool], Ghost(taken): Ghost<Seq<Address>>, at: usize) -> (r:
    bool)
    requires
        at < text.len(),
        marks@.len() == text@.len(),
        forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken, k),
    ensures
        r == spec_start(text@, taken, at as int),
{
    if !scheme_at(text, at) || (at > 0 && letter_or_digit(text[at - 1])) {
        return false;
    }
    let end = at + 8;
    let mut k = at;
    while k < end
        invariant
            at <= k <= end <= marks@.len(),
            end == at + 8,
            forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken, k),
            spec_clear(taken, k as int, end as int) == spec_clear(taken, at as int, end as int),
        decreases end - k,
    {
        if marks[k] {
            return false;
        }
        k += 1;
    }
    true
}

// KL-6. `spec_to`, where the scheme stands at `at`.
fn end_at(text: &[u32], marks: &[bool], Ghost(taken): Ghost<Seq<Address>>, at: usize) -> (to: usize)
    requires
        at + 8 <= text.len(),
        marks@.len() == text@.len(),
        forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken, k),
    ensures
        to == spec_to(text@, taken, at as int),
        at + 8 <= to <= text@.len(),
{
    let first = at + 8;
    let mut end = first;
    while end < text.len() && link_char(text[end]) && !marks[end]
        invariant
            first <= end <= text@.len(),
            marks@.len() == text@.len(),
            forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken, k),
            spec_run_end(text@, taken, end as int) == spec_run_end(text@, taken, first as int),
        decreases text@.len() - end,
    {
        end += 1;
    }
    let mut to = end;
    while to > first && matches!(text[to - 1], 0x2E | 0x3F)
        invariant
            first <= to <= end <= text@.len(),
            spec_kept(text@, first as int, to as int) == spec_kept(text@, first as int, end as int),
        decreases to,
    {
        to -= 1;
    }
    to
}

// KL-6. Whether the rule has an app link at `at`.
spec fn spec_link_at(text: Seq<u32>, taken: Seq<Address>, at: int) -> bool {
    spec_start(text, taken, at) && spec_app_link(text.subrange(at, spec_to(text, taken, at)))
}

// KL-1. `spec_kind_end` goes over characters of a kind up to the first other one.
proof fn lemma_kind_end(text: Seq<u32>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_kind_end(text, at) <= text.len(),
        forall|k: int| at <= k < spec_kind_end(text, at) ==> spec_kind_char(#[trigger] text[k]),
    decreases text.len() - at,
{
    if at < text.len() && spec_kind_char(text[at]) {
        lemma_kind_end(text, at + 1);
    }
}

// KL-1. It is the first place with another character.
proof fn lemma_kind_ends_at(text: Seq<u32>, at: int, to: int)
    requires
        0 <= at <= to < text.len(),
        !spec_kind_char(text[to]),
        forall|k: int| at <= k < to ==> spec_kind_char(#[trigger] text[k]),
    ensures
        spec_kind_end(text, at) == to,
    decreases to - at,
{
    if at < to {
        lemma_kind_ends_at(text, at + 1, to);
    }
}

// KL-1, KL-6. `spec_run_end` goes over characters of a link outside `taken`, up to
// the first place that has none.
proof fn lemma_run_end(text: Seq<u32>, taken: Seq<Address>, at: int)
    requires
        0 <= at <= text.len(),
    ensures
        at <= spec_run_end(text, taken, at) <= text.len(),
        forall|k: int|
            at <= k < spec_run_end(text, taken, at) ==> spec_link_char(#[trigger] text[k])
                && !spec_taken(taken, k),
        spec_run_end(text, taken, at) < text.len() ==> !spec_link_char(
            text[spec_run_end(text, taken, at)],
        ) || spec_taken(taken, spec_run_end(text, taken, at)),
    decreases text.len() - at,
{
    if at < text.len() && spec_link_char(text[at]) && !spec_taken(taken, at) {
        lemma_run_end(text, taken, at + 1);
    }
}

// KL-1, KL-6. It is the first such place.
proof fn lemma_run_ends_at(text: Seq<u32>, taken: Seq<Address>, at: int, to: int)
    requires
        0 <= at <= to <= text.len(),
        forall|k: int| at <= k < to ==> spec_link_char(#[trigger] text[k]) && !spec_taken(taken, k),
        to < text.len() ==> !spec_link_char(text[to]) || spec_taken(taken, to),
    ensures
        spec_run_end(text, taken, at) == to,
    decreases to - at,
{
    if at < to {
        lemma_run_ends_at(text, taken, at + 1, to);
    }
}

// KL-5. The two ways to say that a character is taken are one.
proof fn lemma_free(taken: Seq<Address>, at: int)
    ensures
        spec_free(taken, at) <==> !spec_taken(taken, at),
    decreases taken.len(),
{
    if taken.len() > 0 {
        let before = taken.drop_last();
        lemma_free(before, at);
        if spec_free(before, at) && !(taken.last().from <= at < taken.last().to) {
            assert forall|j: int| 0 <= j < taken.len() implies !((#[trigger] taken[j]).from <= at
                < taken[j].to) by {
                if j < before.len() {
                    assert(before[j] == taken[j]);
                }
            }
        }
    }
}

// KL-6. `spec_clear` asks each character.
proof fn lemma_clear(taken: Seq<Address>, from: int, to: int)
    ensures
        spec_clear(taken, from, to) <==> forall|k: int|
            from <= k < to ==> !(#[trigger] spec_taken(taken, k)),
    decreases to - from,
{
    if from < to {
        lemma_clear(taken, from + 1, to);
    }
}

// KL-6. `spec_kept` leaves out marks of the sentence alone, and all of them.
proof fn lemma_kept(text: Seq<u32>, from: int, to: int)
    requires
        from <= to,
    ensures
        from <= spec_kept(text, from, to) <= to,
        forall|k: int|
            spec_kept(text, from, to) <= k < to ==> #[trigger] text[k] == 0x2E || text[k] == 0x3F,
        from < spec_kept(text, from, to) ==> text[spec_kept(text, from, to) - 1] != 0x2E
            && text[spec_kept(text, from, to) - 1] != 0x3F,
    decreases to - from,
{
    if from < to && (text[to - 1] == 0x2E || text[to - 1] == 0x3F) {
        lemma_kept(text, from, to - 1);
    }
}

// KL-6. No other end does.
proof fn lemma_kept_is(text: Seq<u32>, from: int, kept: int, to: int)
    requires
        from < kept <= to,
        text[kept - 1] != 0x2E,
        text[kept - 1] != 0x3F,
        forall|k: int| kept <= k < to ==> #[trigger] text[k] == 0x2E || text[k] == 0x3F,
    ensures
        spec_kept(text, from, to) == kept,
    decreases to - kept,
{
    if kept < to {
        lemma_kept_is(text, from, kept, to - 1);
    }
}

// KL-1. The rule and its second statement are one, for any part of a text.
proof fn lemma_reads(text: Seq<u32>, from: int, to: int)
    requires
        0 <= from <= to <= text.len(),
    ensures
        spec_app_link(text.subrange(from, to)) <==> spec_reads_as_link(text, from, to),
{
    let cut = text.subrange(from, to);
    let none = Seq::<Address>::empty();
    if spec_app_link(cut) {
        let slash = spec_kind_end(cut, 8);
        lemma_kind_end(cut, 8);
        lemma_run_end(cut, none, slash + 1);
        assert forall|at: int| from + 8 <= at < from + slash implies spec_kind_holds(
            #[trigger] text[at],
        ) by {
            assert(cut[at - from] == text[at]);
        }
        assert(spec_slash(text, from + slash));
        assert forall|at: int| from + 8 <= at < to implies spec_holds(#[trigger] text[at]) by {
            assert(cut[at - from] == text[at]);
        }
    }
    if spec_reads_as_link(text, from, to) {
        let slash = choose|slash: int|
            from + 9 <= slash <= from + 40 && slash < to - 1 && #[trigger] spec_slash(text, slash)
                && (forall|at: int|
                from + 8 <= at < slash ==> spec_kind_holds(#[trigger] text[at]));
        lemma_kind_ends_at(cut, 8, slash - from);
        lemma_run_ends_at(cut, none, slash - from + 1, to - from);
    }
}

// KL-1. The same for a whole text.
proof fn lemma_reads_whole(text: Seq<char>)
    ensures
        spec_parse(text) is Some <==> spec_reads_as_link(spec_codes(text), 0, text.len() as int),
        spec_parse(text) is Some <==> spec_app_link(spec_codes(text)),
{
    let codes = spec_codes(text);
    assert(codes.subrange(0, codes.len() as int) =~= codes);
    lemma_reads(codes, 0, codes.len() as int);
}

// KL-2. What `spec_names` asks of a key from `at` on, in the words of
// `spec_key_text`.
spec fn spec_key_text_from(key: Seq<char>, at: int, fresh: bool) -> bool {
    &&& at == key.len() ==> !fresh
    &&& at < key.len() && fresh ==> key[at] != '.'
    &&& forall|k: int|
        at <= k < key.len() ==> 'a' <= #[trigger] key[k] <= 'z' || '0' <= key[k] <= '9' || key[k]
            == '_' || key[k] == '.'
    &&& forall|k: int|
        at <= k < key.len() && #[trigger] key[k] == '.' ==> k < key.len() - 1 && key[k + 1] != '.'
}

proof fn lemma_names(key: Seq<char>, at: int, fresh: bool)
    requires
        0 <= at <= key.len(),
    ensures
        spec_names(spec_codes(key), at, fresh) == spec_key_text_from(key, at, fresh),
    decreases key.len() - at,
{
    if at < key.len() {
        lemma_names(key, at + 1, key[at] == '.');
    }
}

// KL-2. The two ways to say what a key is are one.
proof fn lemma_key(key: Seq<char>)
    ensures
        spec_key(spec_codes(key)) <==> spec_key_text(key),
{
    lemma_names(key, 0, true);
}

// KL-6. What the rule has at a place reads as an app link that somebody typed.
proof fn lemma_typed(text: Seq<u32>, taken: Seq<Address>, at: int)
    requires
        spec_link_at(text, taken, at),
    ensures
        spec_reads_as_typed(text, taken, at, spec_to(text, taken, at)),
{
    let end = spec_run_end(text, taken, at + 8);
    let to = spec_to(text, taken, at);
    lemma_run_end(text, taken, at + 8);
    lemma_kept(text, at + 8, end);
    lemma_reads(text, at, to);
    lemma_clear(taken, at, at + 8);
    assert forall|k: int| at <= k < end implies #[trigger] spec_free(taken, k) by {
        lemma_free(taken, k);
        if k >= at + 8 {
            assert(spec_link_char(text[k]));
        }
    }
    lemma_free(taken, end);
    assert(spec_stops(text, taken, end));
}

// KL-7. And whatever reads as one starts where the rule has one, and ends there
// too.
proof fn lemma_typed_is_found(text: Seq<u32>, taken: Seq<Address>, at: int, to: int)
    requires
        spec_reads_as_typed(text, taken, at, to),
    ensures
        spec_link_at(text, taken, at),
        spec_to(text, taken, at) == to,
{
    let stop = choose|stop: int|
        to <= stop <= text.len() && #[trigger] spec_stops(text, taken, stop) && (forall|k: int|
            to <= k < stop ==> (#[trigger] text[k] == 0x2E || text[k] == 0x3F) && spec_free(
                taken,
                k,
            ));
    assert forall|k: int| at <= k < stop implies !(#[trigger] spec_taken(taken, k)) by {
        lemma_free(taken, k);
        if k >= to {
            assert(text[k] == 0x2E || text[k] == 0x3F);
        }
    }
    lemma_clear(taken, at, at + 8);
    lemma_free(taken, stop);
    lemma_run_ends_at(text, taken, at + 8, stop);
    lemma_kept_is(text, at + 8, to, stop);
    lemma_reads(text, at, to);
}

// KL-5. An app link is longer than its scheme, and ends inside the text.
proof fn lemma_longer(text: Seq<u32>, taken: Seq<Address>, at: int)
    requires
        spec_link_at(text, taken, at),
    ensures
        0 <= at,
        at + 11 <= spec_to(text, taken, at) <= text.len(),
{
    lemma_typed(text, taken, at);
}

// KL-7. What the rule's list up to place `upto` keeps of its entry `k`: an app
// link where the rule has one.
proof fn lemma_entry(text: Seq<u32>, taken: Seq<Address>, upto: int, k: int)
    requires
        0 <= k < spec_links_before(text, taken, upto).len(),
    ensures
        0 <= spec_links_before(text, taken, upto)[k].0 < upto,
        spec_link_at(text, taken, spec_links_before(text, taken, upto)[k].0),
        spec_links_before(text, taken, upto)[k].1 == spec_to(
            text,
            taken,
            spec_links_before(text, taken, upto)[k].0,
        ),
    decreases upto,
{
    if upto > 0 && k < spec_links_before(text, taken, upto - 1).len() {
        lemma_entry(text, taken, upto - 1, k);
    }
}

// KL-5. Two entries of the rule's list are apart.
proof fn lemma_apart(text: Seq<u32>, taken: Seq<Address>, upto: int, j: int, k: int)
    requires
        0 <= j < k < spec_links_before(text, taken, upto).len(),
    ensures
        spec_links_before(text, taken, upto)[j].1 <= spec_links_before(text, taken, upto)[k].0,
    decreases upto,
{
    if upto > 0 {
        let before = spec_links_before(text, taken, upto - 1);
        let last = before.len() - 1;
        if k <= last {
            lemma_apart(text, taken, upto - 1, j, k);
        } else if j < last {
            lemma_apart(text, taken, upto - 1, j, last);
            lemma_entry(text, taken, upto - 1, last);
        }
    }
}

// KL-7. The entry of the rule's list that holds a place where the rule has an app
// link.
proof fn lemma_holds_start(text: Seq<u32>, taken: Seq<Address>, upto: int, at: int) -> (k: int)
    requires
        0 <= at < upto,
        spec_link_at(text, taken, at),
    ensures
        0 <= k < spec_links_before(text, taken, upto).len(),
        spec_links_before(text, taken, upto)[k].0 <= at < spec_links_before(text, taken, upto)[k].1,
    decreases upto,
{
    if at < upto - 1 {
        lemma_holds_start(text, taken, upto - 1, at)
    } else {
        let k = spec_links_before(text, taken, upto).len() - 1;
        lemma_longer(text, taken, at);
        if k >= 0 {
            lemma_entry(text, taken, upto, k);
        }
        k
    }
}

// KL-7. Inside its last app link the rule's list does not change.
proof fn lemma_links_inside(text: Seq<u32>, taken: Seq<Address>, from: int, to: int)
    requires
        0 <= from <= to,
        spec_links_before(text, taken, from).len() > 0,
        to <= spec_links_before(text, taken, from).last().1,
    ensures
        spec_links_before(text, taken, to) == spec_links_before(text, taken, from),
    decreases to - from,
{
    if from < to {
        lemma_links_inside(text, taken, from, to - 1);
    }
}

// KL-1. Every character of an app link is ASCII.
proof fn lemma_a_link_is_ascii(text: Seq<char>)
    requires
        spec_parse(text) is Some,
    ensures
        vstd::utf8::is_ascii_chars(text),
{
    lemma_kl1_what_every_link_is(text);
}

// KL-2. The kind of a text that goes on with `settings/` after its scheme.
proof fn lemma_the_settings_kind(text: Seq<char>)
    requires
        text.len() >= 17,
        text.subrange(8, 17) == "settings/"@,
    ensures
        spec_kind_end(spec_codes(text), 8) == 16,
        spec_codes(text).subrange(8, 16) == spec_settings_kind(),
        spec_codes(text)[16] == 0x2F,
{
    let codes = spec_codes(text);
    reveal_strlit("settings/");
    assert(forall|k: int| 0 <= k < 9 ==> #[trigger] codes[8 + k] == "settings/"@[k] as u32);
    assert(codes[8 + (8 as int)] == 0x2F);
    assert(codes.subrange(8, 16) =~= spec_settings_kind()) by {
        assert forall|k: int| 0 <= k < 8 implies #[trigger] codes.subrange(8, 16)[k]
            == spec_settings_kind()[k] by {
            assert(codes[8 + k] == "settings/"@[k] as u32);
        }
    }
    lemma_kind_ends_at(codes, 8, 16);
}

// KL-2. A link opens a setting exactly when the second statement says so, and the
// key is what follows `settings/`.
proof fn lemma_what_opens_a_setting(text: Seq<char>)
    ensures
        (spec_parse(text) matches Some(AppLinkModel::Setting { key })) <==> spec_reads_as_link(
            spec_codes(text),
            0,
            text.len() as int,
        ) && text.len() > 17 && text.subrange(8, 17) == "settings/"@ && spec_key_text(
            text.skip(17),
        ),
        spec_parse(text) matches Some(AppLinkModel::Setting { key }) ==> key == text.skip(17)
            && text.skip(8) == "settings/"@ + key,
{
    let codes = spec_codes(text);
    lemma_reads_whole(text);
    if let Some(AppLinkModel::Setting { key }) = spec_parse(text) {
        lemma_kl3_a_link_says_only_the_key(text, key);
        reveal_strlit("settings/");
        assert(text.subrange(8, 17) =~= "settings/"@);
    }
    if spec_app_link(codes) && text.len() > 17 && text.subrange(8, 17) == "settings/"@
        && spec_key_text(text.skip(17)) {
        lemma_the_settings_kind(text);
        assert(codes.skip(17) =~= spec_codes(text.skip(17)));
        lemma_key(text.skip(17));
    }
}

// KL-2. Whether the kind, eight characters from the ninth on, is `settings`.
fn is_settings(text: &[u32]) -> (r: bool)
    requires
        text.len() >= 16,
    ensures
        r <==> text@.subrange(8, 16) == spec_settings_kind(),
{
    let r = text[8] == 0x73 && text[9] == 0x65 && text[10] == 0x74 && text[11] == 0x74 && text[12]
        == 0x69 && text[13] == 0x6E && text[14] == 0x67 && text[15] == 0x73;
    proof {
        if r {
            assert(text@.subrange(8, 16) =~= spec_settings_kind());
        }
    }
    r
}

// KL-6. The end of the app link that the rule has at `at`, and `at` where it has
// none.
fn link_at(text: &[u32], marks: &[bool], Ghost(taken): Ghost<Seq<Address>>, at: usize) -> (to:
    usize)
    requires
        at < text.len(),
        marks@.len() == text@.len(),
        forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken, k),
    ensures
        to > at <==> spec_link_at(text@, taken, at as int),
        to > at ==> to == spec_to(text@, taken, at as int),
        at <= to <= text@.len(),
{
    if !starts_at(text, marks, Ghost(taken), at) {
        return at;
    }
    let to = end_at(text, marks, Ghost(taken), at);
    match link_in(text, at, to) {
        Some(_) => to,
        None => at,
    }
}

// KL-5 to KL-7. The clauses of `app_links` hold of the rule's list.
proof fn lemma_clauses(text: Seq<u32>, taken: Seq<Address>, found: Seq<Address>)
    requires
        spec_places(found) == spec_links(text, taken),
    ensures
        forall|k: int|
            0 <= k < found.len() ==> (#[trigger] found[k]).from + 11 <= found[k].to <= text.len(),
        forall|j: int, k: int|
            0 <= j < k < found.len() ==> (#[trigger] found[j]).to <= (#[trigger] found[k]).from,
        forall|k: int, j: int|
            0 <= k < found.len() && 0 <= j < taken.len() && (#[trigger] taken[j]).from < taken[j].to
                ==> (#[trigger] found[k]).to <= taken[j].from || taken[j].to <= found[k].from,
        forall|k: int|
            0 <= k < found.len() ==> spec_reads_as_typed(
                text,
                taken,
                (#[trigger] found[k]).from as int,
                found[k].to as int,
            ),
        forall|k: int, cut: Seq<char>|
            0 <= k < found.len() && #[trigger] spec_codes(cut) == text.subrange(
                (#[trigger] found[k]).from as int,
                found[k].to as int,
            ) ==> spec_parse(cut) is Some,
        forall|at: int, to: int| #[trigger]
            spec_reads_as_typed(text, taken, at, to) ==> spec_in_a_link(found, at),
{
    let places = spec_places(found);
    let n = text.len() as int;
    assert forall|k: int| 0 <= k < found.len() implies spec_reads_as_typed(
        text,
        taken,
        (#[trigger] found[k]).from as int,
        found[k].to as int,
    ) && spec_app_link(text.subrange(found[k].from as int, found[k].to as int)) by {
        lemma_entry(text, taken, n, k);
        lemma_typed(text, taken, places[k].0);
    }
    assert forall|j: int, k: int| 0 <= j < k < found.len() implies (#[trigger] found[j]).to <= (
    #[trigger] found[k]).from by {
        lemma_apart(text, taken, n, j, k);
    }
    assert forall|k: int, j: int|
        0 <= k < found.len() && 0 <= j < taken.len() && (#[trigger] taken[j]).from
            < taken[j].to implies (#[trigger] found[k]).to <= taken[j].from || taken[j].to
        <= found[k].from by {
        // The later of the two starts would be in both.
        let at = if found[k].from <= taken[j].from {
            taken[j].from as int
        } else {
            found[k].from as int
        };
        if at < found[k].to && at < taken[j].to {
            assert(spec_free(taken, at));
        }
    }
    assert forall|at: int, to: int| #[trigger]
        spec_reads_as_typed(text, taken, at, to) implies spec_in_a_link(found, at) by {
        lemma_typed_is_found(text, taken, at, to);
        let k = lemma_holds_start(text, taken, n, at);
    }
}

// What the texts of the lemmas in values are put together from, as codes: the
// scheme, `KYUBI://`, `settings/`, `kyubi://settings/`, `appearance.colours.theme` and
// `https://example.org`.
spec fn spec_scheme_codes() -> Seq<u32> {
    seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
}

spec fn spec_scheme_in_capitals() -> Seq<u32> {
    seq![0x4Bu32, 0x59u32, 0x55u32, 0x42u32, 0x49u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
}

spec fn spec_kind_codes() -> Seq<u32> {
    seq![0x73u32, 0x65u32, 0x74u32, 0x74u32, 0x69u32, 0x6Eu32, 0x67u32, 0x73u32, 0x2Fu32]
}

spec fn spec_to_a_setting() -> Seq<u32> {
    spec_scheme_codes() + spec_kind_codes()
}

spec fn spec_key_codes() -> Seq<u32> {
    seq![0x61u32, 0x70u32, 0x70u32, 0x65u32, 0x61u32, 0x72u32, 0x61u32, 0x6Eu32] + seq![
        0x63u32,
        0x65u32,
        0x2Eu32,
        0x63u32,
        0x6Fu32,
        0x6Cu32,
        0x6Fu32,
        0x75u32,
    ] + seq![0x72u32, 0x73u32, 0x2Eu32, 0x74u32, 0x68u32, 0x65u32, 0x6Du32, 0x65u32]
}

spec fn spec_site() -> Seq<u32> {
    seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x2Fu32] + seq![
        0x65u32,
        0x78u32,
        0x61u32,
        0x6Du32,
        0x70u32,
        0x6Cu32,
        0x65u32,
        0x2Eu32,
        0x6Fu32,
        0x72u32,
        0x67u32,
    ]
}

// KL-2, over codes, for the lemmas in values: whether an app link has the kind
// `settings` and a key, and whether it lacks one of them.
spec fn spec_says_setting(codes: Seq<u32>) -> bool {
    &&& spec_app_link(codes)
    &&& spec_kind_end(codes, 8) == 16
    &&& codes.subrange(8, 16) =~= spec_settings_kind()
    &&& spec_key(codes.skip(17))
}

spec fn spec_says_unknown(codes: Seq<u32>) -> bool {
    let slash = spec_kind_end(codes, 8);
    &&& spec_app_link(codes)
    &&& !(codes.subrange(8, slash) =~= spec_settings_kind() && spec_key(codes.skip(slash + 1)))
}

// What the lemmas in values take from the codes of a text. They hide the rule, so
// that it is unfolded here once, and not beside itself for each value.
proof fn lemma_no_link(text: Seq<char>)
    requires
        !spec_app_link(spec_codes(text)),
    ensures
        spec_parse(text) is None,
{
}

proof fn lemma_unknown(text: Seq<char>)
    requires
        spec_says_unknown(spec_codes(text)),
    ensures
        spec_is_unknown(text),
{
}

proof fn lemma_opens(text: Seq<char>)
    requires
        spec_says_setting(spec_codes(text)),
    ensures
        spec_opens_setting(text, text.skip(17)),
{
}

/// Reads an app link: says what a whole text opens, or nothing when it is none.
/// Nothing is trimmed, decoded or folded before.
///
/// - KL-1: a text is an app link exactly when it is `kyubi://` in any ASCII case,
///   a kind of one to 32 small ASCII letters, digits and `-`, a `/`, and one or
///   more ASCII letters, digits and `.`, `_`, `~`, `%`, `/`, `?`, `=`, `&`, `+`
///   and `-`; at most 1,024 bytes in all.
/// - KL-2: it opens a setting exactly when its kind is `settings` and its rest is
///   the key of one, and that rest, unchanged, is the key. Every other app link is
///   [`AppLink::Unknown`].
/// - KL-3: the key holds small ASCII letters, digits, `_` and dots alone, and no
///   other function gives one.
/// - KL-8: the function has no precondition and never panics.
pub fn parse(text: &str) -> (link: Option<AppLink>)
    ensures
        link is Some <==> spec_parse(text@) is Some,
        link matches Some(opened) ==> spec_parse(text@) == Some(opened@),
        // What follows names none of the functions the rule is written with.
        // KL-1.
        link is Some <==> spec_reads_as_link(spec_codes(text@), 0, text@.len() as int),
        // KL-2, KL-3.
        (link is Some && link->Some_0 is Setting) <==> spec_reads_as_link(
            spec_codes(text@),
            0,
            text@.len() as int,
        ) && text@.len() > 17 && text@.subrange(8, 17) == "settings/"@ && spec_key_text(
            text@.skip(17),
        ),
        link matches Some(AppLink::Setting { key }) ==> spec_key_text(key@) && text@.skip(8)
            == "settings/"@ + key@,
{
    proof {
        lemma_reads_whole(text@);
        lemma_what_opens_a_setting(text@);
        if spec_parse(text@) is Some {
            lemma_a_link_is_ascii(text@);
        }
    }
    let codes = ascii_codes(text, 1024)?;
    let codes = codes.as_slice();
    proof {
        assert(codes@.subrange(0, codes@.len() as int) =~= spec_codes(text@));
    }
    let slash = link_in(codes, 0, codes.len())?;
    if slash != 16 || !is_settings(codes) || !key_from(codes, 17) {
        return Some(AppLink::Unknown);
    }
    let bytes = text.as_bytes();
    let mut key = String::new();
    let mut at: usize = 17;
    proof {
        vstd::utf8::is_ascii_chars_encode_utf8(text@);
    }
    while at < bytes.len()
        invariant
            17 <= at <= bytes@.len(),
            bytes@.len() == text@.len(),
            vstd::utf8::is_ascii_chars(text@),
            forall|k: int| 0 <= k < text@.len() ==> #[trigger] bytes@[k] == text@[k] as u8,
            key@ == text@.subrange(17, at as int),
        decreases bytes@.len() - at,
    {
        key.push(bytes[at] as char);
        at += 1;
    }
    Some(AppLink::Setting { key: SettingKey { text: key } })
}

/// Writes the app link of a setting, for the clipboard, or nothing when `key` is
/// none that a link can name.
///
/// - KL-4: the link is `kyubi://settings/` and the key, and exists exactly when
///   the key is one ([`parse`], KL-2). Read back, it opens the setting with exactly
///   that key.
/// - KL-8: the function has no precondition and never panics.
pub fn setting_link(key: &str) -> (link: Option<String>)
    ensures
        link is Some <==> spec_key_text(key@),
        link matches Some(written) ==> written@ == "kyubi://settings/"@ + key@,
        // KL-4, a second time. Read back.
        link matches Some(written) ==> spec_parse(written@) == Some(
            AppLinkModel::Setting { key: key@ },
        ),
{
    proof {
        lemma_key(key@);
        if spec_key_text(key@) {
            lemma_kl4_every_key_has_its_link(key@);
        }
    }
    let codes = ascii_codes(key, 128)?;
    proof {
        assert(codes@.skip(0) =~= codes@);
    }
    if key_from(codes.as_slice(), 0) {
        let mut link = String::new();
        link.push_str("kyubi://settings/");
        link.push_str(key);
        Some(link)
    } else {
        None
    }
}

/// Finds the app links that somebody typed in a text, given as its characters'
/// code points in order, outside the stretches `taken`: the web addresses that
/// [`addresses`] finds in the same text. The shell draws the characters of each
/// stretch as a link whose target is those same characters, and gives
/// [`matrix_names`] both lists, one after the other, as what is taken. Places
/// count characters, not bytes.
///
/// - KL-5: the stretches stand in the text's order, inside the text, apart from
///   each other and from every stretch in `taken`, whatever `taken` holds.
/// - KL-6: one starts at `kyubi://`, in any ASCII case, where no ASCII letter or
///   digit stands right before it. It ends before the first character that no app
///   link holds, or that is taken; but from its end every `.` and `?` goes back to
///   the sentence. What is left is an app link by itself (KL-1).
/// - KL-7: none is missed: every place where one starts is in one of the stretches.
///   It starts one, or it lies inside one that started before it.
/// - KL-8: the function has no precondition and never panics, also for stretches
///   that overlap, end before they start or lie outside the text.
///
/// [`addresses`]: crate::message_text::addresses
/// [`matrix_names`]: crate::message_text::matrix_names
pub fn app_links(text: &[u32], taken: &[Address]) -> (found: Vec<Address>)
    ensures
        spec_places(found@) == spec_links(text@, taken@),
        // What follows is said of the answer itself, and names none of the
        // functions the rule is written with.
        // KL-5. In order, apart and inside the text.
        forall|k: int|
            0 <= k < found@.len() ==> (#[trigger] found@[k]).from + 11 <= found@[k].to
                <= text@.len(),
        forall|j: int, k: int|
            0 <= j < k < found@.len() ==> (#[trigger] found@[j]).to <= (#[trigger] found@[k]).from,
        // KL-5. None holds a character of a web address.
        forall|k: int, j: int|
            0 <= k < found@.len() && 0 <= j < taken@.len() && (#[trigger] taken@[j]).from
                < taken@[j].to ==> (#[trigger] found@[k]).to <= taken@[j].from || taken@[j].to
                <= found@[k].from,
        // KL-6. Each reads as one.
        forall|k: int|
            0 <= k < found@.len() ==> spec_reads_as_typed(
                text@,
                taken@,
                (#[trigger] found@[k]).from as int,
                found@[k].to as int,
            ),
        // KL-6. `parse` accepts the characters of each, cut out by themselves.
        forall|k: int, cut: Seq<char>|
            0 <= k < found@.len() && #[trigger] spec_codes(cut) == text@.subrange(
                (#[trigger] found@[k]).from as int,
                found@[k].to as int,
            ) ==> spec_parse(cut) is Some,
        // KL-7. None is missed.
        forall|at: int, to: int| #[trigger]
            spec_reads_as_typed(text@, taken@, at, to) ==> spec_in_a_link(found@, at),
{
    let marks = taken_places(text.len(), taken);
    let marks = marks.as_slice();
    // One pass from the left. After an app link the scan goes on from its end. After
    // a stretch that is none it goes on one place further: another scheme can begin
    // only at the last characters of the stretch, which holds no `:`, so none is read
    // more than a few times.
    let mut found: Vec<Address> = Vec::new();
    let mut at: usize = 0;
    while at < text.len()
        invariant
            at <= text@.len(),
            marks@.len() == text@.len(),
            forall|k: int| 0 <= k < marks@.len() ==> #[trigger] marks@[k] == spec_taken(taken@, k),
            spec_places(found@) == spec_links_before(text@, taken@, at as int),
            found@.len() > 0 ==> found@.last().to <= at,
        decreases text@.len() - at,
    {
        let to = link_at(text, marks, Ghost(taken@), at);
        if to > at {
            found.push(Address { from: at, to });
            proof {
                lemma_links_inside(text@, taken@, at + 1, to as int);
            }
            at = to;
        } else {
            at += 1;
        }
    }
    proof {
        lemma_clauses(text@, taken@, found@);
    }
    found
}

/// KL-2, in values: whether a text opens the setting `key`.
pub open spec fn spec_opens_setting(text: Seq<char>, key: Seq<char>) -> bool {
    spec_parse(text) == Some(AppLinkModel::Setting { key })
}

/// KL-2, in values: whether a text is an app link that this version does not know.
pub open spec fn spec_is_unknown(text: Seq<char>) -> bool {
    spec_parse(text) == Some(AppLinkModel::Unknown)
}

/// KL-6, in values: the app links of a text in which no web address stands.
pub closed spec fn spec_links_alone(text: Seq<u32>) -> Seq<(int, int)> {
    spec_links(text, Seq::empty())
}

/// KL-2. What a link's value says is what its case says. For the modules that hold an
/// [`AppLink`] and cannot see how its value is defined.
pub proof fn lemma_kl2_what_a_link_says(link: AppLink)
    ensures
        link is Unknown <==> link@ is Unknown,
        link matches AppLink::Setting { key } ==> link@ == (AppLinkModel::Setting { key: key@ }),
{
}

/// KL-1, in literal terms: how an app link begins, and that it draws as it is
/// written: `kyubi://`, each letter small or not, and after it only printable
/// ASCII, no space, no quotation mark and no `#` among it. So it is no address of
/// the web, of mail, of a file or of anything else that is not Kyubi's.
pub open spec fn spec_opens_kyubi(text: Seq<char>) -> bool {
    &&& 11 <= text.len() <= 1024
    &&& text[0] == 'k' || text[0] == 'K'
    &&& text[1] == 'y' || text[1] == 'Y'
    &&& text[2] == 'u' || text[2] == 'U'
    &&& text[3] == 'b' || text[3] == 'B'
    &&& text[4] == 'i' || text[4] == 'I'
    &&& text[5] == ':'
    &&& text[6] == '/'
    &&& text[7] == '/'
    &&& forall|k: int| 0 <= k < text.len() ==> '%' <= #[trigger] text[k] <= '~'
}

/// KL-1. Every app link opens like one, in literal terms. The sanitizer's HS-3
/// rests on it: such a target has none of the schemes that a browser is given,
/// and is no Matrix link.
pub proof fn lemma_kl1_what_every_link_is(text: Seq<char>)
    requires
        spec_parse(text) is Some,
    ensures
        spec_opens_kyubi(text),
{
    let codes = spec_codes(text);
    lemma_reads_whole(text);
    assert forall|k: int| 0 <= k < text.len() implies '%' <= #[trigger] text[k] <= '~' by {
        if k >= 8 {
            assert(spec_holds(codes[k]));
        }
    }
}

/// KL-1. The two writings of each list of characters are one for every code, and
/// both sides of their edges: `$%&'`, `*+,-./`, `09:;<=>?@A`, `Z[`, `^_` and the
/// backtick, `az{}~` and U+007F in a rest; `,-./09:` and `@AZ_`, the backtick and
/// `az{` in a kind; and letters beyond ASCII and the highest code in neither.
pub proof fn lemma_kl1_characters_in_values()
    ensures
        forall|code: u32| #![auto] spec_link_char(code) <==> spec_holds(code),
        forall|code: u32| #![auto] spec_kind_char(code) <==> spec_kind_holds(code),
        !spec_link_char(0x20) && !spec_link_char(0x21) && !spec_link_char(0x23) && !spec_link_char(
            0x24,
        ),
        spec_link_char(0x25) && spec_link_char(0x26) && !spec_link_char(0x27),
        !spec_link_char(0x2A) && spec_link_char(0x2B) && !spec_link_char(0x2C) && spec_link_char(
            0x2D,
        ) && spec_link_char(0x2E) && spec_link_char(0x2F),
        spec_link_char(0x30) && spec_link_char(0x39) && !spec_link_char(0x3A) && !spec_link_char(
            0x3B,
        ) && !spec_link_char(0x3C),
        spec_link_char(0x3D) && !spec_link_char(0x3E) && spec_link_char(0x3F) && !spec_link_char(
            0x40,
        ),
        spec_link_char(0x41) && spec_link_char(0x5A) && !spec_link_char(0x5B) && !spec_link_char(
            0x5E,
        ) && spec_link_char(0x5F) && !spec_link_char(0x60),
        spec_link_char(0x61) && spec_link_char(0x7A) && !spec_link_char(0x7B) && !spec_link_char(
            0x7D,
        ) && spec_link_char(0x7E) && !spec_link_char(0x7F),
        !spec_link_char(0xE4) && !spec_link_char(0x202E) && !spec_link_char(0xFF0F)
            && !spec_link_char(0xFFFF_FFFF),
        !spec_kind_char(0x2C) && spec_kind_char(0x2D) && !spec_kind_char(0x2E) && !spec_kind_char(
            0x2F,
        ),
        spec_kind_char(0x30) && spec_kind_char(0x39) && !spec_kind_char(0x3A),
        !spec_kind_char(0x41) && !spec_kind_char(0x5A) && !spec_kind_char(0x5F) && !spec_kind_char(
            0x60,
        ),
        spec_kind_char(0x61) && spec_kind_char(0x7A) && !spec_kind_char(0x7B) && !spec_kind_char(
            0xE4,
        ),
{
}

/// KL-1, KL-2, in values: the three limits. A kind has one to 32 characters, a key
/// one to 128, and a link of the kind `a` a rest of one to 1,014, so that with the
/// ten characters before it it has 1,024.
pub proof fn lemma_kl1_lengths_in_values(count: nat)
    ensures
        spec_parse("kyubi://"@ + Seq::new(count, |k: int| 'a') + "/x"@) is Some <==> 1 <= count
            <= 32,
        spec_parse("kyubi://a/"@ + Seq::new(count, |k: int| 'x')) is Some <==> 1 <= count <= 1014,
        spec_opens_setting(
            "kyubi://settings/"@ + Seq::new(count, |k: int| 'a'),
            Seq::new(count, |k: int| 'a'),
        ) <==> 1 <= count <= 128,
        spec_is_unknown("kyubi://settings/"@ + Seq::new(count, |k: int| 'a')) <==> 129 <= count
            <= 1007,
{
    let letters = Seq::new(count, |k: int| 'a');
    let others = Seq::new(count, |k: int| 'x');
    reveal_strlit("kyubi://");
    reveal_strlit("/x");
    reveal_strlit("kyubi://a/");
    reveal_strlit("kyubi://settings/");
    reveal_strlit("settings/");
    let kind = spec_codes("kyubi://"@ + letters + "/x"@);
    lemma_kind_ends_at(kind, 8, 8 + count as int);
    lemma_run_ends_at(kind, Seq::empty(), 9 + count as int, 10 + count as int);
    let rest = spec_codes("kyubi://a/"@ + others);
    lemma_kind_ends_at(rest, 8, 9);
    lemma_run_ends_at(rest, Seq::empty(), 10, 10 + count as int);
    let text = "kyubi://settings/"@ + letters;
    let codes = spec_codes(text);
    assert(text.subrange(8, 17) =~= "settings/"@);
    lemma_the_settings_kind(text);
    lemma_run_ends_at(codes, Seq::empty(), 17, 17 + count as int);
    assert(text.skip(17) =~= letters);
    assert(codes.skip(17) =~= spec_codes(letters));
    lemma_key(letters);
}

/// KL-3. What a link that opens a setting says is the setting's key and nothing
/// beside it: behind the scheme stands `settings/` and the key, unchanged, and the
/// key is one. So two links that open the same setting are the same but for the
/// case of their scheme.
pub proof fn lemma_kl3_a_link_says_only_the_key(text: Seq<char>, key: Seq<char>)
    requires
        spec_parse(text) == Some(AppLinkModel::Setting { key }),
    ensures
        spec_key_text(key),
        text.len() == 17 + key.len(),
        text.skip(8) == "settings/"@ + key,
{
    let codes = spec_codes(text);
    assert(codes.subrange(8, spec_kind_end(codes, 8)).len() == spec_settings_kind().len());
    assert(codes.skip(17) =~= spec_codes(key));
    lemma_key(key);
    reveal_strlit("settings/");
}

/// KL-3, in literal terms: none of the characters that would let a key carry more
/// than a name stands in one: a capital letter, `/`, `=`, `?`, `&`, `%`, `:`, `@`,
/// `#`, `!`, `$`, `+`, `-`, `~`, a space, or any character beyond ASCII, those that
/// turn a text around among them.
pub proof fn lemma_kl3_what_no_key_holds(key: Seq<char>, at: int)
    requires
        spec_key_text(key),
        0 <= at < key.len(),
    ensures
        !('A' <= key[at] <= 'Z'),
        key[at] != '/' && key[at] != '=' && key[at] != '?' && key[at] != '&' && key[at] != '%',
        key[at] != ':' && key[at] != '@' && key[at] != '#' && key[at] != '!' && key[at] != '$',
        key[at] != '+' && key[at] != '-' && key[at] != '~' && key[at] != ' ',
        key[at] < '{',
{
}

/// KL-4. Every key has its link, and the link reads back as exactly that key.
pub proof fn lemma_kl4_every_key_has_its_link(key: Seq<char>)
    requires
        spec_key_text(key),
    ensures
        spec_parse("kyubi://settings/"@ + key) == Some(AppLinkModel::Setting { key }),
{
    let text = "kyubi://settings/"@ + key;
    let codes = spec_codes(text);
    reveal_strlit("kyubi://settings/");
    reveal_strlit("settings/");
    assert(text.subrange(8, 17) =~= "settings/"@);
    lemma_the_settings_kind(text);
    lemma_key(key);
    assert(text.skip(17) =~= key);
    assert(codes.skip(17) =~= spec_codes(key));
    lemma_run_ends_at(codes, Seq::empty(), 17, codes.len() as int);
}

/// KL-1, KL-2, in values: links that open a setting. D710's example; the scheme in
/// capital letters and in both, but for the key nothing changes; and a key of one
/// character, with digits, with `_` alone in a name, and with four names.
pub proof fn lemma_kl2_settings_in_values()
    ensures
        spec_opens_setting(
            "kyubi://settings/appearance.colours.theme"@,
            "appearance.colours.theme"@,
        ),
        spec_opens_setting(
            "KYUBI://settings/appearance.colours.theme"@,
            "appearance.colours.theme"@,
        ),
        spec_opens_setting("kYuBi://settings/a"@, "a"@),
        spec_opens_setting("kyubi://settings/_"@, "_"@),
        spec_opens_setting("kyubi://settings/0.a_1._.z9"@, "0.a_1._.z9"@),
{
    hide(spec_parse);
    hide(spec_says_setting);
    assert(spec_opens_setting(
        "kyubi://settings/appearance.colours.theme"@,
        "appearance.colours.theme"@,
    )) by {
        reveal_strlit("kyubi://settings/appearance.colours.theme");
        assert(spec_codes("kyubi://settings/appearance.colours.theme"@) =~= spec_to_a_setting()
            + spec_key_codes());
        reveal_strlit("appearance.colours.theme");
        assert(spec_says_setting(spec_to_a_setting() + spec_key_codes())) by (compute_only);
        lemma_opens("kyubi://settings/appearance.colours.theme"@);
        assert("kyubi://settings/appearance.colours.theme"@.skip(17)
            =~= "appearance.colours.theme"@);
    }
    assert(spec_opens_setting(
        "KYUBI://settings/appearance.colours.theme"@,
        "appearance.colours.theme"@,
    )) by {
        reveal_strlit("KYUBI://settings/appearance.colours.theme");
        assert(spec_codes("KYUBI://settings/appearance.colours.theme"@)
            =~= spec_scheme_in_capitals() + spec_kind_codes() + spec_key_codes());
        reveal_strlit("appearance.colours.theme");
        assert(spec_says_setting(spec_scheme_in_capitals() + spec_kind_codes() + spec_key_codes()))
            by (compute_only);
        lemma_opens("KYUBI://settings/appearance.colours.theme"@);
        assert("KYUBI://settings/appearance.colours.theme"@.skip(17)
            =~= "appearance.colours.theme"@);
    }
    assert(spec_opens_setting("kYuBi://settings/a"@, "a"@)) by {
        reveal_strlit("kYuBi://settings/a");
        assert(spec_codes("kYuBi://settings/a"@) =~= seq![
            0x6Bu32,
            0x59u32,
            0x75u32,
            0x42u32,
            0x69u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        reveal_strlit("a");
        assert(spec_says_setting(
            seq![0x6Bu32, 0x59u32, 0x75u32, 0x42u32, 0x69u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        )) by (compute_only);
        lemma_opens("kYuBi://settings/a"@);
        assert("kYuBi://settings/a"@.skip(17) =~= "a"@);
    }
    assert(spec_opens_setting("kyubi://settings/_"@, "_"@)) by {
        reveal_strlit("kyubi://settings/_");
        assert(spec_codes("kyubi://settings/_"@) =~= spec_to_a_setting() + seq![0x5Fu32]);
        reveal_strlit("_");
        assert(spec_says_setting(spec_to_a_setting() + seq![0x5Fu32])) by (compute_only);
        lemma_opens("kyubi://settings/_"@);
        assert("kyubi://settings/_"@.skip(17) =~= "_"@);
    }
    assert(spec_opens_setting("kyubi://settings/0.a_1._.z9"@, "0.a_1._.z9"@)) by {
        reveal_strlit("kyubi://settings/0.a_1._.z9");
        assert(spec_codes("kyubi://settings/0.a_1._.z9"@) =~= spec_to_a_setting() + seq![
            0x30u32,
            0x2Eu32,
            0x61u32,
            0x5Fu32,
            0x31u32,
            0x2Eu32,
            0x5Fu32,
            0x2Eu32,
            0x7Au32,
            0x39u32,
        ]);
        reveal_strlit("0.a_1._.z9");
        assert(spec_says_setting(
            spec_to_a_setting() + seq![
                0x30u32,
                0x2Eu32,
                0x61u32,
                0x5Fu32,
                0x31u32,
                0x2Eu32,
                0x5Fu32,
                0x2Eu32,
                0x7Au32,
                0x39u32,
            ],
        )) by (compute_only);
        lemma_opens("kyubi://settings/0.a_1._.z9"@);
        assert("kyubi://settings/0.a_1._.z9"@.skip(17) =~= "0.a_1._.z9"@);
    }
}

/// KL-2, in values: app links of a kind that this version does not know, one that
/// begins like `settings` or goes on after it among them, and one of a dash and a
/// digit.
pub proof fn lemma_kl2_other_kinds_in_values()
    ensures
        spec_is_unknown("kyubi://panel/x"@),
        spec_is_unknown("kyubi://setting/a"@),
        spec_is_unknown("kyubi://settings-2/a"@),
        spec_is_unknown("kyubi://-/9"@),
{
    hide(spec_is_unknown);
    hide(spec_says_unknown);
    assert(spec_is_unknown("kyubi://panel/x"@)) by {
        reveal_strlit("kyubi://panel/x");
        assert(spec_codes("kyubi://panel/x"@) =~= spec_scheme_codes() + seq![
            0x70u32,
            0x61u32,
            0x6Eu32,
            0x65u32,
            0x6Cu32,
            0x2Fu32,
            0x78u32,
        ]);
        assert(spec_says_unknown(
            spec_scheme_codes() + seq![
                0x70u32,
                0x61u32,
                0x6Eu32,
                0x65u32,
                0x6Cu32,
                0x2Fu32,
                0x78u32,
            ],
        )) by (compute_only);
        lemma_unknown("kyubi://panel/x"@);
    }
    assert(spec_is_unknown("kyubi://setting/a"@)) by {
        reveal_strlit("kyubi://setting/a");
        assert(spec_codes("kyubi://setting/a"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_says_unknown(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x2Fu32,
                0x61u32,
            ],
        )) by (compute_only);
        lemma_unknown("kyubi://setting/a"@);
    }
    assert(spec_is_unknown("kyubi://settings-2/a"@)) by {
        reveal_strlit("kyubi://settings-2/a");
        assert(spec_codes("kyubi://settings-2/a"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Du32,
            0x32u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_says_unknown(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Du32,
                0x32u32,
                0x2Fu32,
                0x61u32,
            ],
        )) by (compute_only);
        lemma_unknown("kyubi://settings-2/a"@);
    }
    assert(spec_is_unknown("kyubi://-/9"@)) by {
        reveal_strlit("kyubi://-/9");
        assert(spec_codes("kyubi://-/9"@) =~= spec_scheme_codes() + seq![
            0x2Du32,
            0x2Fu32,
            0x39u32,
        ]);
        assert(spec_says_unknown(spec_scheme_codes() + seq![0x2Du32, 0x2Fu32, 0x39u32]))
            by (compute_only);
        lemma_unknown("kyubi://-/9"@);
    }
}

/// KL-2, in values: under the kind `settings` a rest that is no key names nothing
/// that this version knows: one with a capital letter, with a dot that is first,
/// last or beside another, with a `-`, a second path, a value, a query, an escape,
/// another value or a word more, with a `~`, and a `/` alone.
pub proof fn lemma_kl2_no_keys_in_values()
    ensures
        spec_is_unknown("kyubi://settings/Appearance.theme"@),
        spec_is_unknown("kyubi://settings/.a"@),
        spec_is_unknown("kyubi://settings/a."@),
        spec_is_unknown("kyubi://settings/a..b"@),
        spec_is_unknown("kyubi://settings/."@),
        spec_is_unknown("kyubi://settings/a-b"@),
        spec_is_unknown("kyubi://settings/a/b"@),
        spec_is_unknown("kyubi://settings/a=1"@),
        spec_is_unknown("kyubi://settings/a?b"@),
        spec_is_unknown("kyubi://settings/a%2e"@),
        spec_is_unknown("kyubi://settings/a&b"@),
        spec_is_unknown("kyubi://settings/a+b"@),
        spec_is_unknown("kyubi://settings/~a"@),
        spec_is_unknown("kyubi://settings//"@),
{
    hide(spec_is_unknown);
    hide(spec_says_unknown);
    assert(spec_is_unknown("kyubi://settings/Appearance.theme"@)) by {
        reveal_strlit("kyubi://settings/Appearance.theme");
        assert(spec_codes("kyubi://settings/Appearance.theme"@) =~= spec_to_a_setting() + seq![
            0x41u32,
            0x70u32,
            0x70u32,
            0x65u32,
            0x61u32,
            0x72u32,
            0x61u32,
            0x6Eu32,
            0x63u32,
            0x65u32,
            0x2Eu32,
            0x74u32,
            0x68u32,
            0x65u32,
            0x6Du32,
            0x65u32,
        ]);
        assert(spec_says_unknown(
            spec_to_a_setting() + seq![
                0x41u32,
                0x70u32,
                0x70u32,
                0x65u32,
                0x61u32,
                0x72u32,
                0x61u32,
                0x6Eu32,
                0x63u32,
                0x65u32,
                0x2Eu32,
                0x74u32,
                0x68u32,
                0x65u32,
                0x6Du32,
                0x65u32,
            ],
        )) by (compute_only);
        lemma_unknown("kyubi://settings/Appearance.theme"@);
    }
    assert(spec_is_unknown("kyubi://settings/.a"@)) by {
        reveal_strlit("kyubi://settings/.a");
        assert(spec_codes("kyubi://settings/.a"@) =~= spec_to_a_setting() + seq![0x2Eu32, 0x61u32]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x2Eu32, 0x61u32])) by (compute_only);
        lemma_unknown("kyubi://settings/.a"@);
    }
    assert(spec_is_unknown("kyubi://settings/a."@)) by {
        reveal_strlit("kyubi://settings/a.");
        assert(spec_codes("kyubi://settings/a."@) =~= spec_to_a_setting() + seq![0x61u32, 0x2Eu32]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x2Eu32])) by (compute_only);
        lemma_unknown("kyubi://settings/a."@);
    }
    assert(spec_is_unknown("kyubi://settings/a..b"@)) by {
        reveal_strlit("kyubi://settings/a..b");
        assert(spec_codes("kyubi://settings/a..b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Eu32,
            0x2Eu32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x2Eu32, 0x2Eu32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a..b"@);
    }
    assert(spec_is_unknown("kyubi://settings/."@)) by {
        reveal_strlit("kyubi://settings/.");
        assert(spec_codes("kyubi://settings/."@) =~= spec_to_a_setting() + seq![0x2Eu32]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x2Eu32])) by (compute_only);
        lemma_unknown("kyubi://settings/."@);
    }
    assert(spec_is_unknown("kyubi://settings/a-b"@)) by {
        reveal_strlit("kyubi://settings/a-b");
        assert(spec_codes("kyubi://settings/a-b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Du32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x2Du32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a-b"@);
    }
    assert(spec_is_unknown("kyubi://settings/a/b"@)) by {
        reveal_strlit("kyubi://settings/a/b");
        assert(spec_codes("kyubi://settings/a/b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Fu32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x2Fu32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a/b"@);
    }
    assert(spec_is_unknown("kyubi://settings/a=1"@)) by {
        reveal_strlit("kyubi://settings/a=1");
        assert(spec_codes("kyubi://settings/a=1"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x3Du32,
            0x31u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x3Du32, 0x31u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a=1"@);
    }
    assert(spec_is_unknown("kyubi://settings/a?b"@)) by {
        reveal_strlit("kyubi://settings/a?b");
        assert(spec_codes("kyubi://settings/a?b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x3Fu32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x3Fu32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a?b"@);
    }
    assert(spec_is_unknown("kyubi://settings/a%2e"@)) by {
        reveal_strlit("kyubi://settings/a%2e");
        assert(spec_codes("kyubi://settings/a%2e"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x25u32,
            0x32u32,
            0x65u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x25u32, 0x32u32, 0x65u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a%2e"@);
    }
    assert(spec_is_unknown("kyubi://settings/a&b"@)) by {
        reveal_strlit("kyubi://settings/a&b");
        assert(spec_codes("kyubi://settings/a&b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x26u32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x26u32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a&b"@);
    }
    assert(spec_is_unknown("kyubi://settings/a+b"@)) by {
        reveal_strlit("kyubi://settings/a+b");
        assert(spec_codes("kyubi://settings/a+b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Bu32,
            0x62u32,
        ]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x61u32, 0x2Bu32, 0x62u32]))
            by (compute_only);
        lemma_unknown("kyubi://settings/a+b"@);
    }
    assert(spec_is_unknown("kyubi://settings/~a"@)) by {
        reveal_strlit("kyubi://settings/~a");
        assert(spec_codes("kyubi://settings/~a"@) =~= spec_to_a_setting() + seq![0x7Eu32, 0x61u32]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x7Eu32, 0x61u32])) by (compute_only);
        lemma_unknown("kyubi://settings/~a"@);
    }
    assert(spec_is_unknown("kyubi://settings//"@)) by {
        reveal_strlit("kyubi://settings//");
        assert(spec_codes("kyubi://settings//"@) =~= spec_to_a_setting() + seq![0x2Fu32]);
        assert(spec_says_unknown(spec_to_a_setting() + seq![0x2Fu32])) by (compute_only);
        lemma_unknown("kyubi://settings//"@);
    }
}

/// KL-1, in values: texts that are no app link, because something is missing (the
/// rest, the kind, a `/`, a letter of the scheme), because the kind has a capital
/// letter, a `_`, a `?` or a dot, or because something stands before the scheme or
/// behind the link that is no part of one: a letter, a space, a line break. Nothing
/// is trimmed.
pub proof fn lemma_kl1_no_links_in_values()
    ensures
        spec_parse(""@) is None,
        spec_parse("kyubi://"@) is None,
        spec_parse("kyubi://settings"@) is None,
        spec_parse("kyubi://settings/"@) is None,
        spec_parse("kyubi:///a"@) is None,
        spec_parse("kyubi:settings/a"@) is None,
        spec_parse("kyubi:/settings/a"@) is None,
        spec_parse("kyubi//settings/a"@) is None,
        spec_parse("kyub://settings/a"@) is None,
        spec_parse("kyubis://settings/a"@) is None,
        spec_parse("https://settings/a"@) is None,
        spec_parse("kyubi://Settings/a"@) is None,
        spec_parse("kyubi://set_tings/a"@) is None,
        spec_parse("kyubi://settings?a/b"@) is None,
        spec_parse("kyubi://settings.a/b"@) is None,
        spec_parse("xkyubi://settings/a"@) is None,
        spec_parse(" kyubi://settings/a"@) is None,
        spec_parse("kyubi://settings/a "@) is None,
        spec_parse("kyubi://settings/a\n"@) is None,
{
    hide(spec_parse);
    hide(spec_app_link);
    assert(spec_parse(""@) is None) by {
        reveal_strlit("");
        assert(spec_codes(""@) =~= Seq::<u32>::empty());
        assert(!spec_app_link(Seq::<u32>::empty())) by (compute_only);
        lemma_no_link(""@);
    }
    assert(spec_parse("kyubi://"@) is None) by {
        reveal_strlit("kyubi://");
        assert(spec_codes("kyubi://"@) =~= spec_scheme_codes());
        assert(!spec_app_link(spec_scheme_codes())) by (compute_only);
        lemma_no_link("kyubi://"@);
    }
    assert(spec_parse("kyubi://settings"@) is None) by {
        reveal_strlit("kyubi://settings");
        assert(spec_codes("kyubi://settings"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
        ]);
        assert(!spec_app_link(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://settings"@);
    }
    assert(spec_parse("kyubi://settings/"@) is None) by {
        reveal_strlit("kyubi://settings/");
        assert(spec_codes("kyubi://settings/"@) =~= spec_to_a_setting());
        assert(!spec_app_link(spec_to_a_setting())) by (compute_only);
        lemma_no_link("kyubi://settings/"@);
    }
    assert(spec_parse("kyubi:///a"@) is None) by {
        reveal_strlit("kyubi:///a");
        assert(spec_codes("kyubi:///a"@) =~= spec_scheme_codes() + seq![0x2Fu32, 0x61u32]);
        assert(!spec_app_link(spec_scheme_codes() + seq![0x2Fu32, 0x61u32])) by (compute_only);
        lemma_no_link("kyubi:///a"@);
    }
    assert(spec_parse("kyubi:settings/a"@) is None) by {
        reveal_strlit("kyubi:settings/a");
        assert(spec_codes("kyubi:settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x3Au32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32] + spec_kind_codes() + seq![
                0x61u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi:settings/a"@);
    }
    assert(spec_parse("kyubi:/settings/a"@) is None) by {
        reveal_strlit("kyubi:/settings/a");
        assert(spec_codes("kyubi:/settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x3Au32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32, 0x2Fu32] + spec_kind_codes()
                + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("kyubi:/settings/a"@);
    }
    assert(spec_parse("kyubi//settings/a"@) is None) by {
        reveal_strlit("kyubi//settings/a");
        assert(spec_codes("kyubi//settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x2Fu32, 0x2Fu32] + spec_kind_codes()
                + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("kyubi//settings/a"@);
    }
    assert(spec_parse("kyub://settings/a"@) is None) by {
        reveal_strlit("kyub://settings/a");
        assert(spec_codes("kyub://settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x3Au32, 0x2Fu32, 0x2Fu32] + spec_kind_codes()
                + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("kyub://settings/a"@);
    }
    assert(spec_parse("kyubis://settings/a"@) is None) by {
        reveal_strlit("kyubis://settings/a");
        assert(spec_codes("kyubis://settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x73u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("kyubis://settings/a"@);
    }
    assert(spec_parse("https://settings/a"@) is None) by {
        reveal_strlit("https://settings/a");
        assert(spec_codes("https://settings/a"@) =~= seq![
            0x68u32,
            0x74u32,
            0x74u32,
            0x70u32,
            0x73u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x68u32, 0x74u32, 0x74u32, 0x70u32, 0x73u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("https://settings/a"@);
    }
    assert(spec_parse("kyubi://Settings/a"@) is None) by {
        reveal_strlit("kyubi://Settings/a");
        assert(spec_codes("kyubi://Settings/a"@) =~= spec_scheme_codes() + seq![
            0x53u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_app_link(
            spec_scheme_codes() + seq![
                0x53u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Fu32,
                0x61u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://Settings/a"@);
    }
    assert(spec_parse("kyubi://set_tings/a"@) is None) by {
        reveal_strlit("kyubi://set_tings/a");
        assert(spec_codes("kyubi://set_tings/a"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x5Fu32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(!spec_app_link(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x5Fu32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Fu32,
                0x61u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://set_tings/a"@);
    }
    assert(spec_parse("kyubi://settings?a/b"@) is None) by {
        reveal_strlit("kyubi://settings?a/b");
        assert(spec_codes("kyubi://settings?a/b"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x3Fu32,
            0x61u32,
            0x2Fu32,
            0x62u32,
        ]);
        assert(!spec_app_link(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x3Fu32,
                0x61u32,
                0x2Fu32,
                0x62u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://settings?a/b"@);
    }
    assert(spec_parse("kyubi://settings.a/b"@) is None) by {
        reveal_strlit("kyubi://settings.a/b");
        assert(spec_codes("kyubi://settings.a/b"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Eu32,
            0x61u32,
            0x2Fu32,
            0x62u32,
        ]);
        assert(!spec_app_link(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Eu32,
                0x61u32,
                0x2Fu32,
                0x62u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://settings.a/b"@);
    }
    assert(spec_parse("xkyubi://settings/a"@) is None) by {
        reveal_strlit("xkyubi://settings/a");
        assert(spec_codes("xkyubi://settings/a"@) =~= seq![0x78u32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(!spec_app_link(seq![0x78u32] + spec_to_a_setting() + seq![0x61u32]))
            by (compute_only);
        lemma_no_link("xkyubi://settings/a"@);
    }
    assert(spec_parse(" kyubi://settings/a"@) is None) by {
        reveal_strlit(" kyubi://settings/a");
        assert(spec_codes(" kyubi://settings/a"@) =~= seq![0x20u32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(!spec_app_link(seq![0x20u32] + spec_to_a_setting() + seq![0x61u32]))
            by (compute_only);
        lemma_no_link(" kyubi://settings/a"@);
    }
    assert(spec_parse("kyubi://settings/a "@) is None) by {
        reveal_strlit("kyubi://settings/a ");
        assert(spec_codes("kyubi://settings/a "@) =~= spec_to_a_setting() + seq![0x61u32, 0x20u32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x20u32])) by (compute_only);
        lemma_no_link("kyubi://settings/a "@);
    }
    assert(spec_parse("kyubi://settings/a\n"@) is None) by {
        reveal_strlit("kyubi://settings/a\n");
        assert(spec_codes("kyubi://settings/a\n"@) =~= spec_to_a_setting() + seq![0x61u32, 0xAu32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0xAu32])) by (compute_only);
        lemma_no_link("kyubi://settings/a\n"@);
    }
}

/// KL-1, in values: characters that no app link holds, in its rest: `#`, `:`, `@`,
/// `!`, `*`, a comma, a bracket, a quotation mark, the backslash, a letter beyond
/// ASCII and U+202E, which would turn the text around; and two that look like the
/// `k` of the scheme or fold to it, U+043A and U+212A.
pub proof fn lemma_kl1_no_link_holds_these()
    ensures
        spec_parse("kyubi://settings/a#b"@) is None,
        spec_parse("kyubi://settings/a:b"@) is None,
        spec_parse("kyubi://settings/@a:example.org"@) is None,
        spec_parse("kyubi://settings/!a"@) is None,
        spec_parse("kyubi://settings/a*"@) is None,
        spec_parse("kyubi://settings/a,b"@) is None,
        spec_parse("kyubi://settings/a)"@) is None,
        spec_parse("kyubi://settings/a\""@) is None,
        spec_parse("kyubi://settings/a\\b"@) is None,
        spec_parse("kyubi://settings/\u{e4}"@) is None,
        spec_parse("kyubi://settings/a\u{202e}b"@) is None,
        spec_parse("\u{43a}yubi://settings/a"@) is None,
        spec_parse("\u{212a}yubi://settings/a"@) is None,
{
    hide(spec_parse);
    hide(spec_app_link);
    assert(spec_parse("kyubi://settings/a#b"@) is None) by {
        reveal_strlit("kyubi://settings/a#b");
        assert(spec_codes("kyubi://settings/a#b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x23u32,
            0x62u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x23u32, 0x62u32]))
            by (compute_only);
        lemma_no_link("kyubi://settings/a#b"@);
    }
    assert(spec_parse("kyubi://settings/a:b"@) is None) by {
        reveal_strlit("kyubi://settings/a:b");
        assert(spec_codes("kyubi://settings/a:b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x3Au32,
            0x62u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x3Au32, 0x62u32]))
            by (compute_only);
        lemma_no_link("kyubi://settings/a:b"@);
    }
    assert(spec_parse("kyubi://settings/@a:example.org"@) is None) by {
        reveal_strlit("kyubi://settings/@a:example.org");
        assert(spec_codes("kyubi://settings/@a:example.org"@) =~= spec_to_a_setting() + seq![
            0x40u32,
            0x61u32,
            0x3Au32,
            0x65u32,
            0x78u32,
            0x61u32,
            0x6Du32,
            0x70u32,
            0x6Cu32,
            0x65u32,
            0x2Eu32,
            0x6Fu32,
            0x72u32,
            0x67u32,
        ]);
        assert(!spec_app_link(
            spec_to_a_setting() + seq![
                0x40u32,
                0x61u32,
                0x3Au32,
                0x65u32,
                0x78u32,
                0x61u32,
                0x6Du32,
                0x70u32,
                0x6Cu32,
                0x65u32,
                0x2Eu32,
                0x6Fu32,
                0x72u32,
                0x67u32,
            ],
        )) by (compute_only);
        lemma_no_link("kyubi://settings/@a:example.org"@);
    }
    assert(spec_parse("kyubi://settings/!a"@) is None) by {
        reveal_strlit("kyubi://settings/!a");
        assert(spec_codes("kyubi://settings/!a"@) =~= spec_to_a_setting() + seq![0x21u32, 0x61u32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x21u32, 0x61u32])) by (compute_only);
        lemma_no_link("kyubi://settings/!a"@);
    }
    assert(spec_parse("kyubi://settings/a*"@) is None) by {
        reveal_strlit("kyubi://settings/a*");
        assert(spec_codes("kyubi://settings/a*"@) =~= spec_to_a_setting() + seq![0x61u32, 0x2Au32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x2Au32])) by (compute_only);
        lemma_no_link("kyubi://settings/a*"@);
    }
    assert(spec_parse("kyubi://settings/a,b"@) is None) by {
        reveal_strlit("kyubi://settings/a,b");
        assert(spec_codes("kyubi://settings/a,b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Cu32,
            0x62u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x2Cu32, 0x62u32]))
            by (compute_only);
        lemma_no_link("kyubi://settings/a,b"@);
    }
    assert(spec_parse("kyubi://settings/a)"@) is None) by {
        reveal_strlit("kyubi://settings/a)");
        assert(spec_codes("kyubi://settings/a)"@) =~= spec_to_a_setting() + seq![0x61u32, 0x29u32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x29u32])) by (compute_only);
        lemma_no_link("kyubi://settings/a)"@);
    }
    assert(spec_parse("kyubi://settings/a\""@) is None) by {
        reveal_strlit("kyubi://settings/a\"");
        assert(spec_codes("kyubi://settings/a\""@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x22u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x22u32])) by (compute_only);
        lemma_no_link("kyubi://settings/a\""@);
    }
    assert(spec_parse("kyubi://settings/a\\b"@) is None) by {
        reveal_strlit("kyubi://settings/a\\b");
        assert(spec_codes("kyubi://settings/a\\b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x5Cu32,
            0x62u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x5Cu32, 0x62u32]))
            by (compute_only);
        lemma_no_link("kyubi://settings/a\\b"@);
    }
    assert(spec_parse("kyubi://settings/\u{e4}"@) is None) by {
        reveal_strlit("kyubi://settings/\u{e4}");
        assert(spec_codes("kyubi://settings/\u{e4}"@) =~= spec_to_a_setting() + seq![0xE4u32]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0xE4u32])) by (compute_only);
        lemma_no_link("kyubi://settings/\u{e4}"@);
    }
    assert(spec_parse("kyubi://settings/a\u{202e}b"@) is None) by {
        reveal_strlit("kyubi://settings/a\u{202e}b");
        assert(spec_codes("kyubi://settings/a\u{202e}b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x202Eu32,
            0x62u32,
        ]);
        assert(!spec_app_link(spec_to_a_setting() + seq![0x61u32, 0x202Eu32, 0x62u32]))
            by (compute_only);
        lemma_no_link("kyubi://settings/a\u{202e}b"@);
    }
    assert(spec_parse("\u{43a}yubi://settings/a"@) is None) by {
        reveal_strlit("\u{43a}yubi://settings/a");
        assert(spec_codes("\u{43a}yubi://settings/a"@) =~= seq![
            0x43Au32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x43Au32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("\u{43a}yubi://settings/a"@);
    }
    assert(spec_parse("\u{212a}yubi://settings/a"@) is None) by {
        reveal_strlit("\u{212a}yubi://settings/a");
        assert(spec_codes("\u{212a}yubi://settings/a"@) =~= seq![
            0x212Au32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(!spec_app_link(
            seq![0x212Au32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        )) by (compute_only);
        lemma_no_link("\u{212a}yubi://settings/a"@);
    }
}

/// KL-6, in values: the full stop, the question mark and the dots that end a
/// sentence stay outside, one inside a link belongs to it; brackets, quotation marks,
/// a comma, a colon and Japanese text end one, and Japanese text may stand right
/// before it; a `_` before it does not hide it, and one after it belongs to it, as do
/// a `-`, a `~` and a `/`; and an app link of another kind is found too.
pub proof fn lemma_kl6_links_in_values()
    ensures
        spec_links_alone(spec_codes("see kyubi://settings/a.b."@)) == seq![(4int, 24int)],
        spec_links_alone(spec_codes("kyubi://settings/a?"@)) == seq![(0int, 18int)],
        spec_links_alone(spec_codes("kyubi://settings/a.?.."@)) == seq![(0int, 18int)],
        spec_links_alone(spec_codes("kyubi://settings/a.?b."@)) == seq![(0int, 21int)],
        spec_links_alone(spec_codes("(KYUBI://settings/a)"@)) == seq![(1int, 19int)],
        spec_links_alone(spec_codes("\"kyubi://settings/a\""@)) == seq![(1int, 19int)],
        spec_links_alone(spec_codes("kyubi://settings/a, kyubi://settings/b"@)) == seq![
            (0int, 18int),
            (20int, 38int),
        ],
        spec_links_alone(spec_codes("kyubi://settings/a: b"@)) == seq![(0int, 18int)],
        spec_links_alone(spec_codes("\u{8a2d}\u{5b9a}\u{306f}kyubi://settings/a\u{3002}"@)) == seq![
            (3int, 21int),
        ],
        spec_links_alone(spec_codes("_kyubi://settings/a_"@)) == seq![(1int, 20int)],
        spec_links_alone(spec_codes("kyubi://settings/a-~/"@)) == seq![(0int, 21int)],
        spec_links_alone(spec_codes("kyubi://panel/x"@)) == seq![(0int, 15int)],
{
    hide(spec_links_alone);
    assert(spec_links_alone(spec_codes("see kyubi://settings/a.b."@)) == seq![(4int, 24int)]) by {
        reveal_strlit("see kyubi://settings/a.b.");
        assert(spec_codes("see kyubi://settings/a.b."@) =~= seq![0x73u32, 0x65u32, 0x65u32, 0x20u32]
            + spec_to_a_setting() + seq![0x61u32, 0x2Eu32, 0x62u32, 0x2Eu32]);
        assert(spec_links_alone(
            seq![0x73u32, 0x65u32, 0x65u32, 0x20u32] + spec_to_a_setting() + seq![
                0x61u32,
                0x2Eu32,
                0x62u32,
                0x2Eu32,
            ],
        ) == seq![(4int, 24int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a?"@)) == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/a?");
        assert(spec_codes("kyubi://settings/a?"@) =~= spec_to_a_setting() + seq![0x61u32, 0x3Fu32]);
        assert(spec_links_alone(spec_to_a_setting() + seq![0x61u32, 0x3Fu32]) == seq![
            (0int, 18int),
        ]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a.?.."@)) == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/a.?..");
        assert(spec_codes("kyubi://settings/a.?.."@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Eu32,
            0x3Fu32,
            0x2Eu32,
            0x2Eu32,
        ]);
        assert(spec_links_alone(
            spec_to_a_setting() + seq![0x61u32, 0x2Eu32, 0x3Fu32, 0x2Eu32, 0x2Eu32],
        ) == seq![(0int, 18int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a.?b."@)) == seq![(0int, 21int)]) by {
        reveal_strlit("kyubi://settings/a.?b.");
        assert(spec_codes("kyubi://settings/a.?b."@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Eu32,
            0x3Fu32,
            0x62u32,
            0x2Eu32,
        ]);
        assert(spec_links_alone(
            spec_to_a_setting() + seq![0x61u32, 0x2Eu32, 0x3Fu32, 0x62u32, 0x2Eu32],
        ) == seq![(0int, 21int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("(KYUBI://settings/a)"@)) == seq![(1int, 19int)]) by {
        reveal_strlit("(KYUBI://settings/a)");
        assert(spec_codes("(KYUBI://settings/a)"@) =~= seq![0x28u32] + spec_scheme_in_capitals()
            + spec_kind_codes() + seq![0x61u32, 0x29u32]);
        assert(spec_links_alone(
            seq![0x28u32] + spec_scheme_in_capitals() + spec_kind_codes() + seq![0x61u32, 0x29u32],
        ) == seq![(1int, 19int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("\"kyubi://settings/a\""@)) == seq![(1int, 19int)]) by {
        reveal_strlit("\"kyubi://settings/a\"");
        assert(spec_codes("\"kyubi://settings/a\""@) =~= seq![0x22u32] + spec_to_a_setting() + seq![
            0x61u32,
            0x22u32,
        ]);
        assert(spec_links_alone(seq![0x22u32] + spec_to_a_setting() + seq![0x61u32, 0x22u32])
            == seq![(1int, 19int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a, kyubi://settings/b"@)) == seq![
        (0int, 18int),
        (20int, 38int),
    ]) by {
        reveal_strlit("kyubi://settings/a, kyubi://settings/b");
        assert(spec_codes("kyubi://settings/a, kyubi://settings/b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Cu32,
            0x20u32,
        ] + spec_to_a_setting() + seq![0x62u32]);
        assert(spec_links_alone(
            spec_to_a_setting() + seq![0x61u32, 0x2Cu32, 0x20u32] + spec_to_a_setting() + seq![
                0x62u32,
            ],
        ) == seq![(0int, 18int), (20int, 38int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a: b"@)) == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/a: b");
        assert(spec_codes("kyubi://settings/a: b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x3Au32,
            0x20u32,
            0x62u32,
        ]);
        assert(spec_links_alone(spec_to_a_setting() + seq![0x61u32, 0x3Au32, 0x20u32, 0x62u32])
            == seq![(0int, 18int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("\u{8a2d}\u{5b9a}\u{306f}kyubi://settings/a\u{3002}"@))
        == seq![(3int, 21int)]) by {
        reveal_strlit("\u{8a2d}\u{5b9a}\u{306f}kyubi://settings/a\u{3002}");
        assert(spec_codes("\u{8a2d}\u{5b9a}\u{306f}kyubi://settings/a\u{3002}"@) =~= seq![
            0x8A2Du32,
            0x5B9Au32,
            0x306Fu32,
        ] + spec_to_a_setting() + seq![0x61u32, 0x3002u32]);
        assert(spec_links_alone(
            seq![0x8A2Du32, 0x5B9Au32, 0x306Fu32] + spec_to_a_setting() + seq![0x61u32, 0x3002u32],
        ) == seq![(3int, 21int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("_kyubi://settings/a_"@)) == seq![(1int, 20int)]) by {
        reveal_strlit("_kyubi://settings/a_");
        assert(spec_codes("_kyubi://settings/a_"@) =~= seq![0x5Fu32] + spec_to_a_setting() + seq![
            0x61u32,
            0x5Fu32,
        ]);
        assert(spec_links_alone(seq![0x5Fu32] + spec_to_a_setting() + seq![0x61u32, 0x5Fu32])
            == seq![(1int, 20int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a-~/"@)) == seq![(0int, 21int)]) by {
        reveal_strlit("kyubi://settings/a-~/");
        assert(spec_codes("kyubi://settings/a-~/"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Du32,
            0x7Eu32,
            0x2Fu32,
        ]);
        assert(spec_links_alone(spec_to_a_setting() + seq![0x61u32, 0x2Du32, 0x7Eu32, 0x2Fu32])
            == seq![(0int, 21int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://panel/x"@)) == seq![(0int, 15int)]) by {
        reveal_strlit("kyubi://panel/x");
        assert(spec_codes("kyubi://panel/x"@) =~= spec_scheme_codes() + seq![
            0x70u32,
            0x61u32,
            0x6Eu32,
            0x65u32,
            0x6Cu32,
            0x2Fu32,
            0x78u32,
        ]);
        assert(spec_links_alone(
            spec_scheme_codes() + seq![
                0x70u32,
                0x61u32,
                0x6Eu32,
                0x65u32,
                0x6Cu32,
                0x2Fu32,
                0x78u32,
            ],
        ) == seq![(0int, 15int)]) by (compute_only);
    }
}

/// KL-6, in values: no link where a letter or a digit stands right before the scheme,
/// where the stretch is no app link by itself, also only because its rest went back
/// to the sentence, and where the scheme is not whole.
pub proof fn lemma_kl6_no_links_in_values()
    ensures
        spec_links_alone(spec_codes("xkyubi://settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("9kyubi://settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("Zkyubi://settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://settings"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://settings, a"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://settings/"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://settings/."@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://settings/?.."@)).len() == 0,
        spec_links_alone(spec_codes("kyubi://Settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi:settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi ://settings/a"@)).len() == 0,
        spec_links_alone(spec_codes("kyubi:///a"@)).len() == 0,
        spec_links_alone(spec_codes(""@)).len() == 0,
{
    hide(spec_links_alone);
    assert(spec_links_alone(spec_codes("xkyubi://settings/a"@)).len() == 0) by {
        reveal_strlit("xkyubi://settings/a");
        assert(spec_codes("xkyubi://settings/a"@) =~= seq![0x78u32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(spec_links_alone(seq![0x78u32] + spec_to_a_setting() + seq![0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_links_alone(spec_codes("9kyubi://settings/a"@)).len() == 0) by {
        reveal_strlit("9kyubi://settings/a");
        assert(spec_codes("9kyubi://settings/a"@) =~= seq![0x39u32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(spec_links_alone(seq![0x39u32] + spec_to_a_setting() + seq![0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_links_alone(spec_codes("Zkyubi://settings/a"@)).len() == 0) by {
        reveal_strlit("Zkyubi://settings/a");
        assert(spec_codes("Zkyubi://settings/a"@) =~= seq![0x5Au32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(spec_links_alone(seq![0x5Au32] + spec_to_a_setting() + seq![0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://"@)).len() == 0) by {
        reveal_strlit("kyubi://");
        assert(spec_codes("kyubi://"@) =~= spec_scheme_codes());
        assert(spec_links_alone(spec_scheme_codes()).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings"@)).len() == 0) by {
        reveal_strlit("kyubi://settings");
        assert(spec_codes("kyubi://settings"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
        ]);
        assert(spec_links_alone(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings, a"@)).len() == 0) by {
        reveal_strlit("kyubi://settings, a");
        assert(spec_codes("kyubi://settings, a"@) =~= spec_scheme_codes() + seq![
            0x73u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Cu32,
            0x20u32,
            0x61u32,
        ]);
        assert(spec_links_alone(
            spec_scheme_codes() + seq![
                0x73u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Cu32,
                0x20u32,
                0x61u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/"@)).len() == 0) by {
        reveal_strlit("kyubi://settings/");
        assert(spec_codes("kyubi://settings/"@) =~= spec_to_a_setting());
        assert(spec_links_alone(spec_to_a_setting()).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/."@)).len() == 0) by {
        reveal_strlit("kyubi://settings/.");
        assert(spec_codes("kyubi://settings/."@) =~= spec_to_a_setting() + seq![0x2Eu32]);
        assert(spec_links_alone(spec_to_a_setting() + seq![0x2Eu32]).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/?.."@)).len() == 0) by {
        reveal_strlit("kyubi://settings/?..");
        assert(spec_codes("kyubi://settings/?.."@) =~= spec_to_a_setting() + seq![
            0x3Fu32,
            0x2Eu32,
            0x2Eu32,
        ]);
        assert(spec_links_alone(spec_to_a_setting() + seq![0x3Fu32, 0x2Eu32, 0x2Eu32]).len() == 0)
            by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://Settings/a"@)).len() == 0) by {
        reveal_strlit("kyubi://Settings/a");
        assert(spec_codes("kyubi://Settings/a"@) =~= spec_scheme_codes() + seq![
            0x53u32,
            0x65u32,
            0x74u32,
            0x74u32,
            0x69u32,
            0x6Eu32,
            0x67u32,
            0x73u32,
            0x2Fu32,
            0x61u32,
        ]);
        assert(spec_links_alone(
            spec_scheme_codes() + seq![
                0x53u32,
                0x65u32,
                0x74u32,
                0x74u32,
                0x69u32,
                0x6Eu32,
                0x67u32,
                0x73u32,
                0x2Fu32,
                0x61u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi:settings/a"@)).len() == 0) by {
        reveal_strlit("kyubi:settings/a");
        assert(spec_codes("kyubi:settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x3Au32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(spec_links_alone(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x3Au32] + spec_kind_codes() + seq![
                0x61u32,
            ],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi ://settings/a"@)).len() == 0) by {
        reveal_strlit("kyubi ://settings/a");
        assert(spec_codes("kyubi ://settings/a"@) =~= seq![
            0x6Bu32,
            0x79u32,
            0x75u32,
            0x62u32,
            0x69u32,
            0x20u32,
            0x3Au32,
            0x2Fu32,
            0x2Fu32,
        ] + spec_kind_codes() + seq![0x61u32]);
        assert(spec_links_alone(
            seq![0x6Bu32, 0x79u32, 0x75u32, 0x62u32, 0x69u32, 0x20u32, 0x3Au32, 0x2Fu32, 0x2Fu32]
                + spec_kind_codes() + seq![0x61u32],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi:///a"@)).len() == 0) by {
        reveal_strlit("kyubi:///a");
        assert(spec_codes("kyubi:///a"@) =~= spec_scheme_codes() + seq![0x2Fu32, 0x61u32]);
        assert(spec_links_alone(spec_scheme_codes() + seq![0x2Fu32, 0x61u32]).len() == 0)
            by (compute_only);
    }
    assert(spec_links_alone(spec_codes(""@)).len() == 0) by {
        reveal_strlit("");
        assert(spec_codes(""@) =~= Seq::<u32>::empty());
        assert(spec_links_alone(Seq::<u32>::empty()).len() == 0) by (compute_only);
    }
}

/// KL-5, in values: links beside web addresses, inside them and across them.
///
/// - One inside a web address is found only when the address is not taken.
/// - One ends before the address that starts in it, and gives back the full stop that
///   stands there.
/// - Of stretches no address could be: one in the scheme or over the whole rest leaves
///   no link; one that cuts the rest short leaves what stands before it; one right
///   before a link takes nothing from it, but a letter there still hides it; and one
///   that ends before it starts, or where it starts, or beyond the text, takes
///   nothing.
pub proof fn lemma_kl5_beside_addresses_in_values()
    ensures
        spec_links(
            spec_codes("https://example.org/kyubi://settings/a"@),
            seq![Address { from: 0, to: 38 }],
        ).len() == 0,
        spec_links_alone(spec_codes("https://example.org/kyubi://settings/a"@)) == seq![
            (20int, 38int),
        ],
        spec_links(
            spec_codes("kyubi://settings/a/https://example.org"@),
            seq![Address { from: 19, to: 38 }],
        ) == seq![(0int, 19int)],
        spec_links(
            spec_codes("kyubi://settings/a.https://example.org"@),
            seq![Address { from: 19, to: 38 }],
        ) == seq![(0int, 18int)],
        spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 3, to: 4 }]).len() == 0,
        spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 7, to: 8 }]).len() == 0,
        spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 8, to: 18 }]).len() == 0,
        spec_links(spec_codes("kyubi://settings/abc"@), seq![Address { from: 18, to: 19 }]) == seq![
            (0int, 18int),
        ],
        spec_links(spec_codes(",kyubi://settings/a"@), seq![Address { from: 0, to: 1 }]) == seq![
            (1int, 19int),
        ],
        spec_links(spec_codes("xkyubi://settings/a"@), seq![Address { from: 0, to: 1 }]).len() == 0,
        spec_links(
            spec_codes("kyubi://settings/a"@),
            seq![
                Address { from: 5, to: 5 },
                Address { from: 9, to: 2 },
                Address { from: 18, to: 40 },
            ],
        ) == seq![(0int, 18int)],
{
    hide(spec_links);
    hide(spec_links_alone);
    assert(spec_links(
        spec_codes("https://example.org/kyubi://settings/a"@),
        seq![Address { from: 0, to: 38 }],
    ).len() == 0) by {
        reveal_strlit("https://example.org/kyubi://settings/a");
        assert(spec_codes("https://example.org/kyubi://settings/a"@) =~= spec_site() + seq![0x2Fu32]
            + spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links(
            spec_site() + seq![0x2Fu32] + spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 0, to: 38 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("https://example.org/kyubi://settings/a"@)) == seq![
        (20int, 38int),
    ]) by {
        reveal_strlit("https://example.org/kyubi://settings/a");
        assert(spec_codes("https://example.org/kyubi://settings/a"@) =~= spec_site() + seq![0x2Fu32]
            + spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links_alone(spec_site() + seq![0x2Fu32] + spec_to_a_setting() + seq![0x61u32])
            == seq![(20int, 38int)]) by (compute_only);
    }
    assert(spec_links(
        spec_codes("kyubi://settings/a/https://example.org"@),
        seq![Address { from: 19, to: 38 }],
    ) == seq![(0int, 19int)]) by {
        reveal_strlit("kyubi://settings/a/https://example.org");
        assert(spec_codes("kyubi://settings/a/https://example.org"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Fu32,
        ] + spec_site());
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32, 0x2Fu32] + spec_site(),
            seq![Address { from: 19, to: 38 }],
        ) == seq![(0int, 19int)]) by (compute_only);
    }
    assert(spec_links(
        spec_codes("kyubi://settings/a.https://example.org"@),
        seq![Address { from: 19, to: 38 }],
    ) == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/a.https://example.org");
        assert(spec_codes("kyubi://settings/a.https://example.org"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x2Eu32,
        ] + spec_site());
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32, 0x2Eu32] + spec_site(),
            seq![Address { from: 19, to: 38 }],
        ) == seq![(0int, 18int)]) by (compute_only);
    }
    assert(spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 3, to: 4 }]).len()
        == 0) by {
        reveal_strlit("kyubi://settings/a");
        assert(spec_codes("kyubi://settings/a"@) =~= spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 3, to: 4 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 7, to: 8 }]).len()
        == 0) by {
        reveal_strlit("kyubi://settings/a");
        assert(spec_codes("kyubi://settings/a"@) =~= spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 7, to: 8 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links(spec_codes("kyubi://settings/a"@), seq![Address { from: 8, to: 18 }]).len()
        == 0) by {
        reveal_strlit("kyubi://settings/a");
        assert(spec_codes("kyubi://settings/a"@) =~= spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 8, to: 18 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links(spec_codes("kyubi://settings/abc"@), seq![Address { from: 18, to: 19 }])
        == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/abc");
        assert(spec_codes("kyubi://settings/abc"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0x62u32,
            0x63u32,
        ]);
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32, 0x62u32, 0x63u32],
            seq![Address { from: 18, to: 19 }],
        ) == seq![(0int, 18int)]) by (compute_only);
    }
    assert(spec_links(spec_codes(",kyubi://settings/a"@), seq![Address { from: 0, to: 1 }]) == seq![
        (1int, 19int),
    ]) by {
        reveal_strlit(",kyubi://settings/a");
        assert(spec_codes(",kyubi://settings/a"@) =~= seq![0x2Cu32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(spec_links(
            seq![0x2Cu32] + spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 0, to: 1 }],
        ) == seq![(1int, 19int)]) by (compute_only);
    }
    assert(spec_links(spec_codes("xkyubi://settings/a"@), seq![Address { from: 0, to: 1 }]).len()
        == 0) by {
        reveal_strlit("xkyubi://settings/a");
        assert(spec_codes("xkyubi://settings/a"@) =~= seq![0x78u32] + spec_to_a_setting() + seq![
            0x61u32,
        ]);
        assert(spec_links(
            seq![0x78u32] + spec_to_a_setting() + seq![0x61u32],
            seq![Address { from: 0, to: 1 }],
        ).len() == 0) by (compute_only);
    }
    assert(spec_links(
        spec_codes("kyubi://settings/a"@),
        seq![Address { from: 5, to: 5 }, Address { from: 9, to: 2 }, Address { from: 18, to: 40 }],
    ) == seq![(0int, 18int)]) by {
        reveal_strlit("kyubi://settings/a");
        assert(spec_codes("kyubi://settings/a"@) =~= spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links(
            spec_to_a_setting() + seq![0x61u32],
            seq![
                Address { from: 5, to: 5 },
                Address { from: 9, to: 2 },
                Address { from: 18, to: 40 },
            ],
        ) == seq![(0int, 18int)]) by (compute_only);
    }
}

/// KL-7, in values: the scheme that stands inside a link is none of its own, and the
/// text goes on after the link; where the first stretch is no app link, the second
/// is found inside it; and two links stand on two lines.
pub proof fn lemma_kl7_the_scan_in_values()
    ensures
        spec_links_alone(spec_codes("kyubi://settings/kyubi://settings/a"@)) == seq![(0int, 22int)],
        spec_links_alone(spec_codes("kyubi://kyubi://settings/a"@)) == seq![(8int, 26int)],
        spec_links_alone(spec_codes("kyubi:///kyubi://settings/a"@)) == seq![(9int, 27int)],
        spec_links_alone(spec_codes("kyubi://settings/a\nkyubi://settings/b"@)) == seq![
            (0int, 18int),
            (19int, 37int),
        ],
{
    hide(spec_links_alone);
    assert(spec_links_alone(spec_codes("kyubi://settings/kyubi://settings/a"@)) == seq![
        (0int, 22int),
    ]) by {
        reveal_strlit("kyubi://settings/kyubi://settings/a");
        assert(spec_codes("kyubi://settings/kyubi://settings/a"@) =~= spec_to_a_setting()
            + spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links_alone(spec_to_a_setting() + spec_to_a_setting() + seq![0x61u32]) == seq![
            (0int, 22int),
        ]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://kyubi://settings/a"@)) == seq![(8int, 26int)]) by {
        reveal_strlit("kyubi://kyubi://settings/a");
        assert(spec_codes("kyubi://kyubi://settings/a"@) =~= spec_scheme_codes()
            + spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links_alone(spec_scheme_codes() + spec_to_a_setting() + seq![0x61u32]) == seq![
            (8int, 26int),
        ]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi:///kyubi://settings/a"@)) == seq![(9int, 27int)]) by {
        reveal_strlit("kyubi:///kyubi://settings/a");
        assert(spec_codes("kyubi:///kyubi://settings/a"@) =~= spec_scheme_codes() + seq![0x2Fu32]
            + spec_to_a_setting() + seq![0x61u32]);
        assert(spec_links_alone(
            spec_scheme_codes() + seq![0x2Fu32] + spec_to_a_setting() + seq![0x61u32],
        ) == seq![(9int, 27int)]) by (compute_only);
    }
    assert(spec_links_alone(spec_codes("kyubi://settings/a\nkyubi://settings/b"@)) == seq![
        (0int, 18int),
        (19int, 37int),
    ]) by {
        reveal_strlit("kyubi://settings/a\nkyubi://settings/b");
        assert(spec_codes("kyubi://settings/a\nkyubi://settings/b"@) =~= spec_to_a_setting() + seq![
            0x61u32,
            0xAu32,
        ] + spec_to_a_setting() + seq![0x62u32]);
        assert(spec_links_alone(
            spec_to_a_setting() + seq![0x61u32, 0xAu32] + spec_to_a_setting() + seq![0x62u32],
        ) == seq![(0int, 18int), (19int, 37int)]) by (compute_only);
    }
}

// The guard of a settings editor that a link opened (KL-9 to KL-12, D710). The
// rule is written by the input, in `spec_guarded`; the clauses of [`guarded`] say
// it by the answer, and the lemmas over a run of inputs say what it is for.
/// KL-9, KL-10. The guard of a settings editor whose setting a link opened. Times
/// are milliseconds of one monotonic clock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinkGuard {
    /// When the link opened the setting, or the last press or click that did
    /// nothing since.
    pub since: u64,
    /// Whether a key has done nothing since the link opened the setting, and the
    /// editor has said why.
    pub warned: bool,
}

/// KL-9. What somebody does in a settings editor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkInput {
    /// Choosing a row, a section, a tab or a search. It changes no setting.
    Choose,
    /// A click on a control that changes a value.
    Click,
    /// A key, or a named action, that would change, reset or edit the setting.
    Key,
}

/// KL-9, KL-10. What becomes of an input and of the guard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GuardAnswer {
    /// Whether the input does what it does without a guard. Where not, it does
    /// nothing, and the editor says that a link opened the setting.
    pub acts: bool,
    /// The guard from here on.
    pub guard: Option<LinkGuard>,
}

/// KL-9. Whether a second or more has passed since `since`. Where the clock reads
/// earlier, no time has.
pub closed spec fn spec_second_over(since: u64, now: u64) -> bool {
    now - since >= 1000
}

/// KL-10. The guard of a setting that a link opened at `now`.
pub closed spec fn spec_opened(now: u64) -> LinkGuard {
    LinkGuard { since: now, warned: false }
}

/// KL-9, KL-10. What becomes of an input and of the guard, by D710's cases: a key,
/// a click, a choice.
pub closed spec fn spec_guarded(
    guard: Option<LinkGuard>,
    input: LinkInput,
    now: u64,
) -> GuardAnswer {
    match guard {
        None => GuardAnswer { acts: true, guard: None },
        Some(held) => {
            let over = spec_second_over(held.since, now);
            match input {
                LinkInput::Key => if held.warned && over {
                    GuardAnswer { acts: true, guard: None }
                } else {
                    GuardAnswer { acts: false, guard: Some(LinkGuard { since: now, warned: true }) }
                },
                LinkInput::Click => if over {
                    GuardAnswer { acts: true, guard: None }
                } else {
                    GuardAnswer {
                        acts: false,
                        guard: Some(LinkGuard { since: now, warned: held.warned }),
                    }
                },
                LinkInput::Choose => GuardAnswer {
                    acts: true,
                    guard: if over {
                        None
                    } else {
                        guard
                    },
                },
            }
        },
    }
}

/// KL-11. The guard after a run of inputs, each with its time, the first one
/// first.
pub closed spec fn spec_guard_after(
    guard: Option<LinkGuard>,
    inputs: Seq<(LinkInput, u64)>,
) -> Option<LinkGuard>
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        guard
    } else {
        spec_guarded(
            spec_guard_after(guard, inputs.drop_last()),
            inputs.last().0,
            inputs.last().1,
        ).guard
    }
}

/// KL-11. Whether the input at place `k` of a run acts.
pub closed spec fn spec_acts_in(
    guard: Option<LinkGuard>,
    inputs: Seq<(LinkInput, u64)>,
    k: int,
) -> bool {
    spec_guarded(spec_guard_after(guard, inputs.take(k)), inputs[k].0, inputs[k].1).acts
}

impl LinkGuard {
    /// KL-10. The guard of a setting that a link opens at `now`, whatever guard the
    /// editor had before.
    pub fn opened(now: u64) -> (guard: LinkGuard)
        ensures
            guard == spec_opened(now),
            // KL-10, a second time.
            guard.since == now && !guard.warned,
    {
        LinkGuard { since: now, warned: false }
    }
}

/// KL-9, KL-10, KL-12. Whether an input acts in a settings editor, and the
/// editor's guard after it. Without a guard everything acts.
pub fn guarded(guard: Option<LinkGuard>, input: LinkInput, now: u64) -> (answer: GuardAnswer)
    ensures
        answer == spec_guarded(guard, input, now),
        // What follows is said by the answer, and names none of the functions the
        // rule is written with.
        // KL-9. An input does nothing exactly when there is a guard, the input is a
        // click or a key, and it comes less than a second after the opening or the
        // last one that did nothing, or is a key and none has done nothing before.
        !answer.acts <==> (guard matches Some(held) && !(input is Choose) && (now < held.since
            + 1000 || (input is Key && !held.warned))),
        // KL-10. One that does nothing starts the second again, and a key is
        // remembered.
        !answer.acts ==> answer.guard == Some(
            LinkGuard { since: now, warned: input is Key || guard->Some_0.warned },
        ),
        // KL-10. One that acts leaves no guard, but for a choice within the second,
        // which leaves it as it was.
        answer.acts ==> answer.guard == if guard is Some && input is Choose && now
            < guard->Some_0.since + 1000 {
            guard
        } else {
            None
        },
{
    let Some(held) = guard else {
        return GuardAnswer { acts: true, guard: None };
    };
    // A clock that goes back has let no time pass.
    let over = now >= held.since && now - held.since >= 1000;
    match input {
        LinkInput::Choose => GuardAnswer {
            acts: true,
            guard: if over {
                None
            } else {
                guard
            },
        },
        LinkInput::Click if over => GuardAnswer { acts: true, guard: None },
        LinkInput::Key if over && held.warned => GuardAnswer { acts: true, guard: None },
        LinkInput::Click => GuardAnswer {
            acts: false,
            guard: Some(LinkGuard { since: now, warned: held.warned }),
        },
        LinkInput::Key => GuardAnswer {
            acts: false,
            guard: Some(LinkGuard { since: now, warned: true }),
        },
    }
}

/// The guard after `k + 1` inputs is the one after `k` and the input at place `k`.
proof fn lemma_guard_step(guard: Option<LinkGuard>, inputs: Seq<(LinkInput, u64)>, k: int)
    requires
        0 <= k < inputs.len(),
    ensures
        spec_guard_after(guard, inputs.take(k + 1)) == spec_guarded(
            spec_guard_after(guard, inputs.take(k)),
            inputs[k].0,
            inputs[k].1,
        ).guard,
{
    assert(inputs.take(k + 1).drop_last() =~= inputs.take(k));
}

/// The guard after `k` keys that follow each other in less than a second: the last
/// one's time, and warned.
proof fn lemma_guard_of_a_held_key(held: LinkGuard, presses: Seq<(LinkInput, u64)>, k: int)
    requires
        0 < k <= presses.len(),
        forall|j: int| 0 <= j < presses.len() ==> (#[trigger] presses[j]).0 is Key,
        forall|i: int, j: int|
            0 <= i && j == i + 1 && j < presses.len() ==> (#[trigger] presses[j]).1 < (
            #[trigger] presses[i]).1 + 1000,
        held.warned ==> presses[0].1 < held.since + 1000,
    ensures
        spec_guard_after(Some(held), presses.take(k)) == Some(
            LinkGuard { since: presses[k - 1].1, warned: true },
        ),
    decreases k,
{
    lemma_guard_step(Some(held), presses, k - 1);
    if k > 1 {
        lemma_guard_of_a_held_key(held, presses, k - 1);
    }
}

/// Before the first key, a guard that stands remembers none.
proof fn lemma_guard_before_a_key(opened: u64, inputs: Seq<(LinkInput, u64)>, k: int)
    requires
        0 <= k <= inputs.len(),
        forall|j: int| 0 <= j < k ==> !((#[trigger] inputs[j]).0 is Key),
    ensures
        spec_guard_after(Some(spec_opened(opened)), inputs.take(k)) matches Some(guard)
            ==> !guard.warned,
    decreases k,
{
    if k > 0 {
        lemma_guard_before_a_key(opened, inputs, k - 1);
        lemma_guard_step(Some(spec_opened(opened)), inputs, k - 1);
    }
}

/// Within the second the guard stands, and its time is no earlier than it was.
proof fn lemma_guard_within_the_second(held: LinkGuard, inputs: Seq<(LinkInput, u64)>, k: int)
    requires
        0 <= k <= inputs.len(),
        forall|j: int| 0 <= j < k ==> held.since <= (#[trigger] inputs[j]).1 < held.since + 1000,
    ensures
        spec_guard_after(Some(held), inputs.take(k)) matches Some(guard) && held.since
            <= guard.since,
    decreases k,
{
    if k > 0 {
        lemma_guard_within_the_second(held, inputs, k - 1);
        lemma_guard_step(Some(held), inputs, k - 1);
    }
}

/// KL-11. A key that is held never acts: of presses that follow each other in less
/// than a second, none does, however many they are. The first may come at any time
/// after the opening; where a key has done nothing before, it comes less than a
/// second after the last press or click that did nothing. The clock may go back.
pub proof fn lemma_kl11_a_held_key_never_acts(
    held: LinkGuard,
    presses: Seq<(LinkInput, u64)>,
    k: int,
)
    requires
        0 <= k < presses.len(),
        forall|j: int| 0 <= j < presses.len() ==> (#[trigger] presses[j]).0 is Key,
        forall|i: int, j: int|
            0 <= i && j == i + 1 && j < presses.len() ==> (#[trigger] presses[j]).1 < (
            #[trigger] presses[i]).1 + 1000,
        held.warned ==> presses[0].1 < held.since + 1000,
    ensures
        !spec_acts_in(Some(held), presses, k),
{
    if k > 0 {
        lemma_guard_of_a_held_key(held, presses, k);
    }
}

/// KL-11. The first key after an opening never acts, whatever the time, unless a
/// choice or a click ended the guard before it.
pub proof fn lemma_kl11_the_first_key_never_acts(opened: u64, inputs: Seq<(LinkInput, u64)>, k: int)
    requires
        0 <= k < inputs.len(),
        inputs[k].0 is Key,
        forall|j: int| 0 <= j < k ==> !((#[trigger] inputs[j]).0 is Key),
        spec_guard_after(Some(spec_opened(opened)), inputs.take(k)) is Some,
    ensures
        !spec_acts_in(Some(spec_opened(opened)), inputs, k),
{
    lemma_guard_before_a_key(opened, inputs, k);
}

/// KL-11. Nothing but a choice acts within a second of `held.since`, which is the
/// opening or the last press or click that did nothing, whatever was done in
/// between, on a clock that does not go back.
pub proof fn lemma_kl11_only_a_choice_acts_within_the_second(
    held: LinkGuard,
    inputs: Seq<(LinkInput, u64)>,
    k: int,
)
    requires
        0 <= k < inputs.len(),
        forall|j: int| 0 <= j <= k ==> held.since <= (#[trigger] inputs[j]).1,
        forall|i: int, j: int|
            0 <= i < j <= k ==> (#[trigger] inputs[i]).1 <= (#[trigger] inputs[j]).1,
        inputs[k].1 < held.since + 1000,
        !(inputs[k].0 is Choose),
    ensures
        !spec_acts_in(Some(held), inputs, k),
{
    lemma_guard_within_the_second(held, inputs, k);
}

/// KL-11. The guard is no lock: of two keys, or two clicks, the second a second or
/// more after the first, the second acts, whatever the guard was, and leaves none.
pub proof fn lemma_kl11_a_second_press_acts(
    guard: Option<LinkGuard>,
    input: LinkInput,
    first: u64,
    second: u64,
)
    requires
        !(input is Choose),
        first + 1000 <= second,
    ensures
        spec_acts_in(guard, seq![(input, first), (input, second)], 1),
        spec_guard_after(guard, seq![(input, first), (input, second)]) is None,
{
    let inputs = seq![(input, first), (input, second)];
    assert(inputs.take(2) =~= inputs);
}

/// KL-9, KL-10, in values: a setting that a link opened at 5,000. `enter` after five
/// minutes, again 999 ms and then 1,000 ms later; a double click and a click after
/// it; a click between two keys; choices at both sides of the second; a clock that
/// goes back; and the ends of the clock.
pub proof fn lemma_kl9_the_guard_in_values()
    ensures
// The keys.

        spec_guarded(Some(LinkGuard { since: 5000, warned: false }), LinkInput::Key, 305_000) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 305_000, warned: true }) }),
        spec_guarded(Some(LinkGuard { since: 305_000, warned: true }), LinkInput::Key, 305_999) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 305_999, warned: true }) }),
        spec_guarded(Some(LinkGuard { since: 305_999, warned: true }), LinkInput::Key, 306_999) == (
        GuardAnswer { acts: true, guard: None }),
        // The clicks.
        spec_guarded(Some(LinkGuard { since: 5000, warned: false }), LinkInput::Click, 5200) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 5200, warned: false }) }),
        spec_guarded(Some(LinkGuard { since: 5200, warned: false }), LinkInput::Click, 6199) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 6199, warned: false }) }),
        spec_guarded(Some(LinkGuard { since: 5000, warned: false }), LinkInput::Click, 6000) == (
        GuardAnswer { acts: true, guard: None }),
        // A click that does nothing does not forget the key before it.
        spec_guarded(Some(LinkGuard { since: 5400, warned: true }), LinkInput::Click, 5900) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 5900, warned: true }) }),
        // The choices.
        spec_guarded(Some(LinkGuard { since: 5000, warned: true }), LinkInput::Choose, 5999) == (
        GuardAnswer { acts: true, guard: Some(LinkGuard { since: 5000, warned: true }) }),
        spec_guarded(Some(LinkGuard { since: 5000, warned: false }), LinkInput::Choose, 6000) == (
        GuardAnswer { acts: true, guard: None }),
        // A clock that goes back, and its ends.
        spec_guarded(Some(LinkGuard { since: 5000, warned: true }), LinkInput::Key, 3000) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 3000, warned: true }) }),
        spec_guarded(Some(LinkGuard { since: u64::MAX, warned: true }), LinkInput::Key, 0) == (
        GuardAnswer { acts: false, guard: Some(LinkGuard { since: 0, warned: true }) }),
        spec_guarded(Some(LinkGuard { since: 0, warned: true }), LinkInput::Key, u64::MAX) == (
        GuardAnswer { acts: true, guard: None }),
        // No guard.
        spec_guarded(None, LinkInput::Key, 0) == (GuardAnswer { acts: true, guard: None }),
{
}

} // verus!
