// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A device name the user typed: whether it is sent.
//!
//! Component 5 of [verification.md](../../../../docs/verification.md),
//! properties DN-9 to DN-13 and DN-17; DN-14 to DN-16 and DN-18 in the
//! submodule `dialog`; and DN-19 to DN-21, the removal of a name, in the
//! submodules `dialog` and `removal`. A device display name is public, as the
//! spec warns
//! ([privacy-and-security.md](../../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
//! Kyubi sends none by default, and never an empty one as a name the user
//! typed: an empty name "would itself be distinctive" (D23). A name goes out
//! only with a [`NamePermit`], which holds the name as typed, changed in
//! nothing. The empty name is sent by the removal alone (D545), which has an
//! ask and a permit of its own, [`RemovalAsk`] and [`RemovalPermit`].
//!
//! Two tokens stand between the field and the permit. The rename dialog
//! ([`NameDialog`]) makes a [`NameAsk`] when the user submits a name, and
//! only once the user went on past the warning that device names are public.
//! [`typed_permit`] takes the ask, and answers the permit or why there is
//! none; for a name an entry of the avoid list flags, the answer holds a
//! [`NameFlag`]. The dialog takes the flag back, and only then can the user
//! send that very name anyway. None of the three can be made elsewhere or
//! copied, so a permit says that the warning was passed, and a permit for a
//! flagged name that the dialog had shown the flag of this very text.
//!
//! The rule, the first that fits: an ask made in another account's dialog is
//! refused; an empty name is refused; a name of more
//! than [`TYPED_NAME_MAX`] bytes is refused; a name that holds white space
//! and nothing else is refused; a name [`super::check_typed`] flags is
//! refused unless the ask says that the user confirmed it; every other name
//! gets the permit. No confirmation sends a name of the first three kinds.
//!
//! White space is Unicode's `White_Space` property, 25 characters in
//! Unicode 18.0 (`PropList.txt`), which is what `char::is_whitespace`
//! tests. The length is counted in bytes of UTF-8, as DN-3 counts a
//! generated name's.
use super::{Verdict, check_typed};
#[cfg(verus_only)]
use super::{lemma_text_and_bytes_are_empty_together, spec_flags, spec_texts};
use crate::key_pool::AcctId;
use vstd::prelude::*;

mod dialog;
mod removal;

pub use dialog::{DialogEvent, DialogModel, DialogStage, NameDialog, StageModel};
pub use removal::{
    NameFound, RemovalModel, RemovalOutcome, RemovalPermit, RemovalRead, RemovalRequest,
    RemovalStep, RequestEnd, name_found, removal_permit, request_end,
};

verus! {

/// The greatest length of a typed device name, in bytes of UTF-8: DN-3's
/// bound on a generated name.
pub const TYPED_NAME_MAX: usize = 64;

/// DN-10. White space: the 25 characters of Unicode's `White_Space`
/// property, by their ranges in `PropList.txt`.
pub closed spec fn spec_space(c: char) -> bool {
    ||| '\u{9}' <= c <= '\u{D}'
    ||| c == ' '
    ||| c == '\u{85}'
    ||| c == '\u{A0}'
    ||| c == '\u{1680}'
    ||| '\u{2000}' <= c <= '\u{200A}'
    ||| c == '\u{2028}'
    ||| c == '\u{2029}'
    ||| c == '\u{202F}'
    ||| c == '\u{205F}'
    ||| c == '\u{3000}'
}

/// DN-10. A name that holds no character but white space. The empty name is
/// one, and DN-9 refuses it first.
pub closed spec fn spec_blank(name: Seq<char>) -> bool {
    forall|i: int| 0 <= i < name.len() ==> spec_space(#[trigger] name[i])
}

/// DN-11. A name of more than 64 bytes of UTF-8.
pub closed spec fn spec_too_long(name: Seq<char>) -> bool {
    vstd::utf8::encode_utf8(name).len() > 64
}

/// DN-12. Whether some entry of the avoid list flags the name (DN-6).
pub closed spec fn spec_flagged(name: Seq<char>, avoid: Seq<Seq<char>>) -> bool {
    exists|k: int| spec_flags(name, avoid, k)
}

/// DN-9 to DN-12. Whether a typed name is sent: it is not empty, not too
/// long, not blank, and not flagged unless it was confirmed.
pub closed spec fn spec_sent(name: Seq<char>, avoid: Seq<Seq<char>>, confirmed: bool) -> bool {
    &&& name.len() > 0
    &&& !spec_too_long(name)
    &&& !spec_blank(name)
    &&& (spec_flagged(name, avoid) ==> confirmed)
}

/// A [`NameAsk`] as the specification reads it.
pub ghost struct AskModel {
    /// The account whose dialog the name was submitted in.
    pub acct: AcctId,
    /// The name, as typed.
    pub name: Seq<char>,
    /// Whether the user chose to send this very name after the dialog
    /// showed that it was flagged.
    pub confirmed: bool,
}

/// A [`NameFlag`] as the specification reads it.
pub ghost struct FlagModel {
    /// The account of the ask that was answered.
    pub acct: AcctId,
    /// The name that was flagged.
    pub name: Seq<char>,
    /// The position in the avoid list of the first entry that flags it.
    pub entry: usize,
}

/// A name the user submitted in the rename dialog, to be asked about once.
/// Only [`NameDialog::ask`] makes one, past the dialog's warning (DN-14), and
/// it cannot be copied. That it was confirmed says that the dialog had shown
/// a [`NameFlag`] of this very name (DN-15).
pub struct NameAsk {
    acct: AcctId,
    name: String,
    confirmed: bool,
}

impl View for NameAsk {
    type V = AskModel;

    closed spec fn view(&self) -> AskModel {
        AskModel { acct: self.acct, name: self.name@, confirmed: self.confirmed }
    }
}

impl NameAsk {
    /// The name asked about, as typed.
    pub fn name(&self) -> (name: &str)
        ensures
            name@ == self@.name,
    {
        self.name.as_str()
    }

    /// Whether the user confirmed this very name after it was flagged.
    pub fn confirmed(&self) -> (confirmed: bool)
        ensures
            confirmed == self@.confirmed,
    {
        self.confirmed
    }
}

/// DN-19. The user's answer to the question whether to take the name away.
/// Only [`NameDialog::confirm_removal`] makes one, and it cannot be copied.
/// It holds no name, and no name's ask can be turned into it.
pub struct RemovalAsk {
    acct: AcctId,
}

impl RemovalAsk {
    /// The account whose dialog the question was answered in.
    pub closed spec fn spec_acct(&self) -> AcctId {
        self.acct
    }
}

/// The finding that an entry of the avoid list occurs in a name. Only
/// [`typed_permit`] makes one, for the ask it was given, and it cannot be
/// copied. The dialog that asked takes it back ([`NameDialog::flagged`]).
pub struct NameFlag {
    acct: AcctId,
    name: String,
    entry: usize,
}

impl View for NameFlag {
    type V = FlagModel;

    closed spec fn view(&self) -> FlagModel {
        FlagModel { acct: self.acct, name: self.name@, entry: self.entry }
    }
}

impl NameFlag {
    /// The position in the avoid list of the first entry the name holds,
    /// from which the shell tells the user what it is.
    pub fn entry(&self) -> (entry: usize)
        ensures
            entry == self@.entry,
    {
        self.entry
    }
}

/// Why a typed device name is not sent.
pub enum NameRefusal {
    /// The ask was made in the dialog of another account.
    OtherAccount,
    /// The name is empty.
    Empty,
    /// The name is longer than [`TYPED_NAME_MAX`] bytes.
    TooLong,
    /// The name holds white space and nothing else.
    Blank,
    /// An entry of the avoid list occurs in the name, and the user has not
    /// confirmed sending it. The flag says which entry, the first that does.
    Flagged(NameFlag),
}

/// The permission to send a typed device name. Only [`typed_permit`] makes
/// one, and it cannot be copied. It holds the name as the user typed it,
/// which is what is then sent.
pub struct NamePermit {
    name: String,
}

impl NamePermit {
    /// The name the permit is for, as a spec value.
    pub closed spec fn spec_name(&self) -> Seq<char> {
        self.name@
    }

    /// The name the permit is for: the name [`typed_permit`] was asked
    /// about, character for character.
    pub fn name(&self) -> (name: &str)
        ensures
            name@ == self.spec_name(),
    {
        self.name.as_str()
    }
}

/// Decides whether a device name the user typed is sent. `ask` holds the
/// text of the rename dialog as typed, and whether the user chose to send it
/// although the dialog had shown it flagged; `actor` is the account that
/// would send it, and `avoid` is [`super::check_typed`]'s list for it.
/// The ask is used up.
///
/// - DN-17: an ask made in the dialog of another account is refused,
///   whatever the name.
/// - DN-9: the empty name is refused, confirmed or not.
/// - DN-11: a name of more than 64 bytes of UTF-8 is refused, confirmed or
///   not.
/// - DN-10: a name that holds white space and nothing else is refused,
///   confirmed or not.
/// - DN-12: a name an entry of `avoid` flags is refused with the position
///   of the first such entry, unless the user confirmed that very name.
/// - DN-13: every other name gets the permit, which holds the name as
///   typed. No precondition, no panic.
///
/// # Errors
///
/// The [`NameRefusal`] that says why the name is not sent, the first of
/// `OtherAccount`, `Empty`, `TooLong`, `Blank` and `Flagged` that applies.
pub fn typed_permit(ask: NameAsk, actor: AcctId, avoid: &[String]) -> (answer: Result<
    NamePermit,
    NameRefusal,
>)
    ensures
// DN-17. What one account's dialog asked, no other account sends.

        (answer matches Err(NameRefusal::OtherAccount)) <==> ask@.acct != actor,
        // DN-9. The empty name is never sent.
        (answer matches Err(NameRefusal::Empty)) <==> ask@.acct == actor && ask@.name.len() == 0,
        // DN-11. Nor a name over the bound.
        (answer matches Err(NameRefusal::TooLong)) <==> ask@.acct == actor
            && vstd::utf8::encode_utf8(ask@.name).len() > 64,
        // DN-10. Nor a name of white space and nothing else.
        (answer matches Err(NameRefusal::Blank)) <==> ask@.acct == actor && ask@.name.len() > 0
            && vstd::utf8::encode_utf8(ask@.name).len() <= 64 && forall|i: int|
            0 <= i < ask@.name.len() ==> vstd::std_specs::char::is_white_space(
                #[trigger] ask@.name[i],
            ),
        // DN-12. A flagged name names the first entry that flags it, for the
        // account and the text that were asked about, and was not confirmed.
        answer matches Err(NameRefusal::Flagged(flag)) ==> {
            &&& flag@.acct == ask@.acct
            &&& flag@.name == ask@.name
            &&& spec_flags(ask@.name, spec_texts(avoid@), flag@.entry as int)
            &&& forall|j: int|
                0 <= j < flag@.entry ==> !spec_flags(ask@.name, spec_texts(avoid@), j)
            &&& !ask@.confirmed
        },
        // DN-12, DN-13. A name that is sent is the name as typed, and no
        // entry flags it unless this very name was confirmed.
        answer matches Ok(permit) ==> {
            &&& permit.spec_name() == ask@.name
            &&& (forall|k: int| !spec_flags(ask@.name, spec_texts(avoid@), k)) || ask@.confirmed
        },
        // DN-13. Every name that none of the four rules refuses is sent.
        (answer is Ok) <==> ask@.acct == actor && spec_sent(
            ask@.name,
            spec_texts(avoid@),
            ask@.confirmed,
        ),
{
    proof {
        lemma_text_and_bytes_are_empty_together(ask@.name);
        assert forall|i: int| 0 <= i < ask@.name.len() implies (spec_space(#[trigger] ask@.name[i])
            <==> vstd::std_specs::char::is_white_space(ask@.name[i])) by {
            lemma_dn10_white_space(ask@.name[i]);
        }
    }
    if !ask.acct.same(actor) {
        return Err(NameRefusal::OtherAccount);
    }
    let name = ask.name.as_str();
    if name.is_empty() {
        return Err(NameRefusal::Empty);
    }
    // The bytes' view is the UTF-8 encoding, whose length the bound is on.

    let bytes = name.as_bytes();
    if bytes.len() > TYPED_NAME_MAX {
        return Err(NameRefusal::TooLong);
    }
    if blank(name) {
        return Err(NameRefusal::Blank);
    }
    match check_typed(name, avoid) {
        Verdict::Clear => Ok(NamePermit { name: ask.name }),
        Verdict::Flagged(entry) => {
            if ask.confirmed {
                Ok(NamePermit { name: ask.name })
            } else {
                Err(NameRefusal::Flagged(NameFlag { acct: ask.acct, name: ask.name, entry }))
            }
        },
    }
}

/// DN-10. Whether a name holds no character but white space, as
/// `char::is_whitespace` tells it.
fn blank(name: &str) -> (all_space: bool)
    ensures
        all_space == forall|i: int|
            0 <= i < name@.len() ==> vstd::std_specs::char::is_white_space(#[trigger] name@[i]),
{
    for c in it: name.chars()
        invariant
            it.seq() == name@,
            forall|j: int|
                0 <= j < it.index() ==> vstd::std_specs::char::is_white_space(#[trigger] name@[j]),
    {
        if !c.is_whitespace() {
            proof {
                assert(!vstd::std_specs::char::is_white_space(name@[it.index()]));
            }
            return false;
        }
    }
    true
}

/// DN-11. A name has at least as many bytes as characters and at most four
/// times as many, and at least twice as many when no character is ASCII.
proof fn lemma_bytes_per_char(name: Seq<char>)
    ensures
        name.len() <= vstd::utf8::encode_utf8(name).len() <= 4 * name.len(),
        (forall|i: int| 0 <= i < name.len() ==> (#[trigger] name[i]) as u32 >= 0x80) ==> 2
            * name.len() <= vstd::utf8::encode_utf8(name).len(),
    decreases name.len(),
{
    if name.len() > 0 {
        let rest = name.drop_first();
        lemma_bytes_per_char(rest);
        assert(vstd::utf8::encode_utf8(name) == vstd::utf8::encode_scalar(name[0] as u32)
            + vstd::utf8::encode_utf8(rest));
        let first = vstd::utf8::encode_scalar(name[0] as u32);
        if forall|i: int| 0 <= i < name.len() ==> (#[trigger] name[i]) as u32 >= 0x80 {
            assert forall|i: int| 0 <= i < rest.len() implies (#[trigger] rest[i]) as u32
                >= 0x80 by {
                assert(rest[i] == name[i + 1]);
            }
        }
    }
}

/// DN-10. The white space of the rule is Unicode's `White_Space` as vstd
/// lists it for `char::is_whitespace`, character by character. A space, a
/// tab, a line feed, a no-break space and an ideographic space are white
/// space. A letter, a hyphen, a control character that is no white space,
/// and the invisible characters outside the property (the zero-width space
/// and the byte-order mark) are not.
pub proof fn lemma_dn10_white_space(c: char)
    ensures
        spec_space(c) <==> vstd::std_specs::char::is_white_space(c),
        spec_space(' '),
        spec_space('\u{9}'),
        spec_space('\u{A}'),
        spec_space('\u{A0}'),
        spec_space('\u{3000}'),
        !spec_space('a'),
        !spec_space('-'),
        !spec_space('\u{0}'),
        !spec_space('\u{1F}'),
        !spec_space('\u{200B}'),
        !spec_space('\u{FEFF}'),
{
}

/// DN-11. What the bound means in characters. A name within it has at most
/// 64 characters, whatever they are, so it is within every server limit of
/// 64 characters or more. A name of ASCII characters is within it exactly
/// when it has at most 64. And the bound counts bytes, not characters: a
/// name of 33 characters, none of them ASCII, is too long.
pub proof fn lemma_dn11_the_bound(name: Seq<char>)
    ensures
        !spec_too_long(name) ==> name.len() <= 64,
        vstd::utf8::is_ascii_chars(name) ==> (spec_too_long(name) <==> name.len() > 64),
        name.len() >= 33 && (forall|i: int|
            0 <= i < name.len() ==> (#[trigger] name[i]) as u32 >= 0x80) ==> spec_too_long(name),
{
    lemma_bytes_per_char(name);
    if vstd::utf8::is_ascii_chars(name) {
        vstd::utf8::is_ascii_chars_encode_utf8(name);
    }
}

/// DN-12. What a confirmation changes. It sends no name that is empty, too
/// long or blank, and it is not needed for a name no entry flags: the
/// names sent with a confirmation are those sent without one and the
/// flagged ones among the rest. An empty avoid list flags nothing.
pub proof fn lemma_dn12_what_a_confirmation_changes(name: Seq<char>, avoid: Seq<Seq<char>>)
    ensures
        spec_sent(name, avoid, true) <==> name.len() > 0 && !spec_too_long(name) && !spec_blank(
            name,
        ),
        spec_sent(name, avoid, false) ==> spec_sent(name, avoid, true),
        spec_sent(name, avoid, true) && !spec_sent(name, avoid, false) <==> name.len() > 0
            && !spec_too_long(name) && !spec_blank(name) && exists|k: int|
            spec_flags(name, avoid, k),
        avoid.len() == 0 ==> spec_sent(name, avoid, false) == spec_sent(name, avoid, true),
{
}

/// DN-9 to DN-13 in values, whatever the avoid list and the confirmation.
/// The empty name is not sent. A space alone, and a space, an ideographic
/// space and a tab together, are blank and not sent. With an empty avoid
/// list `a` is sent; so is `a` between two spaces, since nothing is
/// trimmed; and so is a zero-width space, which is not white space. A name
/// of 64 letters is sent, and one of 65 letters or of 65 spaces is too
/// long.
pub proof fn lemma_dn13_cases(avoid: Seq<Seq<char>>, confirmed: bool)
    ensures
        ({
            let none = Seq::<Seq<char>>::empty();
            &&& !spec_sent(Seq::<char>::empty(), avoid, confirmed)
            &&& spec_blank(seq![' '])
            &&& !spec_sent(seq![' '], avoid, confirmed)
            &&& spec_blank(seq![' ', '\u{3000}', '\u{9}'])
            &&& !spec_sent(seq![' ', '\u{3000}', '\u{9}'], avoid, confirmed)
            &&& spec_sent(seq!['a'], none, confirmed)
            &&& spec_sent(seq![' ', 'a', ' '], none, confirmed)
            &&& spec_sent(seq!['\u{200B}'], none, confirmed)
            &&& spec_sent(Seq::new(64, |i: int| 'a'), none, confirmed)
            &&& spec_too_long(Seq::new(65, |i: int| 'a'))
            &&& !spec_sent(Seq::new(65, |i: int| 'a'), avoid, confirmed)
            &&& spec_too_long(Seq::new(65, |i: int| ' '))
        }),
{
    vstd::utf8::is_ascii_chars_encode_utf8(seq!['a']);
    vstd::utf8::is_ascii_chars_encode_utf8(seq![' ', 'a', ' ']);
    vstd::utf8::is_ascii_chars_encode_utf8(Seq::new(64, |i: int| 'a'));
    vstd::utf8::is_ascii_chars_encode_utf8(Seq::new(65, |i: int| 'a'));
    vstd::utf8::is_ascii_chars_encode_utf8(Seq::new(65, |i: int| ' '));
    lemma_bytes_per_char(seq!['\u{200B}']);
    assert(!spec_space(seq!['\u{200B}'][0]));
}

} // verus!
