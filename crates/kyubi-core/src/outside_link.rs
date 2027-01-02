// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Links from outside: what another program hands to Kyubi, and the question
//! that stands before any of it is opened.
//!
//! Component 141 of [verification.md](../../../docs/verification.md),
//! properties KL-13 to KL-17, KL-20 and KL-21 (D711).
//!
//! Whoever wrote a web page, a mail or a document chose the link, and any
//! program can hand over anything at any time. So [`from_outside`] reads the
//! bytes that arrive, whether as an argument or through the way in from a second
//! start, and is the only maker of an [`OutsideLink`]; [`start_asks`] reads the
//! arguments of a start; [`takes_part`] says which Kyubi hands links over and takes
//! them; and a [`LinkQuestion`] takes such links alone and keeps
//! the one that waits, and the accounts that have a button. It says which question
//! shows, and gives the link back for the one answer that counts, with the account it
//! is opened as. The shell keeps no copy of a link: what is not in the question cannot
//! be opened, drawn or left behind.
//!
//! The rule of the question is written by the event, in
//! `spec_question_after`. The clauses of the functions say it again by what
//! they answer and leave, and the lemmas over a run look back over the events,
//! from the answer to the link, without a word on how the rule works.
use crate::app_link::{AppLink, AppLinkModel, parse};
#[cfg(verus_only)]
use crate::app_link::{
    lemma_kl1_what_every_link_is, lemma_kl2_what_a_link_says, spec_opens_kyubi, spec_parse,
};
use crate::dirs::RootSource;
use crate::ids::MatrixUri;
#[cfg(verus_only)]
use crate::ids::{lemma_id9_how_a_uri_starts, lower, matrix_scheme, spec_parse_matrix};
use crate::settings::bytes_eq;
use vstd::prelude::*;
use vstd::slice::slice_to_vec;
#[cfg(verus_only)]
use vstd::utf8::{encode_utf8, is_ascii_chars, is_ascii_chars_encode_utf8};

verus! {

/// The flag before a link in a start's arguments, as the registration's command
/// has it: `kyubi --open-link <link>`.
pub const OPEN_LINK: &str = "--open-link";

/// The most bytes a link from outside has.
pub const MOST_BYTES: usize = 4096;

/// How long a question shows, without a key, a click, other accounts with a button, a
/// link that this version does not know or its window becoming the active one, before
/// an answer to it counts, in milliseconds.
pub const WAIT_MS: u64 = 1000;

/// What a link from outside is, as a spec value.
pub ghost enum OpensModel {
    /// A `matrix:` URI.
    Matrix,
    /// An app link.
    Kyubi {
        /// What it opens.
        link: AppLinkModel,
    },
}

/// A link from outside, as a spec value.
pub ghost struct OutsideModel {
    /// The link as it arrived.
    pub text: Seq<char>,
    /// What it is.
    pub opens: OpensModel,
}

/// The text of bytes that are ASCII.
pub open spec fn spec_text(given: Seq<u8>) -> Seq<char> {
    Seq::new(given.len(), |k: int| given[k] as char)
}

/// KL-13. Whether bytes are only visible ASCII characters: no space, no control
/// character, no line's end, and nothing that is not ASCII.
pub open spec fn spec_visible(given: Seq<u8>) -> bool {
    forall|k: int| 0 <= k < given.len() ==> 0x21 <= #[trigger] given[k] <= 0x7E
}

/// KL-13. The link that bytes from outside are: a `matrix:` URI (ID-9) or an app
/// link (KL-1), of at most 4,096 visible ASCII characters.
pub closed spec fn spec_outside(given: Seq<u8>) -> Option<OutsideModel> {
    if given.len() > MOST_BYTES || !spec_visible(given) {
        None
    } else if spec_parse_matrix(given) is Ok {
        Some(OutsideModel { text: spec_text(given), opens: OpensModel::Matrix })
    } else {
        match spec_parse(spec_text(given)) {
            Some(link) => Some(
                OutsideModel { text: spec_text(given), opens: OpensModel::Kyubi { link } },
            ),
            None => None,
        }
    }
}

/// KL-13, in literal terms: how a `matrix:` URI begins.
pub open spec fn spec_opens_matrix(given: Seq<u8>) -> bool {
    &&& 7 <= given.len()
    &&& given[0] == 0x6D || given[0] == 0x4D
    &&& given[1] == 0x61 || given[1] == 0x41
    &&& given[2] == 0x74 || given[2] == 0x54
    &&& given[3] == 0x72 || given[3] == 0x52
    &&& given[4] == 0x69 || given[4] == 0x49
    &&& given[5] == 0x78 || given[5] == 0x58
    &&& given[6] == 0x3A
}

/// KL-13, KL-15. Whether a link is an app link that this version does not know.
/// Nothing is asked about it.
pub open spec fn spec_unknown(link: OutsideModel) -> bool {
    link.opens == OpensModel::Kyubi { link: AppLinkModel::Unknown }
}

/// KL-14. The bytes of `--open-link`.
pub open spec fn spec_flag() -> Seq<u8> {
    seq![0x2Du8, 0x2D, 0x6F, 0x70, 0x65, 0x6E, 0x2D, 0x6C, 0x69, 0x6E, 0x6B]
}

/// KL-14. The arguments as sequences of bytes.
pub open spec fn spec_args(args: Seq<&[u8]>) -> Seq<Seq<u8>> {
    Seq::new(args.len(), |k: int| args[k]@)
}

/// What a start's arguments ask for, as a spec value.
pub ghost enum StartModel {
    /// Nothing of a link.
    Ordinary,
    /// To open this link.
    Open {
        /// The link.
        link: OutsideModel,
    },
    /// Nothing that is done.
    Refused {
        /// Why.
        reason: StartRefusal,
    },
}

/// KL-14. What a start's arguments, without the program's name, ask for.
pub closed spec fn spec_start(args: Seq<Seq<u8>>) -> StartModel {
    if !args.contains(spec_flag()) {
        StartModel::Ordinary
    } else if args.len() == 2 && args[0] == spec_flag() && args[1] != spec_flag() {
        match spec_outside(args[1]) {
            Some(link) => StartModel::Open { link },
            None => StartModel::Refused { reason: StartRefusal::Link },
        }
    } else {
        StartModel::Refused { reason: StartRefusal::Arguments }
    }
}

/// What a link from outside is.
#[derive(Clone, PartialEq, Eq)]
pub enum Opens {
    /// A `matrix:` URI, which `MatrixUri::parse` reads.
    Matrix,
    /// An app link, and what it opens: a setting, or nothing this version knows.
    Kyubi {
        /// What it opens.
        link: AppLink,
    },
}

impl View for Opens {
    type V = OpensModel;

    open spec fn view(&self) -> OpensModel {
        match self {
            Opens::Matrix => OpensModel::Matrix,
            Opens::Kyubi { link } => OpensModel::Kyubi { link: link@ },
        }
    }
}

/// KL-13. A link that came from outside Kyubi and is one that Kyubi asks about, or
/// an app link that this version does not know. Only [`from_outside`] makes one, and
/// there is no copy of one.
pub struct OutsideLink {
    text: String,
    opens: Opens,
}

impl View for OutsideLink {
    type V = OutsideModel;

    closed spec fn view(&self) -> OutsideModel {
        OutsideModel { text: self.text@, opens: self.opens@ }
    }
}

impl OutsideLink {
    /// KL-13. It holds what its text reads as.
    #[verifier::type_invariant]
    closed spec fn is_read(&self) -> bool {
        spec_outside(encode_utf8(self.text@)) == Some(self@)
    }

    /// The link as it arrived, to draw it, to hand it over and to open it.
    ///
    /// - KL-13: it reads as this link again, so the Kyubi it is handed to finds in
    ///   it what this one did; and it is what the parser of its kind accepts.
    pub fn text(&self) -> (text: &str)
        ensures
            text@ == self@.text,
            spec_outside(encode_utf8(text@)) == Some(self@),
            // KL-13, a second time.
            encode_utf8(text@).len() <= 4096 && spec_visible(encode_utf8(text@)),
            self@.opens is Matrix ==> spec_parse_matrix(encode_utf8(text@)) is Ok,
            self@.opens matches OpensModel::Kyubi { link } ==> spec_parse(text@) == Some(link),
    {
        proof {
            use_type_invariant(self);
        }
        &self.text
    }

    /// What the link is.
    pub fn opens(&self) -> (opens: &Opens)
        ensures
            opens@ == self@.opens,
    {
        &self.opens
    }
}

/// Why a start's arguments are refused.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StartRefusal {
    /// `--open-link` is there, but not as the first of exactly two arguments, or
    /// twice.
    Arguments,
    /// What follows it is no link that Kyubi opens.
    Link,
}

/// KL-14. What a start's arguments ask for.
pub enum StartAsk {
    /// Nothing of a link: an ordinary start, whose arguments are read as ever.
    Ordinary,
    /// To open this link and nothing else.
    Open {
        /// The link.
        link: OutsideLink,
    },
    /// Nothing that is done.
    Refused {
        /// Why.
        reason: StartRefusal,
    },
}

impl View for StartAsk {
    type V = StartModel;

    open spec fn view(&self) -> StartModel {
        match self {
            StartAsk::Ordinary => StartModel::Ordinary,
            StartAsk::Open { link } => StartModel::Open { link: link@ },
            StartAsk::Refused { reason } => StartModel::Refused { reason: *reason },
        }
    }
}

/// Reads what arrived from outside Kyubi: the bytes of an argument
/// (`OsStr::as_encoded_bytes`), or what a second start sent. Nothing when that is no
/// link Kyubi opens. Nothing is trimmed, decoded or folded before.
///
/// - KL-13: bytes are such a link exactly when there are at most 4,096 of them, each
///   is a visible ASCII character, and they are a `matrix:` URI that
///   `MatrixUri::parse` accepts (ID-9) or an app link ([`parse`], KL-1). An
///   `https://matrix.to/` link is none. An app link that this version does not know
///   is one, whose `opens` says so. Its text is those bytes.
/// - KL-20: the function has no precondition and never panics.
///
/// [`parse`]: crate::app_link::parse
pub fn from_outside(given: &[u8]) -> (link: Option<OutsideLink>)
    ensures
        link is Some <==> spec_outside(given@) is Some,
        link matches Some(read) ==> spec_outside(given@) == Some(read@),
        // What follows does not name the rule.
        link is Some <==> given@.len() <= 4096 && (forall|k: int|
            0 <= k < given@.len() ==> 0x21 <= #[trigger] given@[k] <= 0x7E) && (spec_parse_matrix(
            given@,
        ) is Ok || spec_parse(spec_text(given@)) is Some),
        link matches Some(read) ==> encode_utf8(read@.text) == given@,
        link matches Some(read) ==> (read@.opens is Matrix <==> spec_parse_matrix(given@) is Ok),
        link matches Some(read) ==> (read@.opens matches OpensModel::Kyubi { link: opened }
            ==> spec_parse(read@.text) == Some(opened)),
{
    let text = visible_text(given)?;
    let opens = if MatrixUri::parse(&text).is_ok() {
        Opens::Matrix
    } else {
        Opens::Kyubi { link: parse(&text)? }
    };
    Some(OutsideLink { text, opens })
}

// KL-13. The text of at most 4,096 bytes that are visible ASCII characters, and
// nothing for all others.
fn visible_text(given: &[u8]) -> (text: Option<String>)
    ensures
        text is Some <==> given@.len() <= MOST_BYTES && spec_visible(given@),
        text matches Some(text) ==> text@ == spec_text(given@) && encode_utf8(text@) == given@,
{
    if given.len() > MOST_BYTES {
        return None;
    }
    let mut text = String::new();
    let mut at: usize = 0;
    while at < given.len()
        invariant
            at <= given@.len(),
            forall|k: int| 0 <= k < at ==> 0x21 <= #[trigger] given@[k] <= 0x7E,
            text@ == spec_text(given@).take(at as int),
        decreases given@.len() - at,
    {
        let byte = given[at];
        if !(0x21..=0x7E).contains(&byte) {
            return None;
        }
        text.push(byte as char);
        at += 1;
    }
    proof {
        lemma_ascii_text(given@);
    }
    Some(text)
}

// Bytes that are visible ASCII are those of their text.
proof fn lemma_ascii_text(given: Seq<u8>)
    requires
        spec_visible(given),
    ensures
        encode_utf8(spec_text(given)) == given,
{
    let text = spec_text(given);
    assert forall|k: int| 0 <= k < text.len() implies '\0' <= #[trigger] text[k] <= '\u{7f}' by {
        assert(given[k] <= 0x7E);
    }
    is_ascii_chars_encode_utf8(text);
    assert forall|k: int| 0 <= k < text.len() implies #[trigger] encode_utf8(text)[k]
        == given[k] by {
        assert(given[k] <= 0x7E);
        assert(text[k] as u8 == given[k]);
    }
    assert(encode_utf8(text) =~= given);
}

/// Says what a start's arguments ask for, given without the program's name, each as
/// `OsStr::as_encoded_bytes` gives it.
///
/// - KL-14: the start is an ordinary one exactly when no argument is `--open-link`.
///   It opens a link exactly when `--open-link` is the first of two arguments and
///   the second is a link (KL-13). Every other start with that argument is refused,
///   wherever it stands and whatever stands beside it, so a link that breaks out of
///   its quotes brings no flag with it.
/// - KL-20: the function has no precondition and never panics.
pub fn start_asks(args: &[&[u8]]) -> (asks: StartAsk)
    ensures
        asks@ == spec_start(spec_args(args@)),
        // What follows does not name the rule.
        asks is Ordinary <==> forall|k: int|
            0 <= k < args@.len() ==> (#[trigger] args@[k])@ != spec_flag(),
        asks is Open <==> args@.len() == 2 && args@[0]@ == spec_flag() && spec_outside(
            args@[1]@,
        ) is Some,
        asks matches StartAsk::Open { link } ==> spec_outside(args@[1]@) == Some(link@),
        (asks matches StartAsk::Refused { reason } && reason is Link) <==> args@.len() == 2
            && args@[0]@ == spec_flag() && args@[1]@ != spec_flag() && spec_outside(
            args@[1]@,
        ) is None,
{
    proof {
        lemma_the_flag_is_no_link();
    }
    if !has_flag(args) {
        StartAsk::Ordinary
    } else if args.len() == 2 && is_flag(args[0]) && !is_flag(args[1]) {
        match from_outside(args[1]) {
            Some(link) => StartAsk::Open { link },
            None => StartAsk::Refused { reason: StartRefusal::Link },
        }
    } else {
        StartAsk::Refused { reason: StartRefusal::Arguments }
    }
}

// KL-14. Whether an argument is `--open-link`.
fn is_flag(arg: &[u8]) -> (is: bool)
    ensures
        is == (arg@ == spec_flag()),
{
    proof {
        lemma_flag();
    }
    bytes_eq(arg, OPEN_LINK.as_bytes())
}

// KL-14. Whether one of the arguments is `--open-link`.
fn has_flag(args: &[&[u8]]) -> (has: bool)
    ensures
        has == spec_args(args@).contains(spec_flag()),
        has <==> exists|k: int| 0 <= k < args@.len() && (#[trigger] args@[k])@ == spec_flag(),
{
    let mut at: usize = 0;
    while at < args.len()
        invariant
            at <= args@.len(),
            forall|k: int| 0 <= k < at ==> (#[trigger] args@[k])@ != spec_flag(),
        decreases args@.len() - at,
    {
        if is_flag(args[at]) {
            assert(spec_args(args@)[at as int] == spec_flag());
            return true;
        }
        at += 1;
    }
    false
}

// The bytes of the flag's text are the ones that the rule names.
proof fn lemma_flag()
    ensures
        encode_utf8(OPEN_LINK@) == spec_flag(),
        OPEN_LINK@ == "--open-link"@,
{
    reveal_strlit("--open-link");
    is_ascii_chars_encode_utf8("--open-link"@);
    assert(encode_utf8("--open-link"@) =~= spec_flag());
}

/// KL-13. Every link from outside opens like one, in literal terms: `matrix:` or
/// `kyubi://`, each letter small or not, and visible ASCII alone. So it is no
/// address of the web, of mail, of a file or of a program, no flag and no path, it
/// draws as it is written, and it stands on one line.
pub proof fn lemma_kl13_what_every_link_is(given: Seq<u8>)
    requires
        spec_outside(given) is Some,
    ensures
        given.len() <= 4096,
        spec_visible(given),
        spec_outside(given)->0.text == spec_text(given),
        spec_outside(given)->0.opens is Matrix ==> spec_opens_matrix(given),
        spec_outside(given)->0.opens is Kyubi ==> spec_opens_kyubi(spec_text(given)),
{
    if spec_parse_matrix(given) is Ok {
        lemma_id9_how_a_uri_starts(given);
        assert forall|k: int| 0 <= k < 7 implies lower(#[trigger] given[k])
            == matrix_scheme()[k] by {
            assert(lower(matrix_scheme()[k]) == matrix_scheme()[k]);
        }
        assert(lower(given[0]) == 0x6D);
        assert(lower(given[1]) == 0x61);
        assert(lower(given[2]) == 0x74);
        assert(lower(given[3]) == 0x72);
        assert(lower(given[4]) == 0x69);
        assert(lower(given[5]) == 0x78);
        assert(lower(given[6]) == 0x3A);
    } else {
        lemma_kl1_what_every_link_is(spec_text(given));
    }
}

/// What opens like no link is none: a text of ASCII that begins neither like an app link
/// nor with the first letter of `matrix:`.
proof fn lemma_no_link(text: Seq<char>)
    requires
        is_ascii_chars(text),
        !spec_opens_kyubi(text),
        text.len() > 0 ==> text[0] != 'm' && text[0] != 'M',
    ensures
        spec_outside(encode_utf8(text)) is None,
{
    let given = encode_utf8(text);
    is_ascii_chars_encode_utf8(text);
    if spec_outside(given) is Some {
        lemma_kl13_what_every_link_is(given);
        assert(text[0] as u8 == given[0]);
        assert forall|k: int| 0 <= k < text.len() implies spec_text(given)[k]
            == #[trigger] text[k] by {
            assert(text[k] as u8 == given[k]);
        }
        assert(spec_text(given) =~= text);
    }
}

/// The flag is no link, so a start that gives it twice opens none.
proof fn lemma_the_flag_is_no_link()
    ensures
        spec_outside(spec_flag()) is None,
{
    if spec_outside(spec_flag()) is Some {
        lemma_kl13_what_every_link_is(spec_flag());
        assert(spec_text(spec_flag())[0] == 0x2Du8 as char);
    }
}

/// KL-13. Every app link comes through, with what `parse` says of it, the ones that
/// this version does not know included.
pub proof fn lemma_kl13_every_app_link_comes_through(text: Seq<char>)
    requires
        spec_parse(text) is Some,
    ensures
        spec_outside(encode_utf8(text)) == Some(
            OutsideModel { text, opens: OpensModel::Kyubi { link: spec_parse(text)->0 } },
        ),
{
    let given = encode_utf8(text);
    lemma_kl1_what_every_link_is(text);
    is_ascii_chars_encode_utf8(text);
    assert forall|k: int| 0 <= k < text.len() implies 0x21 <= #[trigger] given[k] <= 0x7E
        && given[k] as char == text[k] by {
        assert(text[k] as u8 == given[k]);
    }
    assert(spec_text(given) =~= text);
    if spec_parse_matrix(given) is Ok {
        lemma_id9_how_a_uri_starts(given);
        assert(lower(given[0]) == lower(matrix_scheme()[0]));
    }
}

/// KL-13, in values: texts that are no link from outside. Two addresses of the
/// browser's, `matrix.to` among them; a file; a script; a flag; Kyubi's scheme
/// without its slashes; a link after a space; nothing.
pub proof fn lemma_kl13_no_links_in_values()
    ensures
        spec_outside(encode_utf8("https://matrix.to/#/@alice:example.org"@)) is None,
        spec_outside(encode_utf8("http://example.org/"@)) is None,
        spec_outside(encode_utf8("file:///etc/passwd"@)) is None,
        spec_outside(encode_utf8("javascript:alert(1)"@)) is None,
        spec_outside(encode_utf8("--data-root"@)) is None,
        spec_outside(encode_utf8("kyubi:settings/appearance.colours.theme"@)) is None,
        spec_outside(encode_utf8(" matrix:u/alice:example.org"@)) is None,
        spec_outside(Seq::empty()) is None,
{
    reveal_strlit("https://matrix.to/#/@alice:example.org");
    reveal_strlit("http://example.org/");
    reveal_strlit("file:///etc/passwd");
    reveal_strlit("javascript:alert(1)");
    reveal_strlit("--data-root");
    reveal_strlit("kyubi:settings/appearance.colours.theme");
    reveal_strlit(" matrix:u/alice:example.org");
    lemma_no_link("https://matrix.to/#/@alice:example.org"@);
    lemma_no_link("http://example.org/"@);
    lemma_no_link("file:///etc/passwd"@);
    lemma_no_link("javascript:alert(1)"@);
    lemma_no_link("--data-root"@);
    lemma_no_link("kyubi:settings/appearance.colours.theme"@);
    lemma_no_link(" matrix:u/alice:example.org"@);
    let nothing = Seq::<char>::empty();
    lemma_no_link(nothing);
    assert(encode_utf8(nothing) =~= Seq::empty());
}

/// KL-13, in values: what no link from outside holds, wherever it stands and
/// whatever stands around it: a space, a line's end, a tab, an escape, a NUL, a
/// `DEL`, and any byte of a character that is not ASCII, such as the ones that
/// turn a text around (`U+202E`) or stand for what could not be read (`U+FFFD`).
/// Nor has one 4,097 bytes.
pub proof fn lemma_kl13_what_no_link_holds(given: Seq<u8>, at: int)
    requires
        0 <= at < given.len(),
        ({
            ||| given[at] == 0x20
            ||| given[at] == 0x0A
            ||| given[at] == 0x0D
            ||| given[at] == 0x09
            ||| given[at] == 0x1B
            ||| given[at] == 0x00
            ||| given[at] == 0x7F
            ||| given[at] >= 0x80
            ||| given.len() == 4097
        }),
    ensures
        spec_outside(given) is None,
{
}

/// KL-14. A start whose first argument is `--open-link` does nothing but open one
/// link or refuse: with anything beside the link, whatever it is, it is refused.
pub proof fn lemma_kl14_a_link_brings_nothing_with_it(args: Seq<Seq<u8>>)
    requires
        args.len() > 0,
        args[0] == encode_utf8("--open-link"@),
    ensures
        !(spec_start(args) is Ordinary),
        args.len() != 2 ==> spec_start(args) == (StartModel::Refused {
            reason: StartRefusal::Arguments,
        }),
{
    lemma_flag();
}

/// KL-14, in values, for any link: alone after the flag; without the flag; with a
/// flag of the program after it and before it; the flag last, alone and twice; and
/// spelled in another way.
pub proof fn lemma_kl14_starts_in_values(link: Seq<u8>)
    requires
        spec_outside(link) is Some,
    ensures
        ({
            let flag = encode_utf8("--open-link"@);
            let automation = encode_utf8("--automation"@);
            let arguments = StartModel::Refused { reason: StartRefusal::Arguments };
            &&& spec_start(seq![flag, link]) == (StartModel::Open { link: spec_outside(link)->0 })
            &&& spec_start(Seq::empty()) is Ordinary
            &&& spec_start(seq![link]) is Ordinary
            &&& spec_start(seq![automation]) is Ordinary
            &&& spec_start(seq![encode_utf8("--OPEN-LINK"@), link]) is Ordinary
            &&& spec_start(seq![flag]) == arguments
            &&& spec_start(seq![flag, flag]) == arguments
            &&& spec_start(seq![flag, flag, link]) == arguments
            &&& spec_start(seq![link, flag]) == arguments
            &&& spec_start(seq![flag, link, link]) == arguments
            &&& spec_start(seq![flag, link, automation]) == arguments
            &&& spec_start(seq![automation, flag, link]) == arguments
            &&& spec_start(seq![automation, flag]) == arguments
            &&& spec_start(seq![flag, automation]) == (StartModel::Refused {
                reason: StartRefusal::Link,
            })
        }),
{
    let flag = spec_flag();
    let automation = encode_utf8("--automation"@);
    let capitals = encode_utf8("--OPEN-LINK"@);
    lemma_flag();
    lemma_the_flag_is_no_link();
    reveal_strlit("--automation");
    reveal_strlit("--OPEN-LINK");
    is_ascii_chars_encode_utf8("--automation"@);
    is_ascii_chars_encode_utf8("--OPEN-LINK"@);
    lemma_no_link("--automation"@);
    assert(automation.len() == 12);
    assert("--OPEN-LINK"@[2] as u8 == capitals[2]);
    assert(capitals[2] != flag[2]);
    assert(seq![flag, link][0] == flag);
    assert(seq![flag][0] == flag);
    assert(seq![flag, flag][0] == flag);
    assert(seq![flag, flag, link][0] == flag);
    assert(seq![link, flag][1] == flag);
    assert(seq![flag, link, link][0] == flag);
    assert(seq![flag, link, automation][0] == flag);
    assert(seq![automation, flag, link][1] == flag);
    assert(seq![automation, flag][1] == flag);
    assert(seq![flag, automation][0] == flag);
}

/// KL-21. Whether a Kyubi takes part in what D711 and D712 say: it hands a link to the
/// Kyubi that runs, takes one from another start, and registers with the system.
pub open spec fn spec_takes_part(source: RootSource, automation: bool) -> bool {
    source is PlatformDefaults && !automation
}

/// Says whether this Kyubi hands a link from outside to the Kyubi that runs, and takes
/// one from another start. `source` says where its directories come from
/// ([`crate::dirs::choose_root`]), and `automation` whether it is an automation session.
/// [`crate::link_registration`] asks the same of a Kyubi that would register.
///
/// - KL-21: it does exactly when its directories are the platform's own and it is no
///   automation session.
/// - KL-20: the function has no precondition and never panics.
pub fn takes_part(source: RootSource, automation: bool) -> (takes: bool)
    ensures
        takes == spec_takes_part(source, automation),
        // KL-21, a second time.
        source is Flag || source is Environment ==> !takes,
        automation ==> !takes,
        source is PlatformDefaults && !automation ==> takes,
{
    matches!(source, RootSource::PlatformDefaults) && !automation
}

// The question that a link from outside waits behind (KL-15 to KL-17, D711).
/// KL-15, KL-16. Since when a question waits for its second, and whether it took
/// the keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// When its second began, in milliseconds of the caller's clock: when it came
    /// up, or at the last key or click that came too early, the last change of the
    /// accounts, the last link that this version does not know or the last time its
    /// window became the active one, since.
    pub since: u64,
    /// Whether it took the keys: the window was not the active one when it came up.
    pub takes_keys: bool,
}

/// KL-16. What a button of the question says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkAnswer {
    /// Open the link as this account. For a `matrix:` link alone.
    As {
        /// The account's number, as the shell gave it to [`LinkQuestion::accounts_are`].
        account: u64,
    },
    /// Open the link, which needs no account. For an app link alone.
    Open,
    /// Open nothing.
    Dismiss,
}

/// The question as a spec value.
pub ghost struct QuestionModel {
    /// Whether Kyubi is unlocked and its window is there.
    pub unlocked: bool,
    /// How many links have come to be asked about, which is the number of the newest.
    /// It begins again at 0 after `u64::MAX`.
    pub number: u64,
    /// The accounts that have a button, in the order of the buttons.
    pub accounts: Seq<u64>,
    /// The link that waits, for its question or for the answer.
    pub link: Option<OutsideModel>,
    /// The question, where it shows.
    pub shown: Option<Shown>,
}

/// KL-16. What an answer that counts opens, as a spec value.
pub ghost struct OpenedModel {
    /// The link.
    pub link: OutsideModel,
    /// The account that opens it, or none for an app link.
    pub account: Option<u64>,
}

/// KL-17. What happens to the question.
pub ghost enum LinkEvent {
    /// A link arrives.
    Arrives {
        /// The link.
        link: OutsideModel,
        /// Whether Kyubi's window is the active one.
        active: bool,
    },
    /// Kyubi is unlocked and its window is there.
    Unlocks {
        /// Whether Kyubi's window is the active one.
        active: bool,
    },
    /// Kyubi locks, or its window goes.
    Locks,
    /// An answer comes for the question with this number.
    Answered {
        /// The number.
        number: u64,
        /// What the button says.
        answer: LinkAnswer,
    },
    /// The question gets a key or a click that is no answer.
    Pressed,
    /// These are the accounts that have a button from now on.
    Accounts {
        /// Their numbers, in the order of the buttons.
        present: Seq<u64>,
    },
    /// The question's window becomes the active one.
    WindowActive,
    /// The question with this number goes without an answer.
    Closed {
        /// The number.
        number: u64,
    },
}

/// KL-15. The question before anything has happened: locked, no account and no link.
pub closed spec fn spec_question_new() -> QuestionModel {
    QuestionModel { unlocked: false, number: 0, accounts: Seq::empty(), link: None, shown: None }
}

/// KL-16. Whether an answer is one that the question about a link has a button for: an
/// account that is among those with one, for a `matrix:` link; none, for an app link;
/// and the button that opens nothing for each.
pub open spec fn spec_has_button(
    link: OutsideModel,
    accounts: Seq<u64>,
    answer: LinkAnswer,
) -> bool {
    match answer {
        LinkAnswer::As { account } => link.opens is Matrix && accounts.contains(account),
        LinkAnswer::Open => link.opens is Kyubi,
        LinkAnswer::Dismiss => true,
    }
}

/// KL-16. Whether an answer for the question `number` counts at `now`: that question
/// shows, its second is over, and it has a button that says this.
pub closed spec fn spec_counts(
    question: QuestionModel,
    number: u64,
    answer: LinkAnswer,
    now: u64,
) -> bool {
    match (question.shown, question.link) {
        (Some(shown), Some(link)) => number == question.number && now - shown.since >= WAIT_MS
            && spec_has_button(link, question.accounts, answer),
        _ => false,
    }
}

/// KL-16. What an answer for the question `number` opens at `now`, and as whom. Nothing
/// where it does not count, and nothing where it says so.
pub closed spec fn spec_answer_opens(
    question: QuestionModel,
    number: u64,
    answer: LinkAnswer,
    now: u64,
) -> Option<OpenedModel> {
    if !spec_counts(question, number, answer, now) {
        None
    } else {
        match answer {
            LinkAnswer::As { account } => Some(
                OpenedModel { link: question.link->0, account: Some(account) },
            ),
            LinkAnswer::Open => Some(OpenedModel { link: question.link->0, account: None }),
            LinkAnswer::Dismiss => None,
        }
    }
}

/// KL-16. Whether a key or a click at `now` comes too early: a question shows, and
/// its second is not over.
pub closed spec fn spec_too_early(question: QuestionModel, now: u64) -> bool {
    question.shown matches Some(shown) && now - shown.since < WAIT_MS
}

/// KL-16. The question with its second begun again at `now`, where it shows.
pub closed spec fn spec_second_again(question: QuestionModel, now: u64) -> QuestionModel {
    QuestionModel {
        shown: match question.shown {
            Some(shown) => Some(Shown { since: now, ..shown }),
            None => None,
        },
        ..question
    }
}

/// KL-15, KL-16. The question after something has happened, by D711's cases.
pub closed spec fn spec_question_after(
    question: QuestionModel,
    event: LinkEvent,
    now: u64,
) -> QuestionModel {
    let gone = QuestionModel { link: None, shown: None, ..question };
    match event {
        LinkEvent::Arrives { link, active } => if spec_unknown(link) {
            spec_second_again(question, now)
        } else {
            QuestionModel {
                number: if question.number == u64::MAX {
                    0
                } else {
                    (question.number + 1) as u64
                },
                link: Some(link),
                shown: if question.unlocked {
                    Some(Shown { since: now, takes_keys: !active })
                } else {
                    None
                },
                ..question
            }
        },
        LinkEvent::Unlocks { active } => if question.unlocked {
            question
        } else {
            QuestionModel {
                unlocked: true,
                shown: if question.link is Some {
                    Some(Shown { since: now, takes_keys: !active })
                } else {
                    None
                },
                ..question
            }
        },
        LinkEvent::Locks => if question.shown is Some {
            QuestionModel { unlocked: false, ..gone }
        } else {
            QuestionModel { unlocked: false, ..question }
        },
        LinkEvent::Answered { number, answer } => if spec_counts(question, number, answer, now) {
            gone
        } else if spec_too_early(question, now) {
            spec_second_again(question, now)
        } else {
            question
        },
        LinkEvent::Pressed => if spec_too_early(question, now) {
            spec_second_again(question, now)
        } else {
            question
        },
        LinkEvent::Accounts { present } => if present =~= question.accounts {
            question
        } else {
            QuestionModel { accounts: present, ..spec_second_again(question, now) }
        },
        LinkEvent::WindowActive => spec_second_again(question, now),
        LinkEvent::Closed { number } => if question.shown is Some && number == question.number {
            gone
        } else {
            question
        },
    }
}

/// KL-15. What has become of a link that arrived.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Its question shows now, in the place of any other.
    Asks,
    /// Kyubi is locked. Its question comes up after the unlocking.
    Waits,
    /// This version does not know what it opens. The shell says that, and nothing is
    /// asked.
    Unknown,
    /// The same, while Kyubi is locked: nothing is said.
    Dropped,
}

/// KL-15. The question as the window draws it.
pub struct Question<'a> {
    /// Its number, which every answer to it names.
    pub number: u64,
    /// The link that it is about.
    pub link: &'a OutsideLink,
    /// The accounts that have a button, in this order, where the link is a `matrix:`
    /// one. An answer as any other account does not count.
    pub accounts: &'a [u64],
    /// Whether it takes the keys: Kyubi's window was not the active one when it came
    /// up. Where not, the keys stay where they are, also where that is a question
    /// whose place it took.
    pub takes_keys: bool,
}

/// KL-16. What the shell does with an answer.
pub enum Answered {
    /// Nothing: it did not count.
    Nothing,
    /// The question is gone, with its link, and nothing is opened.
    Dismissed,
    /// The question is gone, and this is opened.
    Opens {
        /// The link that was shown.
        link: OutsideLink,
        /// The account that opens it, or none for an app link.
        account: Option<u64>,
    },
}

impl Answered {
    /// What it opens, as a spec value.
    pub open spec fn spec_opened(&self) -> Option<OpenedModel> {
        match self {
            Answered::Opens { link, account } => Some(
                OpenedModel { link: link@, account: *account },
            ),
            _ => None,
        }
    }
}

/// A link that waits, and its question where that shows.
struct Held {
    link: OutsideLink,
    shown: Option<Shown>,
}

/// KL-15 to KL-17. The one question about links from outside: which link waits,
/// whether its question shows, which accounts have a button and since when its second
/// runs. Times are milliseconds of one monotonic clock.
pub struct LinkQuestion {
    unlocked: bool,
    number: u64,
    accounts: Vec<u64>,
    held: Option<Held>,
}

impl View for LinkQuestion {
    type V = QuestionModel;

    closed spec fn view(&self) -> QuestionModel {
        QuestionModel {
            unlocked: self.unlocked,
            number: self.number,
            accounts: self.accounts@,
            link: match self.held {
                Some(held) => Some(held.link@),
                None => None,
            },
            shown: match self.held {
                Some(held) => held.shown,
                None => None,
            },
        }
    }
}

impl LinkQuestion {
    /// KL-15. A link that waits shows its question exactly when Kyubi is unlocked.
    #[verifier::type_invariant]
    closed spec fn shows_when_unlocked(&self) -> bool {
        self.held matches Some(held) ==> (held.shown is Some <==> self.unlocked)
    }

    /// The question of a Kyubi that starts: no link, no account, and locked, as long as
    /// the window is not there or the passphrase window shows.
    /// [`LinkQuestion::unlocks`] ends that.
    #[expect(
        clippy::new_without_default,
        reason = "a question is made once, at the start, and `new` says that it is locked"
    )]
    pub fn new() -> (question: LinkQuestion)
        ensures
            question@ == spec_question_new(),
            // KL-15, a second time.
            !question@.unlocked && question@.number == 0 && question@.accounts.len() == 0,
            question@.link is None && question@.shown is None,
    {
        LinkQuestion { unlocked: false, number: 0, accounts: Vec::new(), held: None }
    }

    /// A link has come from outside. `active` says whether Kyubi's window is the
    /// active one, as the window was before Kyubi brought it to the front for this
    /// link.
    ///
    /// - KL-15: it takes the place of the link that waited, whether its question
    ///   showed or not, under the next number. Unlocked, its question shows from
    ///   `now` on; locked, it waits. An app link that this version does not know
    ///   leaves the link that waits, and the answer says whether to say so.
    /// - KL-16: where a question shows, such a link starts its second again, over or
    ///   not, since something was just drawn that a click may have been meant for.
    /// - KL-20: the function has no precondition and never panics.
    pub fn arrives(&mut self, link: OutsideLink, now: u64, active: bool) -> (arrival: Arrival)
        ensures
            final(self)@ == spec_question_after(
                old(self)@,
                LinkEvent::Arrives { link: link@, active },
                now,
            ),
            // KL-15, a second time.
            arrival is Asks <==> old(self)@.unlocked && !spec_unknown(link@),
            arrival is Waits <==> !old(self)@.unlocked && !spec_unknown(link@),
            arrival is Unknown <==> old(self)@.unlocked && spec_unknown(link@),
            arrival is Dropped <==> !old(self)@.unlocked && spec_unknown(link@),
            final(self)@.unlocked == old(self)@.unlocked,
            final(self)@.accounts == old(self)@.accounts,
            arrival is Asks || arrival is Waits ==> final(self)@.link == Some(link@)
                && final(self)@.number != old(self)@.number,
            arrival is Asks ==> final(self)@.shown == Some(
                Shown { since: now, takes_keys: !active },
            ),
            arrival is Waits ==> final(self)@.shown is None,
            arrival is Dropped ==> final(self)@ == old(self)@,
            // KL-16, a second time.
            arrival is Unknown ==> final(self)@.link == old(self)@.link && final(self)@.number
                == old(self)@.number && final(self)@.shown is Some == old(self)@.shown is Some && (
            final(self)@.shown matches Some(shown) ==> shown.since == now && shown.takes_keys
                == old(self)@.shown->0.takes_keys),
    {
        proof {
            use_type_invariant(&*self);
            if link.opens is Kyubi {
                lemma_kl2_what_a_link_says(link.opens->link);
            }
        }
        if matches!(link.opens, Opens::Kyubi { link: AppLink::Unknown }) {
            self.second_again(now);
            return if self.unlocked {
                Arrival::Unknown
            } else {
                Arrival::Dropped
            };
        }
        self.number = self.number.wrapping_add(1);
        if self.unlocked {
            self.held = Some(Held { link, shown: Some(Shown { since: now, takes_keys: !active }) });
            Arrival::Asks
        } else {
            self.held = Some(Held { link, shown: None });
            Arrival::Waits
        }
    }

    // KL-16. Begins the second of a question that shows again.
    fn second_again(&mut self, now: u64)
        ensures
            final(self)@ == spec_second_again(old(self)@, now),
    {
        proof {
            use_type_invariant(&*self);
        }
        // A link that waits has no question, and stays as it is.
        if !self.unlocked {
            return;
        }
        if let Some(Held { link, shown: Some(shown) }) = self.held.take() {
            self.held = Some(Held { link, shown: Some(Shown { since: now, ..shown }) });
        }
    }

    // KL-16. Whether a key or a click at `now` comes too early.
    fn too_early(&self, now: u64) -> (early: bool)
        ensures
            early == spec_too_early(self@, now),
    {
        match &self.held {
            Some(Held { shown: Some(shown), .. }) => now < shown.since || now - shown.since
                < WAIT_MS,
            _ => false,
        }
    }

    // KL-16. Whether the question that shows has a button that says this. A link that
    // waits is known by its type.
    fn has_button(&self, answer: LinkAnswer) -> (has: bool)
        ensures
            has == (self@.link matches Some(link) && spec_has_button(link, self@.accounts, answer)),
    {
        let Some(held) = &self.held else {
            return false;
        };
        match answer {
            LinkAnswer::As { account } => matches!(held.link.opens, Opens::Matrix) && holds(
                &self.accounts,
                account,
            ),
            LinkAnswer::Open => matches!(held.link.opens, Opens::Kyubi { .. }),
            LinkAnswer::Dismiss => true,
        }
    }

    /// Kyubi is unlocked and its window is there.
    ///
    /// - KL-15: the question of the link that waited shows from `now` on. Where
    ///   Kyubi was unlocked before, nothing changes, so the second of a question
    ///   that shows does not start again.
    /// - KL-20: the function has no precondition and never panics.
    pub fn unlocks(&mut self, now: u64, active: bool)
        ensures
            final(self)@ == spec_question_after(old(self)@, LinkEvent::Unlocks { active }, now),
            // KL-15, a second time.
            final(self)@.unlocked,
            final(self)@.number == old(self)@.number && final(self)@.link == old(self)@.link,
            final(self)@.accounts == old(self)@.accounts,
            old(self)@.unlocked ==> final(self)@.shown == old(self)@.shown,
            !old(self)@.unlocked && old(self)@.link is Some ==> final(self)@.shown == Some(
                Shown { since: now, takes_keys: !active },
            ),
            !old(self)@.unlocked && old(self)@.link is None ==> final(self)@.shown is None,
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.unlocked {
            return;
        }
        let held = self.held.take();
        self.unlocked = true;
        if let Some(Held { link, .. }) = held {
            self.held = Some(Held { link, shown: Some(Shown { since: now, takes_keys: !active }) });
        }
    }

    /// Kyubi locks, or its window goes.
    ///
    /// - KL-15: a question that shows is dropped with its link. A link that waits for
    ///   the unlocking goes on waiting.
    /// - KL-20: the function has no precondition and never panics.
    pub fn locks(&mut self)
        ensures
            forall|now: u64|
                final(self)@ == #[trigger] spec_question_after(old(self)@, LinkEvent::Locks, now),
            // KL-15, a second time.
            !final(self)@.unlocked,
            final(self)@.shown is None,
            final(self)@.number == old(self)@.number,
            final(self)@.accounts == old(self)@.accounts,
            final(self)@.link == if old(self)@.unlocked {
                None
            } else {
                old(self)@.link
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.unlocked {
            self.held = None;
            self.unlocked = false;
        }
    }

    /// Somebody answers the question `number`, by key or by click on a button that says
    /// `answer`. The shell opens what this gives back, as the account that stands with
    /// it, and nothing else. A button that opens nothing gets no link back.
    ///
    /// - KL-16: an answer counts exactly when the question that shows has that number,
    ///   its second began a second or more before `now`, and it has such a button: for
    ///   a `matrix:` link one of the accounts that have one now, for an app link the
    ///   one without an account, and for both the one that opens nothing. It ends the
    ///   question, so none counts after it. One that comes within the second,
    ///   whatever it says and whatever its number, starts the second again. Any other
    ///   changes nothing.
    /// - KL-20: the function has no precondition and never panics, also where the
    ///   clock reads earlier than it did. Then no time has passed, and the second
    ///   starts again from the earlier time.
    pub fn answered(&mut self, number: u64, answer: LinkAnswer, now: u64) -> (done: Answered)
        ensures
            final(self)@ == spec_question_after(
                old(self)@,
                LinkEvent::Answered { number, answer },
                now,
            ),
            done is Nothing <==> !spec_counts(old(self)@, number, answer, now),
            done.spec_opened() == spec_answer_opens(old(self)@, number, answer, now),
            // KL-16, a second time: what is opened, and as whom.
            done matches Answered::Opens { link, account } ==> {
                &&& old(self)@.link == Some(link@)
                &&& old(self)@.number == number
                &&& old(self)@.shown is Some && old(self)@.shown->0.since + 1000 <= now
                &&& match account {
                    Some(account) => link@.opens is Matrix && answer == (LinkAnswer::As { account })
                        && exists|k: int|
                        0 <= k < old(self)@.accounts.len() && #[trigger] old(self)@.accounts[k]
                            == account,
                    None => link@.opens is Kyubi && answer is Open,
                }
            },
            done is Dismissed ==> answer is Dismiss,
            // When nothing is done, and what each leaves.
            done is Nothing <==> {
                ||| old(self)@.shown is None
                ||| number != old(self)@.number
                ||| now < old(self)@.shown->0.since + 1000
                ||| old(self)@.link->0.opens is Matrix && answer is Open
                ||| old(self)@.link->0.opens is Kyubi && answer is As
                ||| answer is As && forall|k: int|
                    0 <= k < old(self)@.accounts.len() ==> #[trigger] old(self)@.accounts[k]
                        != answer->account
            },
            final(self)@.unlocked == old(self)@.unlocked && final(self)@.number == old(self)@.number
                && final(self)@.accounts == old(self)@.accounts,
            !(done is Nothing) ==> final(self)@.link is None && final(self)@.shown is None,
            done is Nothing ==> final(self)@.link == old(self)@.link,
            old(self)@.shown matches Some(shown) ==> (now < shown.since + 1000
                ==> final(self)@.shown == Some(Shown { since: now, takes_keys: shown.takes_keys })),
            done is Nothing && !(old(self)@.shown matches Some(shown) && now < shown.since + 1000)
                ==> final(self)@.shown == old(self)@.shown,
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.too_early(now) {
            self.second_again(now);
            return Answered::Nothing;
        }
        if !self.unlocked || number != self.number || !self.has_button(answer) {
            return Answered::Nothing;
        }
        match (self.held.take(), answer) {
            (Some(held), LinkAnswer::As { account }) => Answered::Opens {
                link: held.link,
                account: Some(account),
            },
            (Some(held), LinkAnswer::Open) => Answered::Opens { link: held.link, account: None },
            _ => Answered::Dismissed,
        }
    }

    /// The question gets a key or a click that is no answer: any key that comes to it
    /// while it has the keys, and any click in it, but for those that go to
    /// [`LinkQuestion::answered`]. The letters of somebody who goes on writing come
    /// here.
    ///
    /// - KL-16: within the question's second it starts the second again. After it,
    ///   and where no question shows, it changes nothing. It never answers.
    /// - KL-20: the function has no precondition and never panics.
    pub fn pressed(&mut self, now: u64)
        ensures
            final(self)@ == spec_question_after(old(self)@, LinkEvent::Pressed, now),
            // KL-16, a second time.
            final(self)@.unlocked == old(self)@.unlocked && final(self)@.number == old(self)@.number
                && final(self)@.link == old(self)@.link && final(self)@.accounts == old(
                self,
            )@.accounts,
            old(self)@.shown is None ==> final(self)@.shown is None,
            old(self)@.shown matches Some(shown) ==> final(self)@.shown == Some(
                Shown {
                    since: if now < shown.since + 1000 {
                        now
                    } else {
                        shown.since
                    },
                    takes_keys: shown.takes_keys,
                },
            ),
    {
        if self.too_early(now) {
            self.second_again(now);
        }
    }

    /// Says which accounts have a button from now on, in the order of the buttons, each
    /// by a number of the shell's that no other account has or gets while Kyubi runs.
    /// The shell says it at the start and whenever it may have changed, and
    /// says the same again as often as it likes.
    ///
    /// - KL-16: where these are others than before, or in another order, a button may be
    ///   another account's from now on. So the second of a question that shows starts
    ///   again, also where it was over. The question keeps its link and its number.
    ///   Where they are the same, nothing changes. While Kyubi is locked or no question
    ///   shows, they are held for the next one.
    /// - KL-20: the function has no precondition and never panics.
    pub fn accounts_are(&mut self, present: &[u64], now: u64)
        ensures
            final(self)@ == spec_question_after(
                old(self)@,
                LinkEvent::Accounts { present: present@ },
                now,
            ),
            // KL-16, a second time.
            final(self)@.accounts.len() == present@.len() && forall|k: int|
                0 <= k < present@.len() ==> #[trigger] final(self)@.accounts[k] == present@[k],
            final(self)@.unlocked == old(self)@.unlocked && final(self)@.number == old(self)@.number
                && final(self)@.link == old(self)@.link,
            old(self)@.shown is None ==> final(self)@.shown is None,
            old(self)@.shown matches Some(shown) ==> final(self)@.shown == Some(
                Shown {
                    since: if present@.len() != old(self)@.accounts.len() || exists|k: int|
                        0 <= k < present@.len() && #[trigger] present@[k] != old(
                            self,
                        )@.accounts[k] {
                        now
                    } else {
                        shown.since
                    },
                    takes_keys: shown.takes_keys,
                },
            ),
    {
        proof {
            use_type_invariant(&*self);
        }
        if !same_accounts(&self.accounts, present) {
            self.second_again(now);
            self.accounts = slice_to_vec(present);
        }
    }

    /// The window that the question is in was not the active one and is now, whether
    /// Kyubi brought it to the front or the person went to it.
    ///
    /// - KL-16: the second of a question that shows starts again, also where it was
    ///   over, since the person may only find the question now. The question keeps its
    ///   link, its number, and whether it took the keys as it came up. While Kyubi is
    ///   locked or no question shows, nothing changes.
    /// - KL-20: the function has no precondition and never panics.
    pub fn window_active(&mut self, now: u64)
        ensures
            final(self)@ == spec_question_after(old(self)@, LinkEvent::WindowActive, now),
            // KL-16, a second time.
            final(self)@.unlocked == old(self)@.unlocked && final(self)@.number == old(self)@.number
                && final(self)@.link == old(self)@.link && final(self)@.accounts == old(
                self,
            )@.accounts,
            !old(self)@.unlocked || old(self)@.link is None ==> final(self)@ == old(self)@,
            old(self)@.unlocked && old(self)@.link is Some ==> final(self)@.shown == Some(
                Shown { since: now, takes_keys: old(self)@.shown->0.takes_keys },
            ),
    {
        proof {
            use_type_invariant(&*self);
        }
        self.second_again(now);
    }

    /// The question `number` goes without an answer, because the shell can no longer
    /// show it. A key or a click never comes here, but to
    /// [`LinkQuestion::answered`].
    ///
    /// - KL-16: the question is dropped with its link where it shows under that
    ///   number, and nothing changes otherwise.
    /// - KL-20: the function has no precondition and never panics.
    pub fn closed(&mut self, number: u64)
        ensures
            forall|now: u64|
                final(self)@ == #[trigger] spec_question_after(
                    old(self)@,
                    LinkEvent::Closed { number },
                    now,
                ),
            // KL-16, a second time.
            old(self)@.shown is Some && number == old(self)@.number ==> final(self)@.link is None
                && final(self)@.shown is None && final(self)@.unlocked == old(self)@.unlocked
                && final(self)@.number == old(self)@.number && final(self)@.accounts == old(
                self,
            )@.accounts,
            old(self)@.shown is None || number != old(self)@.number ==> final(self)@ == old(self)@,
    {
        proof {
            use_type_invariant(&*self);
        }
        if self.unlocked && number == self.number {
            self.held = None;
        }
    }

    /// The question that shows, for the window to draw. Nothing where none does, and
    /// then nothing of a link is drawn. A `matrix:` link has a button for each of
    /// `accounts`.
    ///
    /// - KL-15: a question shows only while Kyubi is unlocked, and about the link that
    ///   came last.
    /// - KL-16: the accounts are those whose answer counts.
    /// - KL-20: the function has no precondition and never panics.
    pub fn shown(&self) -> (question: Option<Question<'_>>)
        ensures
            question is Some <==> self@.shown is Some,
            question matches Some(drawn) ==> drawn.number == self@.number && self@.link == Some(
                drawn.link@,
            ) && drawn.accounts@ == self@.accounts && drawn.takes_keys == self@.shown->0.takes_keys,
            // KL-15, a second time.
            question is Some <==> self@.unlocked && self@.link is Some,
            // KL-16, a second time: after the second each button that is drawn counts.
            question matches Some(drawn) ==> drawn.link@.opens is Matrix ==> forall|
                k: int,
                now: u64,
            |
                0 <= k < drawn.accounts@.len() && self@.shown->0.since + 1000 <= now
                    ==> #[trigger] spec_counts(
                    self@,
                    drawn.number,
                    LinkAnswer::As { account: drawn.accounts@[k] },
                    now,
                ),
    {
        proof {
            use_type_invariant(self);
        }
        match &self.held {
            Some(Held { link, shown: Some(shown) }) => Some(
                Question {
                    number: self.number,
                    link,
                    accounts: &self.accounts,
                    takes_keys: shown.takes_keys,
                },
            ),
            _ => None,
        }
    }
}

// Whether an account is among these.
fn holds(accounts: &[u64], account: u64) -> (holds: bool)
    ensures
        holds == accounts@.contains(account),
{
    let mut at: usize = 0;
    while at < accounts.len()
        invariant
            at <= accounts@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] accounts@[k] != account,
        decreases accounts@.len() - at,
    {
        if accounts[at] == account {
            return true;
        }
        at += 1;
    }
    false
}

// Whether two lists hold the same accounts in the same order.
fn same_accounts(one: &[u64], other: &[u64]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut at: usize = 0;
    while at < one.len()
        invariant
            at <= one@.len() == other@.len(),
            forall|k: int| 0 <= k < at ==> #[trigger] one@[k] == other@[k],
        decreases one@.len() - at,
    {
        if one[at] != other[at] {
            return false;
        }
        at += 1;
    }
    assert(one@ =~= other@);
    true
}

/// KL-17. The question after a run of events from the start, each with its time,
/// the first one first.
pub closed spec fn spec_question_run(events: Seq<(LinkEvent, u64)>) -> QuestionModel
    decreases events.len(),
{
    if events.len() == 0 {
        spec_question_new()
    } else {
        spec_question_after(spec_question_run(events.drop_last()), events.last().0, events.last().1)
    }
}

/// KL-17. Whether the event at place `k` of a run is an answer that counts.
pub closed spec fn spec_counts_in(events: Seq<(LinkEvent, u64)>, k: int) -> bool {
    events[k].0 matches LinkEvent::Answered { number, answer } && spec_counts(
        spec_question_run(events.take(k)),
        number,
        answer,
        events[k].1,
    )
}

/// KL-17. What the event at place `k` of a run opens, and as whom.
pub closed spec fn spec_opens_in(events: Seq<(LinkEvent, u64)>, k: int) -> Option<OpenedModel> {
    match events[k].0 {
        LinkEvent::Answered { number, answer } => spec_answer_opens(
            spec_question_run(events.take(k)),
            number,
            answer,
            events[k].1,
        ),
        _ => None,
    }
}

/// KL-17. The link that an event brings to be asked about.
pub open spec fn spec_brings(event: LinkEvent) -> Option<OutsideModel> {
    match event {
        LinkEvent::Arrives { link, .. } if !spec_unknown(link) => Some(link),
        _ => None,
    }
}

/// KL-17. Whether an event is a key or a click that the question gets.
pub open spec fn spec_presses(event: LinkEvent) -> bool {
    event is Answered || event is Pressed
}

/// KL-17. The accounts that have a button after the first `n` events of a run: those
/// that the last word about them named.
pub open spec fn spec_accounts_after(events: Seq<(LinkEvent, u64)>, n: int) -> Seq<u64>
    decreases n,
{
    if n <= 0 {
        Seq::empty()
    } else {
        match events[n - 1].0 {
            LinkEvent::Accounts { present } => present,
            _ => spec_accounts_after(events, n - 1),
        }
    }
}

/// KL-17. Whether the event at place `k` begins the second of a question again, over or
/// not: other accounts have a button than before, its window becomes the active one, or
/// a link comes that this version does not know.
pub open spec fn spec_anew(events: Seq<(LinkEvent, u64)>, k: int) -> bool {
    match events[k].0 {
        LinkEvent::Accounts { present } => present != spec_accounts_after(events, k),
        LinkEvent::WindowActive => true,
        LinkEvent::Arrives { link, .. } => spec_unknown(link),
        _ => false,
    }
}

/// KL-17. Whether Kyubi is unlocked after the first `n` events of a run: the last
/// that locks or unlocks it unlocks it.
pub open spec fn spec_unlocked_after(events: Seq<(LinkEvent, u64)>, n: int) -> bool {
    exists|u: int|
        0 <= u < n && (#[trigger] events[u]).0 is Unlocks && forall|m: int|
            u < m < n ==> !((#[trigger] events[m]).0 is Locks)
}

/// KL-17. How many links the first `n` events of a run bring.
pub open spec fn spec_brought(events: Seq<(LinkEvent, u64)>, n: int) -> int
    decreases n,
{
    if n <= 0 {
        0
    } else {
        spec_brought(events, n - 1) + if spec_brings(events[n - 1].0) is Some {
            1int
        } else {
            0
        }
    }
}

/// The question after one event more.
proof fn lemma_one_more(events: Seq<(LinkEvent, u64)>, k: int)
    requires
        0 <= k < events.len(),
    ensures
        spec_question_run(events.take(k + 1)) == spec_question_after(
            spec_question_run(events.take(k)),
            events[k].0,
            events[k].1,
        ),
{
    assert(events.take(k + 1).drop_last() =~= events.take(k));
}

/// What the run says of the lock is what the question holds of it, and a question shows
/// exactly when Kyubi is unlocked and a link waits.
proof fn lemma_unlocked(events: Seq<(LinkEvent, u64)>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        ({
            let question = spec_question_run(events.take(n));
            &&& question.unlocked == spec_unlocked_after(events, n)
            &&& question.shown is Some <==> question.unlocked && question.link is Some
        }),
    decreases n,
{
    if n > 0 {
        lemma_unlocked(events, n - 1);
        lemma_one_more(events, n - 1);
        let event = events[n - 1].0;
        if event is Unlocks {
            assert(spec_unlocked_after(events, n));
        } else if !(event is Locks) && spec_unlocked_after(events, n - 1) {
            let u = choose|u: int|
                0 <= u < n - 1 && (#[trigger] events[u]).0 is Unlocks && forall|m: int|
                    u < m < n - 1 ==> !((#[trigger] events[m]).0 is Locks);
            assert(events[u].0 is Unlocks);
        }
    }
}

/// The accounts that have a button are those that the last word about them named.
proof fn lemma_accounts(events: Seq<(LinkEvent, u64)>, n: int)
    requires
        0 <= n <= events.len(),
    ensures
        spec_question_run(events.take(n)).accounts == spec_accounts_after(events, n),
    decreases n,
{
    if n > 0 {
        lemma_accounts(events, n - 1);
        lemma_one_more(events, n - 1);
    }
}

/// Where the link that waits after `n` events came from, where its question came up, and
/// where that question's second began: the places of the lemma below, for a question
/// that shows. For a link that waits for the unlocking only the first counts.
proof fn lemma_history(events: Seq<(LinkEvent, u64)>, n: int) -> (at: (int, int, int))
    requires
        0 <= n <= events.len(),
        spec_question_run(events.take(n)).link is Some,
    ensures
        ({
            let question = spec_question_run(events.take(n));
            &&& 0 <= at.0 < n
            &&& spec_brings(events[at.0].0) == question.link
            &&& forall|m: int| at.0 < m < n ==> spec_brings((#[trigger] events[m]).0) is None
            &&& forall|m: int| at.0 < m < n ==> !#[trigger] spec_counts_in(events, m)
            &&& question.shown matches Some(shown) ==> {
                &&& at.0 <= at.1 <= at.2 < n
                &&& at.0 == at.1 ==> spec_unlocked_after(events, at.0)
                &&& at.0 < at.1 ==> events[at.1].0 is Unlocks && !spec_unlocked_after(events, at.1)
                &&& forall|m: int| at.1 < m < n ==> !((#[trigger] events[m]).0 is Locks)
                &&& at.1 < at.2 ==> spec_presses(events[at.2].0) || spec_anew(events, at.2)
                &&& events[at.2].1 == shown.since
                &&& forall|m: int|
                    at.2 < m < n ==> !spec_anew(events, m) && (spec_presses(
                        (#[trigger] events[m]).0,
                    ) ==> shown.since + 1000 <= events[m].1)
            }
        }),
    decreases n,
{
    let k = n - 1;
    let (event, now) = events[k];
    lemma_one_more(events, k);
    lemma_unlocked(events, k);
    lemma_accounts(events, k);
    let before = spec_question_run(events.take(k));
    let after = spec_question_run(events.take(n));
    if spec_brings(event) is Some {
        (k, k, k)
    } else {
        let at = lemma_history(events, k);
        assert(!spec_counts_in(events, k));
        if before.shown is None {
            (at.0, k, k)
        } else if spec_anew(events, k) || spec_presses(event) && spec_too_early(before, now) {
            (at.0, at.1, k)
        } else {
            at
        }
    }
}

/// KL-17. Whatever happened before, an answer that opens a link opens one that came
/// from outside at some place of the run and was the last to come; whose question
/// came up then, Kyubi being unlocked, or with the unlocking that followed; and that
/// has stood since, without a lock, another link or an answer that counted. A second
/// or more before the answer the question came up, or got a key or a click, or began
/// anew; and from there on it did not begin anew, and no key or click came before that
/// second was over. Gives the place where the link came, the one where the question
/// came up, and the one where that second began. The clock may go back.
pub proof fn lemma_kl17_what_an_answer_opens(events: Seq<(LinkEvent, u64)>, k: int) -> (at: (
    int,
    int,
    int,
))
    requires
        0 <= k < events.len(),
        spec_opens_in(events, k) is Some,
    ensures
        0 <= at.0 <= at.1 <= at.2 < k,
        spec_brings(events[at.0].0) == Some(spec_opens_in(events, k)->0.link),
        forall|m: int| at.0 < m < k ==> spec_brings((#[trigger] events[m]).0) is None,
        forall|m: int| at.0 < m < k ==> !#[trigger] spec_counts_in(events, m),
        at.0 == at.1 ==> spec_unlocked_after(events, at.0),
        at.0 < at.1 ==> events[at.1].0 is Unlocks && !spec_unlocked_after(events, at.1),
        forall|m: int| at.1 < m < k ==> !((#[trigger] events[m]).0 is Locks),
        at.1 < at.2 ==> spec_presses(events[at.2].0) || spec_anew(events, at.2),
        events[at.2].1 + 1000 <= events[k].1,
        forall|m: int|
            at.2 < m < k ==> !spec_anew(events, m) && (spec_presses((#[trigger] events[m]).0)
                ==> events[at.2].1 + 1000 <= events[m].1),
{
    lemma_history(events, k)
}

/// KL-17. Whom an answer opens a link as: for a `matrix:` link the account that the
/// button named, which had a button then and all through the second before, in the same
/// place among the same others; for an app link nobody. So a button that was drawn for
/// an account that is gone, or for one of another profile, opens nothing. The place
/// `since` is the one that [`lemma_kl17_what_an_answer_opens`] gives third.
pub proof fn lemma_kl17_whom_an_answer_opens_it_as(
    events: Seq<(LinkEvent, u64)>,
    since: int,
    k: int,
)
    requires
        0 <= since < k < events.len(),
        spec_opens_in(events, k) is Some,
        forall|m: int| since < m < k ==> !#[trigger] spec_anew(events, m),
    ensures
        ({
            let opened = spec_opens_in(events, k)->0;
            match events[k].0->Answered_answer {
                LinkAnswer::As { account } => {
                    &&& opened.link.opens is Matrix
                    &&& opened.account == Some(account)
                    &&& spec_accounts_after(events, k).contains(account)
                },
                LinkAnswer::Open => opened.link.opens is Kyubi && opened.account is None,
                LinkAnswer::Dismiss => false,
            }
        }),
        forall|m: int|
            since < m <= k ==> #[trigger] spec_accounts_after(events, m) == spec_accounts_after(
                events,
                k,
            ),
{
    lemma_accounts(events, k);
    assert forall|m: int| since < m <= k implies #[trigger] spec_accounts_after(events, m)
        == spec_accounts_after(events, k) by {
        lemma_the_same_accounts(events, m, k);
    }
}

/// The accounts that have a button stay the same as long as nothing begins anew.
proof fn lemma_the_same_accounts(events: Seq<(LinkEvent, u64)>, m: int, k: int)
    requires
        0 <= m <= k < events.len(),
        forall|j: int| m <= j < k ==> !#[trigger] spec_anew(events, j),
    ensures
        spec_accounts_after(events, m) == spec_accounts_after(events, k),
    decreases k - m,
{
    if m < k {
        lemma_the_same_accounts(events, m, k - 1);
        assert(!spec_anew(events, k - 1));
    }
}

/// KL-17. Somebody who types without a pause answers nothing. After a place where a
/// link came, Kyubi was unlocked or a question began anew, no key and no click counts
/// as long as each comes less than a second after an earlier one, or after
/// that place, however many they are and whatever else happens in between. The clock
/// does not go back.
pub proof fn lemma_kl17_typing_without_a_pause_opens_nothing(
    events: Seq<(LinkEvent, u64)>,
    from: int,
    k: int,
)
    requires
        0 <= from < k < events.len(),
        ({
            ||| spec_brings(events[from].0) is Some
            ||| events[from].0 is Unlocks && !spec_unlocked_after(events, from)
            ||| spec_anew(events, from)
        }),
        forall|i: int, j: int|
            from <= i <= j <= k ==> (#[trigger] events[i]).1 <= (#[trigger] events[j]).1,
        forall|m: int|
            from < m <= k && spec_presses((#[trigger] events[m]).0) ==> exists|p: int|
                from <= p < m && (p == from || spec_presses((#[trigger] events[p]).0))
                    && events[m].1 < events[p].1 + 1000,
    ensures
        !spec_counts_in(events, k),
        spec_opens_in(events, k) is None,
{
    assert(spec_never_pauses(events, from, k)) by {
        reveal(spec_never_pauses);
    }
    lemma_typing_goes_on(events, from, k, k);
    if spec_presses(events[k].0) {
        let p = choose|p: int|
            from <= p < k && (p == from || spec_presses((#[trigger] events[p]).0)) && events[k].1
                < events[p].1 + 1000;
        assert(events[p].1 + 1000 > events[k].1);
    }
}

/// Whether each key and click after `from` up to `k` comes less than a second after an
/// earlier one, or after `from`. Hidden, since each names an earlier one, and so on.
#[verifier::opaque]
spec fn spec_never_pauses(events: Seq<(LinkEvent, u64)>, from: int, k: int) -> bool {
    forall|m: int|
        from < m <= k && spec_presses((#[trigger] events[m]).0) ==> exists|p: int|
            from <= p < m && (p == from || spec_presses((#[trigger] events[p]).0)) && events[m].1
                < events[p].1 + 1000
}

/// While somebody types without a pause, the second of a question that shows began no
/// earlier than the last key, or than the place `from`.
proof fn lemma_typing_goes_on(events: Seq<(LinkEvent, u64)>, from: int, k: int, n: int)
    requires
        0 <= from < n <= k < events.len(),
        ({
            ||| spec_brings(events[from].0) is Some
            ||| events[from].0 is Unlocks && !spec_unlocked_after(events, from)
            ||| spec_anew(events, from)
        }),
        forall|i: int, j: int|
            from <= i <= j <= k ==> (#[trigger] events[i]).1 <= (#[trigger] events[j]).1,
        spec_never_pauses(events, from, k),
    ensures
        spec_question_run(events.take(n)).shown matches Some(shown) ==> forall|p: int|
            from <= p < n && (p == from || spec_presses((#[trigger] events[p]).0)) ==> events[p].1
                <= shown.since,
    decreases n,
{
    let last = n - 1;
    lemma_one_more(events, last);
    lemma_unlocked(events, last);
    lemma_accounts(events, last);
    if from < last {
        lemma_typing_goes_on(events, from, k, last);
        let before = spec_question_run(events.take(last));
        if before.shown is Some && spec_presses(events[last].0) {
            reveal(spec_never_pauses);
            let p = choose|p: int|
                from <= p < last && (p == from || spec_presses((#[trigger] events[p]).0))
                    && events[last].1 < events[p].1 + 1000;
            assert(events[p].1 <= before.shown->0.since);
            assert(spec_too_early(before, events[last].1));
        }
    }
}

/// KL-17. No question is answered twice, and so no link is opened twice: between two
/// answers that count, a link came. Gives its place.
pub proof fn lemma_kl17_at_most_once(events: Seq<(LinkEvent, u64)>, j: int, k: int) -> (at: int)
    requires
        0 <= j < k < events.len(),
        spec_counts_in(events, j),
        spec_counts_in(events, k),
    ensures
        j < at < k,
        spec_brings(events[at].0) is Some,
{
    if forall|m: int| j < m < k ==> spec_brings((#[trigger] events[m]).0) is None {
        lemma_no_link_waits(events, j, k);
    }
    choose|m: int| j < m < k && spec_brings((#[trigger] events[m]).0) is Some
}

/// After an answer that counted no link waits, as long as none comes.
proof fn lemma_no_link_waits(events: Seq<(LinkEvent, u64)>, j: int, n: int)
    requires
        0 <= j < n <= events.len(),
        spec_counts_in(events, j),
        forall|m: int| j < m < n ==> spec_brings((#[trigger] events[m]).0) is None,
    ensures
        spec_question_run(events.take(n)).link is None,
    decreases n,
{
    lemma_one_more(events, n - 1);
    if j < n - 1 {
        lemma_no_link_waits(events, j, n - 1);
        assert(spec_brings(events[n - 1].0) is None);
    }
}

/// KL-17. While Kyubi is locked, no question shows and no answer counts.
/// Unlocked, a question shows exactly when a link waits.
pub proof fn lemma_kl17_nothing_shows_while_locked(events: Seq<(LinkEvent, u64)>, k: int)
    requires
        0 <= k <= events.len(),
    ensures
        !spec_unlocked_after(events, k) ==> spec_question_run(events.take(k)).shown is None,
        !spec_unlocked_after(events, k) && k < events.len() ==> !spec_counts_in(events, k),
        spec_unlocked_after(events, k) ==> (spec_question_run(events.take(k)).shown is Some
            <==> spec_question_run(events.take(k)).link is Some),
{
    lemma_unlocked(events, k);
}

/// KL-17. The last link that came while Kyubi was locked asks once it is unlocked,
/// from then on, whatever else was locked, answered, pressed or closed in between,
/// whatever accounts had a button, whatever came that this version does not know and
/// whichever window was the active one. It takes the keys by the window that is active
/// at the unlocking.
pub proof fn lemma_kl17_the_last_link_asks_after_unlocking(
    events: Seq<(LinkEvent, u64)>,
    came: int,
    unlocked: int,
)
    requires
        0 <= came < unlocked < events.len(),
        !spec_unlocked_after(events, came),
        spec_brings(events[came].0) is Some,
        forall|m: int|
            came < m < unlocked ==> spec_brings((#[trigger] events[m]).0) is None && !(
            events[m].0 is Unlocks),
        events[unlocked].0 is Unlocks,
    ensures
        spec_question_run(events.take(unlocked + 1)).link == spec_brings(events[came].0),
        spec_question_run(events.take(unlocked + 1)).shown == Some(
            Shown { since: events[unlocked].1, takes_keys: !events[unlocked].0->Unlocks_active },
        ),
{
    lemma_waits(events, came, unlocked);
    lemma_one_more(events, unlocked);
}

/// A link that came while Kyubi was locked waits until the unlocking, or another link.
proof fn lemma_waits(events: Seq<(LinkEvent, u64)>, came: int, n: int)
    requires
        0 <= came < n <= events.len(),
        !spec_unlocked_after(events, came),
        spec_brings(events[came].0) is Some,
        forall|m: int|
            came < m < n ==> spec_brings((#[trigger] events[m]).0) is None && !(
            events[m].0 is Unlocks),
    ensures
        ({
            let question = spec_question_run(events.take(n));
            &&& question.link == spec_brings(events[came].0)
            &&& question.shown is None
            &&& !question.unlocked
        }),
    decreases n,
{
    lemma_one_more(events, n - 1);
    lemma_unlocked(events, n - 1);
    if came < n - 1 {
        lemma_waits(events, came, n - 1);
        assert(spec_brings(events[n - 1].0) is None);
    }
}

/// KL-17. The question is no lock: one that shows after `n` events stands, and an
/// answer for it that it has a button for counts where the question's second had begun a
/// second or more before, and so had every key and click and everything that begins a
/// question anew since, as long as no other link comes, Kyubi does not lock, the shell
/// does not close it and nobody answered it before. So whoever waits for a second after
/// a key that came too early is heard. The clock may go back.
pub proof fn lemma_kl17_an_answer_in_time_opens(events: Seq<(LinkEvent, u64)>, n: int, k: int)
    requires
        0 <= n <= k < events.len(),
        spec_question_run(events.take(n)).shown is Some,
        ({
            let question = spec_question_run(events.take(n));
            &&& events[k].0 is Answered
            &&& events[k].0->Answered_number == question.number
            &&& spec_has_button(
                question.link->0,
                spec_accounts_after(events, k),
                events[k].0->Answered_answer,
            )
            &&& question.shown->0.since + 1000 <= events[k].1
            &&& forall|m: int|
                n <= m < k ==> spec_brings((#[trigger] events[m]).0) is None && !(
                events[m].0 is Locks) && events[m].0 != (LinkEvent::Closed {
                    number: question.number,
                }) && !spec_counts_in(events, m) && (spec_presses(events[m].0) || spec_anew(
                    events,
                    m,
                ) ==> events[m].1 + 1000 <= events[k].1)
        }),
    ensures
        spec_counts_in(events, k),
        !(events[k].0->Answered_answer is Dismiss) ==> spec_opens_in(events, k) is Some && Some(
            spec_opens_in(events, k)->0.link,
        ) == spec_question_run(events.take(n)).link,
{
    lemma_unlocked(events, n);
    lemma_stands(events, n, k, k);
    lemma_accounts(events, k);
}

/// A question that shows stands, and its second begins no later than allows an answer at
/// `k` to count.
proof fn lemma_stands(events: Seq<(LinkEvent, u64)>, n: int, k: int, j: int)
    requires
        0 <= n <= j <= k < events.len(),
        spec_question_run(events.take(n)).shown is Some,
        ({
            let question = spec_question_run(events.take(n));
            &&& question.shown->0.since + 1000 <= events[k].1
            &&& forall|m: int|
                n <= m < k ==> spec_brings((#[trigger] events[m]).0) is None && !(
                events[m].0 is Locks) && events[m].0 != (LinkEvent::Closed {
                    number: question.number,
                }) && !spec_counts_in(events, m) && (spec_presses(events[m].0) || spec_anew(
                    events,
                    m,
                ) ==> events[m].1 + 1000 <= events[k].1)
        }),
    ensures
        ({
            let question = spec_question_run(events.take(n));
            let now = spec_question_run(events.take(j));
            &&& now.link == question.link && now.number == question.number
            &&& now.shown is Some && now.shown->0.since + 1000 <= events[k].1
        }),
    decreases j,
{
    lemma_unlocked(events, n);
    if n < j {
        let m = j - 1;
        lemma_stands(events, n, k, m);
        lemma_one_more(events, m);
        lemma_unlocked(events, m);
        lemma_accounts(events, m);
        assert(spec_brings(events[m].0) is None);
        assert(!spec_counts_in(events, m));
    }
}

/// KL-17. A second that is over stays over: keys and clicks after it, for other
/// questions or for none, take nothing from an answer that follows, however soon, and
/// neither does the word that the same accounts have a button.
pub proof fn lemma_kl17_a_second_stays_over(events: Seq<(LinkEvent, u64)>, n: int, k: int)
    requires
        0 <= n <= k < events.len(),
        spec_question_run(events.take(n)).shown is Some,
        ({
            let question = spec_question_run(events.take(n));
            &&& events[k].0 is Answered
            &&& events[k].0->Answered_number == question.number
            &&& spec_has_button(question.link->0, question.accounts, events[k].0->Answered_answer)
            &&& question.shown->0.since + 1000 <= events[k].1
            &&& forall|m: int|
                n <= m < k ==> {
                    ||| (#[trigger] events[m]).0 == LinkEvent::Accounts {
                        present: question.accounts,
                    }
                    ||| spec_presses(events[m].0) && !(events[m].0 is Answered
                        && events[m].0->Answered_number == question.number)
                        && question.shown->0.since + 1000 <= events[m].1
                }
        }),
    ensures
        spec_counts_in(events, k),
{
    lemma_unlocked(events, n);
    lemma_nothing_changes(events, n, k);
}

/// Keys and clicks after the second, for other questions or for none, and the word that
/// the same accounts have a button leave a question as it is.
proof fn lemma_nothing_changes(events: Seq<(LinkEvent, u64)>, n: int, k: int)
    requires
        0 <= n <= k <= events.len(),
        spec_question_run(events.take(n)).shown is Some,
        ({
            let question = spec_question_run(events.take(n));
            forall|m: int|
                n <= m < k ==> {
                    ||| (#[trigger] events[m]).0 == LinkEvent::Accounts {
                        present: question.accounts,
                    }
                    ||| spec_presses(events[m].0) && !(events[m].0 is Answered
                        && events[m].0->Answered_number == question.number)
                        && question.shown->0.since + 1000 <= events[m].1
                }
        }),
    ensures
        spec_question_run(events.take(k)) == spec_question_run(events.take(n)),
    decreases k,
{
    if n < k {
        lemma_nothing_changes(events, n, k - 1);
        lemma_one_more(events, k - 1);
        assert(events[k - 1].0 is Accounts || spec_presses(events[k - 1].0));
    }
}

/// KL-17. The number of the newest link is how many have come, however often Kyubi
/// was locked and whatever was answered.
pub proof fn lemma_kl17_the_number_counts_the_links(events: Seq<(LinkEvent, u64)>, n: int)
    requires
        0 <= n <= events.len(),
        n <= u64::MAX,
    ensures
        spec_question_run(events.take(n)).number == spec_brought(events, n),
        0 <= spec_brought(events, n) <= n,
    decreases n,
{
    if n > 0 {
        lemma_kl17_the_number_counts_the_links(events, n - 1);
        lemma_one_more(events, n - 1);
    }
}

/// The links that have come never grow fewer.
proof fn lemma_brought(events: Seq<(LinkEvent, u64)>, n: int, k: int)
    requires
        0 <= n <= k,
    ensures
        spec_brought(events, n) <= spec_brought(events, k),
    decreases k,
{
    if n < k {
        lemma_brought(events, n, k - 1);
    }
}

/// KL-17. A button that was drawn before a newer link came never acts for that one,
/// nor for any later one: an answer with the number that the question had after `n`
/// events counts for nothing once a link has come since, whatever it says.
pub proof fn lemma_kl17_a_stale_answer_opens_nothing(
    events: Seq<(LinkEvent, u64)>,
    n: int,
    came: int,
    k: int,
)
    requires
        0 <= n <= came < k < events.len(),
        events.len() <= u64::MAX,
        spec_brings(events[came].0) is Some,
        events[k].0 is Answered,
        events[k].0->Answered_number == spec_question_run(events.take(n)).number,
    ensures
        !spec_counts_in(events, k),
        spec_opens_in(events, k) is None,
{
    lemma_kl17_the_number_counts_the_links(events, n);
    lemma_kl17_the_number_counts_the_links(events, k);
    lemma_brought(events, n, came);
    lemma_brought(events, came + 1, k);
    assert(spec_brought(events, came + 1) == spec_brought(events, came) + 1);
}

/// KL-15, KL-16, in values, for a `matrix:` link, an app link and one that this version
/// does not know, and for the accounts 7 and 9: answers at both sides of the second, and
/// a second one; which button counts for which link; the second begun again by an
/// answer, a key, other accounts, the unknown link and the window becoming the active
/// one; a link in the place of another; the keys; a lock before a question and while it
/// shows; and a clock that goes back or stands at its ends.
pub proof fn lemma_kl15_the_question_in_values(
    one: OutsideModel,
    two: OutsideModel,
    strange: OutsideModel,
)
    requires
        one.opens is Matrix,
        two.opens is Kyubi && !spec_unknown(two),
        spec_unknown(strange),
    ensures
        ({
            let both = seq![7u64, 9];
            let as7 = LinkAnswer::As { account: 7 };
            let as8 = LinkAnswer::As { account: 8 };
            let as9 = LinkAnswer::As { account: 9 };
            let opened = |link: OutsideModel, account: Option<u64>|
                Some(OpenedModel { link, account });
            let fresh = QuestionModel {
                unlocked: false,
                number: 0,
                accounts: Seq::empty(),
                link: None,
                shown: None,
            };
            let locked = QuestionModel { accounts: both, ..fresh };
            let idle = QuestionModel { unlocked: true, ..locked };
            // The first link, shown since 5,000 with the keys.
            let first = QuestionModel {
                unlocked: true,
                number: 1,
                accounts: both,
                link: Some(one),
                shown: Some(Shown { since: 5000, takes_keys: true }),
            };
            // The same, with its second begun again at 5,999.
            let again = QuestionModel {
                shown: Some(Shown { since: 5999, takes_keys: true }),
                ..first
            };
            // The second in its place, shown since 5,900 without them.
            let second = QuestionModel {
                unlocked: true,
                number: 2,
                accounts: both,
                link: Some(two),
                shown: Some(Shown { since: 5900, takes_keys: false }),
            };
            // The same, with its second begun again at 9,000.
            let second_later = QuestionModel {
                shown: Some(Shown { since: 9000, takes_keys: false }),
                ..second
            };
            let waits = QuestionModel {
                unlocked: false,
                number: 1,
                accounts: both,
                link: Some(one),
                shown: None,
            };
            let done = QuestionModel { unlocked: true, link: None, ..waits };
            let brings_one = LinkEvent::Arrives { link: one, active: false };
            let brings_two = LinkEvent::Arrives { link: two, active: true };
            let brings_strange = LinkEvent::Arrives { link: strange, active: true };
            let answered = |number: u64, answer: LinkAnswer| LinkEvent::Answered { number, answer };
            let accounts = |present: Seq<u64>| LinkEvent::Accounts { present };
            &&& spec_question_after(fresh, accounts(both), 100) == locked
            &&& spec_question_after(locked, LinkEvent::Unlocks { active: true }, 100) == idle
            &&& spec_question_after(idle, brings_one, 5000)
                == first
            // An answer after a second ends it.
            &&& spec_answer_opens(first, 1, as7, 5000) is None
            &&& spec_answer_opens(first, 1, as7, 5999) is None
            &&& spec_answer_opens(first, 1, as7, 6000) == opened(one, Some(7u64))
            &&& spec_question_after(first, answered(1, as7), 6000) == done
            &&& spec_question_after(first, answered(1, LinkAnswer::Dismiss), 6000) == done
            &&& spec_answer_opens(first, 1, LinkAnswer::Dismiss, 6000) is None
            &&& spec_counts(first, 1, LinkAnswer::Dismiss, 6000)
            &&& !spec_counts(first, 1, LinkAnswer::Dismiss, 5999)
            &&& !spec_counts(
                done,
                1,
                as7,
                9000,
            )
            // A `matrix:` link is opened as an account that has a button, an app link
            // as none. Any other answer changes nothing.
            &&& spec_answer_opens(first, 1, as9, 6000) == opened(one, Some(9u64))
            &&& !spec_counts(first, 1, as8, 6000)
            &&& !spec_counts(first, 1, LinkAnswer::Open, 6000)
            &&& spec_question_after(first, answered(1, as8), 6000) == first
            &&& spec_question_after(first, answered(1, LinkAnswer::Open), 6000) == first
            &&& spec_answer_opens(second, 2, LinkAnswer::Open, 6900) == opened(two, None)
            &&& spec_question_after(second, answered(2, LinkAnswer::Open), 6900) == (QuestionModel {
                number: 2,
                ..done
            })
            &&& !spec_counts(second, 2, as7, 6900)
            &&& !spec_counts(
                QuestionModel { accounts: seq![9u64], ..first },
                1,
                as7,
                6000,
            )
            // An early answer starts the second again, whatever its number and what it
            // says, and so does an early key. The question keeps its link, its number
            // and the keys.
            &&& spec_question_after(first, answered(1, as7), 5999) == again
            &&& spec_question_after(first, answered(1, as8), 5999) == again
            &&& spec_question_after(first, answered(1, LinkAnswer::Dismiss), 5999) == again
            &&& spec_question_after(first, answered(7, as7), 5999) == again
            &&& spec_question_after(first, LinkEvent::Pressed, 5999) == again
            &&& !spec_counts(again, 1, as7, 6000)
            &&& !spec_counts(again, 1, as7, 6998)
            &&& spec_answer_opens(again, 1, as7, 6999) == opened(
                one,
                Some(7u64),
            )
            // After the second neither does.
            &&& spec_question_after(first, answered(7, as7), 6000) == first
            &&& spec_question_after(first, LinkEvent::Pressed, 6000)
                == first
            // Other accounts start it again, over or not: one more, one less, none, or
            // the same in another order. The same ones change nothing.
            &&& spec_question_after(first, accounts(seq![7u64, 9]), 5999) == first
            &&& spec_question_after(second, accounts(seq![7u64, 9]), 9000) == second
            &&& spec_question_after(first, accounts(seq![9u64, 7]), 5999) == (QuestionModel {
                accounts: seq![9u64, 7],
                ..again
            })
            &&& spec_question_after(first, accounts(seq![7u64, 9, 8]), 5999) == (QuestionModel {
                accounts: seq![7u64, 9, 8],
                ..again
            })
            &&& spec_question_after(second, accounts(seq![9u64]), 9000) == (QuestionModel {
                accounts: seq![9u64],
                ..second_later
            })
            &&& spec_question_after(second, accounts(Seq::empty()), 9000) == (QuestionModel {
                accounts: Seq::empty(),
                ..second_later
            })
            &&& spec_question_after(waits, accounts(seq![9u64]), 9000) == (QuestionModel {
                accounts: seq![9u64],
                ..waits
            })
            // So does the window that becomes the active one, and a link that this
            // version does not know, which leaves the link and the number. Neither does
            // anything where no question shows.
            &&& spec_question_after(first, LinkEvent::WindowActive, 5999) == again
            &&& spec_question_after(second, LinkEvent::WindowActive, 9000) == second_later
            &&& spec_question_after(first, brings_strange, 5999) == again
            &&& spec_question_after(second, brings_strange, 9000) == second_later
            &&& spec_question_after(idle, LinkEvent::WindowActive, 9000) == idle
            &&& spec_question_after(waits, LinkEvent::WindowActive, 9000) == waits
            &&& spec_question_after(idle, brings_strange, 9000) == idle
            &&& spec_question_after(waits, brings_strange, 9000) == waits
            &&& spec_question_after(waits, LinkEvent::Pressed, 9000)
                == waits
            // The second link starts the second again, and the first one's number is
            // no answer to it.
            &&& spec_question_after(first, brings_two, 5900) == second
            &&& !spec_counts(second, 2, LinkAnswer::Open, 6000)
            &&& !spec_counts(second, 1, LinkAnswer::Open, 9000)
            &&& !spec_counts(second, 1, as7, 9000)
            &&& !spec_counts(
                second,
                1,
                LinkAnswer::Dismiss,
                9000,
            )
            // Locked, a link waits, through another lock too, and its second starts
            // with the question.
            &&& spec_question_after(locked, brings_one, 5000) == waits
            &&& !spec_counts(waits, 1, as7, 90_000)
            &&& spec_question_after(waits, LinkEvent::Locks, 5500) == waits
            &&& spec_question_after(waits, LinkEvent::Closed { number: 1 }, 5500) == waits
            &&& spec_question_after(waits, LinkEvent::Unlocks { active: true }, 80_000) == (
            QuestionModel {
                shown: Some(Shown { since: 80_000, takes_keys: false }),
                ..first
            })
            // It takes the keys by the window that is active then.
            &&& spec_question_after(waits, LinkEvent::Unlocks { active: false }, 80_000) == (
            QuestionModel {
                shown: Some(Shown { since: 80_000, takes_keys: true }),
                ..first
            })
            // A lock drops the question that shows.
            &&& spec_question_after(first, LinkEvent::Locks, 5500) == (QuestionModel {
                unlocked: false,
                ..done
            })
            // Unlocking what is unlocked does not start the second again.
            &&& spec_question_after(first, LinkEvent::Unlocks { active: true }, 5500)
                == first
            // Closed by the shell, under its own number alone.
            &&& spec_question_after(first, LinkEvent::Closed { number: 1 }, 5001) == done
            &&& spec_question_after(second, LinkEvent::Closed { number: 1 }, 9000)
                == second
            // A clock that goes back, and its ends.
            &&& !spec_counts(first, 1, as7, 4999)
            &&& !spec_counts(first, 1, as7, 0)
            &&& spec_answer_opens(first, 1, as7, u64::MAX) == opened(one, Some(7u64))
            &&& spec_question_after(first, answered(1, as7), 0) == (QuestionModel {
                shown: Some(Shown { since: 0, takes_keys: true }),
                ..first
            })
            &&& !spec_counts(
                QuestionModel { shown: Some(Shown { since: u64::MAX, takes_keys: true }), ..first },
                1,
                as7,
                u64::MAX,
            )
        }),
{
    assert(seq![7u64, 9][0] == 7 && seq![7u64, 9][1] == 9);
    assert(seq![9u64, 7][0] == 9);
}

} // verus!
