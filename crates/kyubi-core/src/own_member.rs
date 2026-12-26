// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The account's own name and picture in one room: whether `/myroomnick` and
//! `/myroomavatar` write the account's member event, what they write, and which
//! fields of the event they carry over (D469).
//!
//! Component 182 of [verification.md](../../../docs/verification.md),
//! properties OM-1 to OM-6. The shell reads the account's own `m.room.member`
//! content of the room from the homeserver, asks [`step`] with the membership
//! and the field's value in it, and does nothing but for a [`Step::Write`].
//! Then it writes the content back with `membership: join`, the fields that
//! [`carries`] lets through as they were read, and the changed field.
//!
//! `join` written for somebody who is not in the room would join them. So the
//! membership is judged first, and nothing but a joined account is answered
//! with a write.
use crate::registry::same_text;
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// OM-2. Whether a character is ASCII whitespace as Rust's
/// `char::is_ascii_whitespace` reads it: space, tab, line feed, form feed and
/// carriage return.
pub closed spec fn spec_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\u{c}' || c == '\r'
}

/// OM-2. Whether a text has nothing in it but ASCII whitespace, or nothing at
/// all.
pub closed spec fn spec_blank(text: Seq<char>) -> bool {
    forall|i: int| 0 <= i < text.len() ==> spec_space(#[trigger] text[i])
}

/// OM-3 and OM-4. A field's value, where an empty one is none.
pub closed spec fn spec_filled(value: Option<&str>) -> Option<&str> {
    match value {
        Some(text) => if text@.len() == 0 {
            None
        } else {
            Some(text)
        },
        None => None,
    }
}

/// OM-3. The value that the field is to have.
pub closed spec fn spec_target<'a>(wanted: Wanted<'a>) -> Option<&'a str> {
    match wanted {
        Wanted::This(text) => Some(text),
        Wanted::AccountOwn(own) => spec_filled(own),
    }
}

/// OM-4. Whether two values are the same text, or both none.
pub closed spec fn spec_same(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left@ == right@,
        (None, None) => true,
        _ => false,
    }
}

/// OM-1 to OM-4. What a command leads to.
pub closed spec fn spec_step<'a>(
    membership: Option<Membership>,
    now: Option<&str>,
    wanted: Wanted<'a>,
) -> Step<'a> {
    if membership != Some(Membership::Joined) {
        Step::Refused(Refusal::NotJoined)
    } else if wanted matches Wanted::This(text) && spec_blank(text@) {
        Step::Refused(Refusal::Blank)
    } else if spec_same(spec_filled(now), spec_target(wanted)) {
        Step::Same
    } else {
        Step::Write(spec_target(wanted))
    }
}

/// OM-5. The name of the field that a command changes.
pub closed spec fn spec_field(which: Which) -> Seq<char> {
    match which {
        Which::Name => "displayname"@,
        Which::Picture => "avatar_url"@,
    }
}

/// OM-5. Whether a field of the content that was read goes into the content
/// that is written.
pub closed spec fn spec_carries(which: Which, key: Seq<char>) -> bool {
    &&& key != spec_field(which)
    &&& key != "membership"@
    &&& key != "join_authorised_via_users_server"@
    &&& key != "reason"@
    &&& key != "third_party_invite"@
}

/// Which of the two profile fields a command changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The name, `displayname`: `/myroomnick`.
    Name,
    /// The picture, `avatar_url`: `/myroomavatar`.
    Picture,
}

/// What the field is to become.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wanted<'a> {
    /// This text: the name that was typed, or the address of the picture that
    /// was picked.
    This(&'a str),
    /// `--clear`: the account's own name or picture, as the homeserver gave it,
    /// and `None` where the account has none.
    AccountOwn(Option<&'a str>),
}

/// Why nothing is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account is not in the room, or it is not known whether it is.
    NotJoined,
    /// The text is empty, or whitespace and nothing else.
    Blank,
}

/// What a command leads to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    /// Write the member event with this value in the field, and without the
    /// field where there is none.
    Write(Option<&'a str>),
    /// Nothing is written: the field has that value already.
    Same,
    /// Nothing is written, and this is why.
    Refused(Refusal),
}

/// Whether a character is ASCII whitespace (OM-2).
fn space(c: char) -> (space: bool)
    ensures
        space == spec_space(c),
{
    matches!(c, ' ' | '\t' | '\n' | '\u{c}' | '\r')
}

/// Whether a text is empty or ASCII whitespace alone (OM-2).
fn blank(text: &str) -> (blank: bool)
    ensures
        blank == spec_blank(text@),
{
    for c in it: text.chars()
        invariant
            it.seq() == text@,
            forall|i: int| 0 <= i < it.index() ==> spec_space(#[trigger] text@[i]),
    {
        if !space(c) {
            return false;
        }
    }
    true
}

/// A field's value, where an empty one is none (OM-3, OM-4).
fn filled(value: Option<&str>) -> (filled: Option<&str>)
    ensures
        filled == spec_filled(value),
{
    match value {
        Some(text) if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// Says what a command leads to, from the account's own member event as it was
/// just read: its membership, `None` where it could not be read or is none that
/// is known, and the field's value `now`, `None` where the event has none.
///
/// - OM-1: anything but a joined account is refused as `NotJoined`, whatever
///   else holds.
/// - OM-2: a text to be written that is empty or ASCII whitespace alone is
///   refused as `Blank`. The account's own value is never refused.
/// - OM-3: what is written is exactly the text asked for, or the account's own
///   value; the field is taken away where the account has none, or an empty
///   one.
/// - OM-4: nothing is written where the field has that value already, and an
///   empty value of the field counts as none.
/// - OM-6: the function has no precondition and never panics.
pub fn step<'a>(membership: Option<Membership>, now: Option<&str>, wanted: Wanted<'a>) -> (step:
    Step<'a>)
    ensures
        step == spec_step(membership, now, wanted),
        // OM-1. Nobody who is not in the room is joined.
        step == Step::Refused(Refusal::NotJoined) <==> membership != Some(Membership::Joined),
        // OM-2. A blank text, and nothing else, is refused of a joined account.
        step == Step::Refused(Refusal::Blank) <==> {
            &&& membership == Some(Membership::Joined)
            &&& wanted is This
            &&& forall|i: int|
                0 <= i < wanted->This_0@.len() ==> {
                    let c = #[trigger] wanted->This_0@[i];
                    c == ' ' || c == '\t' || c == '\n' || c == '\u{c}' || c == '\r'
                }
        },
        // OM-3. A value that is written is the one asked for, and never empty.
        step matches Step::Write(Some(text)) ==> {
            &&& text@.len() > 0
            &&& wanted == Wanted::This(text) || wanted == Wanted::AccountOwn(Some(text))
        },
        // OM-3 and OM-4. The field is taken away exactly where it has a value
        // and the account has none of its own.
        step == Step::Write(None) <==> {
            &&& membership == Some(Membership::Joined)
            &&& wanted matches Wanted::AccountOwn(own) && (own is None || own->0@.len() == 0)
            &&& now is Some && now->0@.len() > 0
        },
        // OM-4. Nothing is written exactly where it would change nothing.
        step == Step::Same <==> {
            &&& membership == Some(Membership::Joined)
            &&& match wanted {
                Wanted::This(text) => now is Some && now->0@ == text@ && step != Step::Refused(
                    Refusal::Blank,
                ),
                Wanted::AccountOwn(own) => {
                    ||| now is Some && own is Some && now->0@ == own->0@
                    ||| (now is None || now->0@.len() == 0) && (own is None || own->0@.len() == 0)
                },
            }
        },
{
    if !matches!(membership, Some(Membership::Joined)) {
        return Step::Refused(Refusal::NotJoined);
    }
    let target = match wanted {
        Wanted::This(text) => {
            if blank(text) {
                return Step::Refused(Refusal::Blank);
            }
            Some(text)
        },
        Wanted::AccountOwn(own) => filled(own),
    };
    let same = match (filled(now), target) {
        (Some(has), Some(text)) => same_text(has, text),
        (None, None) => true,
        _ => false,
    };
    if same {
        Step::Same
    } else {
        Step::Write(target)
    }
}

/// Whether a field of the content that was read is carried over, unchanged,
/// into the content that is written.
///
/// - OM-5: every field is, also one that kyubi does not know and the other of
///   the two profile fields, but for five: the field that is changed and
///   `membership`, which the shell writes itself;
///   `join_authorised_via_users_server`, for which rooms of version 8 and later
///   want a signature of that user's server on any member event that has it; and
///   `reason` and `third_party_invite`, which belong to the event they came
///   with.
/// - OM-6: the function has no precondition and never panics.
pub fn carries(which: Which, key: &str) -> (carries: bool)
    ensures
        carries == spec_carries(which, key@),
        // OM-5. What is left behind, by name.
        !carries <==> {
            ||| key@ == "membership"@
            ||| key@ == "displayname"@ && which == Which::Name
            ||| key@ == "avatar_url"@ && which == Which::Picture
            ||| key@ == "join_authorised_via_users_server"@
            ||| key@ == "reason"@
            ||| key@ == "third_party_invite"@
        },
{
    let field = match which {
        Which::Name => "displayname",
        Which::Picture => "avatar_url",
    };
    !(same_text(key, field) || same_text(key, "membership") || same_text(
        key,
        "join_authorised_via_users_server",
    ) || same_text(key, "reason") || same_text(key, "third_party_invite"))
}

/// OM-1 in values: an account that is invited, left, banned or knocking, or of
/// which nothing is known, is answered with a refusal and nothing else,
/// whatever the field holds and whatever is asked for.
pub proof fn lemma_om1_only_a_joined_account_writes(now: Option<&str>, wanted: Wanted<'_>)
    ensures
        spec_step(None, now, wanted) == Step::Refused(Refusal::NotJoined),
        spec_step(Some(Membership::Invited), now, wanted) == Step::Refused(Refusal::NotJoined),
        spec_step(Some(Membership::Left), now, wanted) == Step::Refused(Refusal::NotJoined),
        spec_step(Some(Membership::Banned), now, wanted) == Step::Refused(Refusal::NotJoined),
        spec_step(Some(Membership::Knocked), now, wanted) == Step::Refused(Refusal::NotJoined),
        spec_step(Some(Membership::Joined), now, wanted) != Step::Refused(Refusal::NotJoined),
{
}

/// OM-2 to OM-4 in values, for an account in the room.
pub proof fn lemma_om2_steps_in_values()
    ensures
        ({
            let joined = Some(Membership::Joined);
            // OM-2. Blank texts, also where the field is empty; a space inside
            // a name, or one that is not of ASCII, is none.
            &&& spec_step(joined, Some("Bo"), Wanted::This("")) == Step::Refused(Refusal::Blank)
            &&& spec_step(joined, Some(""), Wanted::This("")) == Step::Refused(Refusal::Blank)
            &&& spec_step(joined, None, Wanted::This(" \t\r\n")) == Step::Refused(Refusal::Blank)
            &&& spec_step(joined, None, Wanted::This(" Al")) == Step::Write(Some(" Al"))
            &&& spec_step(joined, None, Wanted::This("\u{a0}")) == Step::Write(
                Some("\u{a0}"),
            )
            // OM-3. The account's own value is written out, blank or not, and an
            // empty one takes the field away.
            &&& spec_step(joined, Some("Bo"), Wanted::AccountOwn(Some("Al"))) == Step::Write(
                Some("Al"),
            )
            &&& spec_step(joined, Some("Bo"), Wanted::AccountOwn(Some(" "))) == Step::Write(
                Some(" "),
            )
            &&& spec_step(joined, Some("Bo"), Wanted::AccountOwn(Some(""))) == Step::Write(None)
            &&& spec_step(joined, Some("Bo"), Wanted::AccountOwn(None)) == Step::Write(
                None,
            )
            // OM-4. The same text, by every character, is not written again.
            &&& spec_step(joined, Some("Bo"), Wanted::This("Bo")) == Step::Same
            &&& spec_step(joined, Some("Bo"), Wanted::This("bo")) == Step::Write(Some("bo"))
            &&& spec_step(joined, Some("Bo"), Wanted::This("Bo ")) == Step::Write(Some("Bo "))
            &&& spec_step(joined, Some("Bo"), Wanted::AccountOwn(Some("Bo"))) == Step::Same
            &&& spec_step(joined, Some(""), Wanted::AccountOwn(None)) == Step::Same
            &&& spec_step(joined, None, Wanted::AccountOwn(Some(""))) == Step::Same
            &&& spec_step(joined, None, Wanted::AccountOwn(None)) == Step::Same
        }),
{
    reveal_strlit("");
    reveal_strlit(" ");
    reveal_strlit(" \t\r\n");
    reveal_strlit(" Al");
    reveal_strlit("\u{a0}");
    reveal_strlit("Al");
    reveal_strlit("Bo");
    reveal_strlit("bo");
    reveal_strlit("Bo ");
    assert(" Al"@[1] == 'A');
    assert("\u{a0}"@[0] == '\u{a0}');
    assert("Bo"@[0] == 'B');
    assert("bo"@[0] == 'b');
    assert("Bo "@[0] == 'B');
}

/// OM-5 in values: every field that the specification has for the content of
/// `m.room.member`, for either command, and one that it does not have.
pub proof fn lemma_om5_fields_in_values()
    ensures
        spec_carries(Which::Name, "avatar_url"@),
        !spec_carries(Which::Name, "displayname"@),
        spec_carries(Which::Picture, "displayname"@),
        !spec_carries(Which::Picture, "avatar_url"@),
        forall|which: Which|
            {
                &&& !#[trigger] spec_carries(which, "membership"@)
                &&& !spec_carries(which, "join_authorised_via_users_server"@)
                &&& !spec_carries(which, "reason"@)
                &&& !spec_carries(which, "third_party_invite"@)
                &&& spec_carries(which, "is_direct"@)
                &&& spec_carries(which, "org.example.pronouns"@)
                &&& spec_carries(which, "Membership"@)
                &&& spec_carries(which, ""@)
            },
{
    reveal_strlit("displayname");
    reveal_strlit("avatar_url");
    reveal_strlit("membership");
    reveal_strlit("join_authorised_via_users_server");
    reveal_strlit("reason");
    reveal_strlit("third_party_invite");
    reveal_strlit("is_direct");
    reveal_strlit("org.example.pronouns");
    reveal_strlit("Membership");
    reveal_strlit("");
    assert("avatar_url"@[0] == 'a');
    assert("membership"@[0] == 'm');
    assert("Membership"@[0] == 'M');
}

/// OM-5. The two commands leave the same fields behind but for the two that
/// they change.
pub proof fn lemma_om5_the_commands_differ_in_their_own_field(key: Seq<char>)
    requires
        key != "displayname"@,
        key != "avatar_url"@,
    ensures
        spec_carries(Which::Name, key) == spec_carries(Which::Picture, key),
{
}

} // verus!
