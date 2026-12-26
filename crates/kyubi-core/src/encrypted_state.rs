// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Encrypted room state (MSC4362, D1090 to D1094): which state may be
//! encrypted, which decrypted event is taken for the state it says it is,
//! what a room shows of a value, and what is sent in which form.
//!
//! Component 185 of [verification.md](../../../docs/verification.md),
//! properties ES-1 to ES-9. An encrypted state event has the type
//! `m.room.encrypted` and the state key `<type>:<state key>` of the event
//! inside it, here its *packed key*.
//!
//! - [`stays_plain`]: the types a homeserver has to read;
//! - [`reading`]: whether a decrypted event is taken, and why not;
//! - [`turned_on`]: whether a room's state is encrypted from now on;
//! - [`shown`]: which value of a state a room shows, and with what mark;
//! - [`wait_to_ask`]: how long to wait before the homeserver is asked for a
//!   room's encrypted state again;
//! - [`sending`]: in which form a state event leaves, or that it doesn't;
//! - [`resending`]: whether a value is sent again for new members;
//! - [`after_invite`]: whether the one who invited somebody does that now.
use crate::registry::same_text;
use vstd::prelude::*;

verus! {

/// The time between two requests for one room's encrypted state, in
/// milliseconds.
pub const ASK_EVERY_MS: u64 = 60_000;

/// Whether a decrypted state event is taken, or why it isn't.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// It is the state it says it is.
    Taken,
    /// The one who encrypted it is not the one the homeserver names as its
    /// sender.
    OtherSender,
    /// What was inside is no state event.
    NotState,
    /// What was inside is another state than its packed key names.
    OtherState,
    /// What was inside is of a type that is never encrypted.
    StaysPlain,
}

/// What a room has of a state in encrypted form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sealed {
    /// Nothing.
    Absent,
    /// A value this device can read.
    Open,
    /// A value whose key this device doesn't have.
    Locked,
    /// An event that gives no value: it was deleted, or it was not taken.
    Void,
}

/// What a room has of a state in plain form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Plain {
    /// Nothing.
    Absent,
    /// A value, not later than the encrypted one, where there is one.
    Older,
    /// A value that came after the encrypted one.
    Newer,
}

/// Which value of a state a room shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// None: there is none.
    Nothing,
    /// The plain one, in a room whose state isn't encrypted.
    Plain,
    /// The plain one, marked as readable for the homeserver: the room's
    /// state is encrypted and this isn't.
    PlainMarked,
    /// The encrypted one.
    Sealed,
    /// The encrypted one, marked: somebody set a plain one since.
    SealedDespitePlain,
    /// None, marked: there is an encrypted one that can't be read.
    Locked,
    /// The plain one, marked as out of date: there is an encrypted one that
    /// can't be read.
    PlainWhileLocked,
}

/// In which form a state event leaves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sending {
    /// As it is.
    Plain,
    /// Encrypted.
    Sealed,
    /// Not at all: it would have to be encrypted and can't be, or nobody
    /// knows yet whether it has to.
    Refused,
}

/// Whether a value is sent again, encrypted, for new members, or why not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resending {
    /// It is.
    Again,
    /// The room's state isn't encrypted, or this type never is.
    NotEncrypted,
    /// The room has no such value, or its last one was deleted.
    Nothing,
    /// It is a picture that isn't encrypted: its file would stay readable.
    Picture,
    /// The account may not change it.
    NotAllowed,
    /// This device can't read it.
    Locked,
}

/// Who can read a room's earlier messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum History {
    /// Anybody, or every member from the beginning.
    Shared,
    /// Members from when they were invited.
    Invited,
    /// Members from when they joined, or a rule Kyubi doesn't know.
    Joined,
}

/// Whether the one who invited somebody sends the room's encrypted state
/// again.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AfterInvite {
    /// No, and it needs no other look: there is none, or its keys went with
    /// the invitation.
    Never,
    /// Now.
    Now,
    /// Not yet.
    Later,
}

/// ES-1. The types a homeserver has to read to run a room: MSC4362's list.
pub closed spec fn spec_stays_plain(kind: Seq<char>) -> bool {
    ||| kind == "m.room.create"@
    ||| kind == "m.room.member"@
    ||| kind == "m.room.join_rules"@
    ||| kind == "m.room.power_levels"@
    ||| kind == "m.room.third_party_invite"@
    ||| kind == "m.room.history_visibility"@
    ||| kind == "m.room.guest_access"@
    ||| kind == "m.room.encryption"@
}

/// ES-5. The types that are sent plain: those of [`spec_stays_plain`]; the two
/// a homeserver reads to list a space's rooms; those by which it keeps other
/// servers out or has another check its events; and the room's address and its
/// successor, which it knows anyway.
pub closed spec fn spec_sent_plain(kind: Seq<char>) -> bool {
    ||| spec_stays_plain(kind)
    ||| kind == "m.space.child"@
    ||| kind == "m.space.parent"@
    ||| kind == "m.room.server_acl"@
    ||| kind == "m.room.policy"@
    ||| kind == "m.room.canonical_alias"@
    ||| kind == "m.room.tombstone"@
}

/// ES-2. Whether a decrypted event is taken. The checks come in the order of
/// the refusals.
pub closed spec fn spec_reading(
    by_sender: bool,
    named: Option<(Seq<char>, Seq<char>)>,
    inner: Option<(Seq<char>, Seq<char>)>,
) -> Reading {
    if !by_sender {
        Reading::OtherSender
    } else if inner is None {
        Reading::NotState
    } else if named != inner {
        Reading::OtherState
    } else if spec_stays_plain((inner->0).0) {
        Reading::StaysPlain
    } else {
        Reading::Taken
    }
}

/// The texts of a type and a state key.
pub open spec fn spec_state(state: Option<(&str, &str)>) -> Option<(Seq<char>, Seq<char>)> {
    match state {
        Some((kind, key)) => Some((kind@, key@)),
        None => None,
    }
}

/// ES-4. Which value is shown.
pub closed spec fn spec_shown(on: bool, sealed: Sealed, plain: Plain) -> Shown {
    match (on, sealed, plain) {
        (false, _, Plain::Absent) => Shown::Nothing,
        (false, _, _) => Shown::Plain,
        (true, Sealed::Open, Plain::Newer) => Shown::SealedDespitePlain,
        (true, Sealed::Open, _) => Shown::Sealed,
        (true, Sealed::Locked, Plain::Absent) => Shown::Locked,
        (true, Sealed::Locked, _) => Shown::PlainWhileLocked,
        (true, Sealed::Absent | Sealed::Void, Plain::Absent) => Shown::Nothing,
        (true, Sealed::Absent | Sealed::Void, _) => Shown::PlainMarked,
    }
}

/// ES-8. How long to wait before a room is asked about again.
pub closed spec fn spec_wait_to_ask(asked: Option<u64>, now: u64) -> u64 {
    match asked {
        None => 0,
        Some(at) => if now < at {
            ASK_EVERY_MS
        } else if now - at >= ASK_EVERY_MS {
            0
        } else {
            (ASK_EVERY_MS - (now - at)) as u64
        },
    }
}

/// ES-5. In which form a state event leaves.
pub closed spec fn spec_sending(kind: Seq<char>, on: Option<bool>, can_seal: bool) -> Sending {
    if on == Some(false) || spec_sent_plain(kind) {
        Sending::Plain
    } else if on == Some(true) && can_seal {
        Sending::Sealed
    } else {
        Sending::Refused
    }
}

/// ES-6. Whether a value is sent again.
pub closed spec fn spec_resending(
    kind: Seq<char>,
    on: bool,
    sealed: Sealed,
    plain: Plain,
    may_change: bool,
) -> Resending {
    if !on || spec_sent_plain(kind) {
        Resending::NotEncrypted
    } else if sealed is Void || (sealed is Absent && plain is Absent) {
        Resending::Nothing
    } else if kind == "m.room.avatar"@ && sealed is Absent {
        Resending::Picture
    } else if !may_change {
        Resending::NotAllowed
    } else if sealed is Locked {
        Resending::Locked
    } else {
        Resending::Again
    }
}

/// ES-7. Whether the one who invited somebody sends the state again now.
pub closed spec fn spec_after_invite(
    on: bool,
    keys_sent: bool,
    history: History,
    joined: bool,
    acts: bool,
    at_once: bool,
) -> AfterInvite {
    if !on || (keys_sent && history is Shared) {
        AfterInvite::Never
    } else if (joined || !(history is Joined)) && (acts || at_once) {
        AfterInvite::Now
    } else {
        AfterInvite::Later
    }
}

/// Decides whether a state of type `kind` is never encrypted, because the
/// homeserver has to read it.
///
/// ES-1: exactly for the eight types MSC4362 lists. ES-9: no precondition
/// and no panic.
pub fn stays_plain(kind: &str) -> (plain: bool)
    ensures
        plain == spec_stays_plain(kind@),
        // ES-1. Each of the eight, and none of those that Kyubi itself sends
        // plain for another reason or reads the most.
        kind@ == "m.room.create"@ || kind@ == "m.room.member"@ || kind@ == "m.room.join_rules"@
            || kind@ == "m.room.power_levels"@ || kind@ == "m.room.third_party_invite"@ || kind@
            == "m.room.history_visibility"@ || kind@ == "m.room.guest_access"@ || kind@
            == "m.room.encryption"@ ==> plain,
        kind@ == "m.room.name"@ || kind@ == "m.room.topic"@ || kind@ == "m.room.avatar"@ || kind@
            == "m.space.child"@ || kind@ == "m.space.parent"@ || kind@ == "m.room.server_acl"@
            || kind@ == "m.room.policy"@ || kind@ == "m.room.canonical_alias"@ || kind@
            == "m.room.tombstone"@ ==> !plain,
{
    same_text(kind, "m.room.create") || same_text(kind, "m.room.member") || same_text(
        kind,
        "m.room.join_rules",
    ) || same_text(kind, "m.room.power_levels") || same_text(kind, "m.room.third_party_invite")
        || same_text(kind, "m.room.history_visibility") || same_text(kind, "m.room.guest_access")
        || same_text(kind, "m.room.encryption")
}

/// Decides whether a decrypted event is taken for the state its packed key
/// names. `by_sender` is whether the one who encrypted it is the one the
/// homeserver names as the sender. `named` is what the packed key says: the
/// type before its first colon and the state key after it, or nothing where it
/// has no colon. `inner` is the type and the state key found inside, if both
/// were there.
///
/// ES-2: only from its sender, only as a state event, only for the state its
/// packed key names, and never for a type that stays plain. The answer is the
/// first of these that fails. ES-9: no precondition and no panic.
pub fn reading(by_sender: bool, named: Option<(&str, &str)>, inner: Option<(&str, &str)>) -> (r:
    Reading)
    ensures
        r == spec_reading(by_sender, spec_state(named), spec_state(inner)),
        // ES-2. Taken exactly when all four hold.
        r is Taken <==> by_sender && (inner matches Some((kind, key)) && (named matches Some(
            (outer, at),
        ) && outer@ == kind@ && at@ == key@) && !spec_stays_plain(kind@)),
        // ES-2. Who can do what in a room is never read from inside one.
        (inner matches Some((kind, _)) && (kind@ == "m.room.power_levels"@ || kind@
            == "m.room.member"@ || kind@ == "m.room.encryption"@)) ==> !(r is Taken),
        // ES-2. Each refusal.
        r is OtherSender <==> !by_sender,
        r is NotState <==> by_sender && inner is None,
        r is StaysPlain ==> (inner matches Some((kind, _)) && spec_stays_plain(kind@)),
        named is None ==> !(r is Taken || r is StaysPlain),
{
    if !by_sender {
        return Reading::OtherSender;
    }
    let Some((kind, key)) = inner else {
        return Reading::NotState;
    };
    let same = match named {
        Some((outer, at)) => same_text(outer, kind) && same_text(at, key),
        None => false,
    };
    if !same {
        Reading::OtherState
    } else if stays_plain(kind) {
        Reading::StaysPlain
    } else {
        Reading::Taken
    }
}

/// Decides whether a room's state is encrypted from now on, from whether it
/// was before and whether the room's newest `m.room.encryption` says so.
///
/// ES-3: once on it stays on, so that neither a moderator nor a homeserver
/// has Kyubi send in the clear again. ES-9: no precondition and no panic.
pub fn turned_on(before: bool, says: bool) -> (on: bool)
    ensures
        on <==> before || says,
{
    before || says
}

/// Decides which value of a state a room shows, and with what mark, from
/// whether the room's state is encrypted and what it has of this one in each
/// form.
///
/// ES-4: in a room whose state is not encrypted, the plain one. In one whose
/// state is, the encrypted one wherever it can be read, also over a plain one
/// that came later; else the plain one or none, with a mark that says why.
/// ES-9: no precondition and no panic.
pub fn shown(on: bool, sealed: Sealed, plain: Plain) -> (shown: Shown)
    ensures
        shown == spec_shown(on, sealed, plain),
        // ES-4. The encrypted value is shown exactly where it can be read.
        shown is Sealed || shown is SealedDespitePlain <==> on && sealed is Open,
        // ES-4. A plain value is shown without a mark only where state isn't
        // encrypted.
        shown is Plain <==> !on && !(plain is Absent),
        // ES-4. A value that can't be read is never kept quiet about.
        on && sealed is Locked <==> shown is Locked || shown is PlainWhileLocked,
        // ES-4. Nor is one that the homeserver can read.
        on && (sealed is Absent || sealed is Void) && !(plain is Absent) <==> shown is PlainMarked,
        shown is SealedDespitePlain <==> on && sealed is Open && plain is Newer,
        shown is Locked ==> plain is Absent,
        shown is PlainWhileLocked ==> !(plain is Absent),
{
    match (on, sealed, plain) {
        (true, Sealed::Open, Plain::Newer) => Shown::SealedDespitePlain,
        (true, Sealed::Open, _) => Shown::Sealed,
        (true, Sealed::Locked, Plain::Absent) => Shown::Locked,
        (true, Sealed::Locked, _) => Shown::PlainWhileLocked,
        (_, _, Plain::Absent) => Shown::Nothing,
        (false, _, _) => Shown::Plain,
        (true, Sealed::Absent | Sealed::Void, _) => Shown::PlainMarked,
    }
}

/// Decides how many milliseconds to wait before the homeserver is asked for a
/// room's encrypted state, from when it was last asked, if it was, on a clock
/// that starts with the account.
///
/// ES-8: not at all the first time and a minute after the last; else for what
/// is left of that minute. ES-9: no precondition and no panic.
pub fn wait_to_ask(asked: Option<u64>, now: u64) -> (wait: u64)
    ensures
        wait == spec_wait_to_ask(asked, now),
        wait <= ASK_EVERY_MS,
        asked is None ==> wait == 0,
        // ES-8. After the wait a minute has passed, and not much more.
        (asked matches Some(at) && at <= now) ==> now + wait >= asked->0 + 60_000 && (wait > 0
            ==> now + wait == asked->0 + 60_000),
{
    match asked {
        None => 0,
        Some(at) => if now < at {
            ASK_EVERY_MS
        } else {
            ASK_EVERY_MS.saturating_sub(now - at)
        },
    }
}

/// ES-5. Whether an event of type `kind` leaves plain in every room.
fn sent_plain(kind: &str) -> (plain: bool)
    ensures
        plain == spec_sent_plain(kind@),
{
    stays_plain(kind) || same_text(kind, "m.space.child") || same_text(kind, "m.space.parent")
        || same_text(kind, "m.room.server_acl") || same_text(kind, "m.room.policy") || same_text(
        kind,
        "m.room.canonical_alias",
    ) || same_text(kind, "m.room.tombstone")
}

/// Decides in which form a state event of type `kind` leaves for a room, from
/// whether the room's state is encrypted ([`turned_on`]), if that is known,
/// and whether the library can encrypt it now.
///
/// ES-5: in a room whose state is encrypted nothing but the types a homeserver
/// acts on leaves as it is: what can't be encrypted isn't sent. So it is while
/// nobody knows yet. In any other room everything leaves as it is. ES-9: no
/// precondition and no panic.
pub fn sending(kind: &str, on: Option<bool>, can_seal: bool) -> (sending: Sending)
    ensures
        sending == spec_sending(kind@, on, can_seal),
        on == Some(false) ==> sending is Plain,
        // ES-5. What never leaves in the clear, nor before it is known.
        on != Some(false) && (kind@ == "m.room.name"@ || kind@ == "m.room.topic"@ || kind@
            == "m.room.avatar"@ || kind@ == "m.room.pinned_events"@) ==> !(sending is Plain),
        // ES-5. What a homeserver couldn't use otherwise.
        spec_stays_plain(kind@) || kind@ == "m.space.child"@ || kind@ == "m.space.parent"@ || kind@
            == "m.room.server_acl"@ || kind@ == "m.room.policy"@ || kind@
            == "m.room.canonical_alias"@ || kind@ == "m.room.tombstone"@ ==> sending is Plain,
        sending is Sealed ==> on == Some(true) && can_seal,
        sending is Refused ==> on is None || !can_seal,
{
    if matches!(on, Some(false)) || sent_plain(kind) {
        Sending::Plain
    } else if matches!(on, Some(true)) && can_seal {
        Sending::Sealed
    } else {
        Sending::Refused
    }
}

/// Decides whether the value a room has of a state is sent again, encrypted,
/// so that newer members get its key. `may_change` is whether the account may
/// change it.
///
/// ES-6: every value that belongs encrypted, that the account can read and
/// may change; a plain one too, which that encrypts, but for a picture. An
/// encrypted value that can't be read is left alone, and so is one that was
/// deleted, so that no older plain one takes its place. ES-9: no precondition
/// and no panic.
pub fn resending(kind: &str, on: bool, sealed: Sealed, plain: Plain, may_change: bool) -> (r:
    Resending)
    ensures
        r == spec_resending(kind@, on, sealed, plain, may_change),
        r is Again <==> on && may_change && !spec_sent_plain(kind@) && (sealed is Open || (
        sealed is Absent && !(plain is Absent) && kind@ != "m.room.avatar"@)),
        // ES-6. What is sent again leaves encrypted or not at all.
        r is Again ==> spec_sending(kind@, Some(on), true) is Sealed && spec_sending(
            kind@,
            Some(on),
            false,
        ) is Refused,
        // ES-6. What is sent again is what the room shows.
        r is Again ==> ({
            let shown = spec_shown(on, sealed, plain);
            shown is Sealed || shown is SealedDespitePlain || shown is PlainMarked
        }),
        sealed is Locked ==> !(r is Again || r is Nothing || r is Picture),
        r is Picture ==> kind@ == "m.room.avatar"@ && sealed is Absent,
        r is NotAllowed ==> !may_change,
{
    if !on || sent_plain(kind) {
        return Resending::NotEncrypted;
    }
    match (sealed, plain) {
        (Sealed::Void, _) | (Sealed::Absent, Plain::Absent) => Resending::Nothing,
        (Sealed::Absent, _) if same_text(kind, "m.room.avatar") => Resending::Picture,
        _ if !may_change => Resending::NotAllowed,
        (Sealed::Locked, _) => Resending::Locked,
        (Sealed::Open | Sealed::Absent, _) => Resending::Again,
    }
}

/// Decides whether the one who invited somebody sends the room's encrypted
/// state again for them now. `keys_sent` is whether the keys of the shared
/// history went with the invitation, and `joined` whether the one invited has
/// joined. `acts` is whether the user does something in the room themself at
/// this moment: the invitation, or a message. `at_once` is the setting that
/// has Kyubi answer a join by itself.
///
/// ES-7: never where the state isn't encrypted or its keys went along, which
/// they do only where the history is shared. Else as soon as the one invited
/// can get a room's new key, which in a room whose history starts with the
/// join is once they joined; but only while the user acts, unless `at_once`:
/// what is sent by itself tells everybody that the user is online. ES-9: no
/// precondition and no panic.
#[expect(clippy::fn_params_excessive_bools, reason = "independent facts, named where it is called")]
pub fn after_invite(
    on: bool,
    keys_sent: bool,
    history: History,
    joined: bool,
    acts: bool,
    at_once: bool,
) -> (r: AfterInvite)
    ensures
        r == spec_after_invite(on, keys_sent, history, joined, acts, at_once),
        // ES-7. Nothing tells that the user is online by itself.
        r is Now ==> acts || at_once,
        // ES-7. The state would else come before its reader can have a key.
        r is Now ==> on && (joined || !(history is Joined)),
        // ES-7. Whoever joined without the keys gets them with the user's
        // next message.
        on && joined && !keys_sent && acts ==> r is Now,
        // ES-7. Only the keys of a shared history can go with an invitation.
        on && (!keys_sent || !(history is Shared)) ==> !(r is Never),
        !on ==> r is Never,
{
    if !on || (keys_sent && matches!(history, History::Shared)) {
        AfterInvite::Never
    } else if (joined || !matches!(history, History::Joined)) && (acts || at_once) {
        AfterInvite::Now
    } else {
        AfterInvite::Later
    }
}

/// ES-2. Events in values: a room's name; a widget with colons in its state
/// key; a name in an event that says it is a topic; a name that says it is a
/// widget's, by its state key alone; a member; a name that somebody else
/// encrypted; and one with nothing of a state inside.
pub proof fn lemma_es2_events_in_values()
    ensures
        ({
            let name = Some(("m.room.name"@, ""@));
            let topic = Some(("m.room.topic"@, ""@));
            let member = Some(("m.room.member"@, "@a:b"@));
            let widget = Some(("a.b"@, "c:d"@));
            &&& spec_reading(true, name, name) is Taken
            &&& spec_reading(true, widget, widget) is Taken
            &&& spec_reading(true, topic, name) is OtherState
            &&& spec_reading(true, Some(("m.room.name"@, "c"@)), name) is OtherState
            &&& spec_reading(true, None, name) is OtherState
            &&& spec_reading(true, member, member) is StaysPlain
            &&& spec_reading(true, name, member) is OtherState
            &&& spec_reading(false, name, name) is OtherSender
            &&& spec_reading(true, name, None) is NotState
        }),
{
}

/// ES-1, ES-5. The names, topics, pictures and pins that are taken from inside
/// an encrypted event leave encrypted from Kyubi too, and a room's address in
/// either way of writing it is the homeserver's to read.
pub proof fn lemma_es5_what_is_read_is_sent_encrypted(kind: Seq<char>, key: Seq<char>)
    requires
        kind == "m.room.name"@ || kind == "m.room.topic"@ || kind == "m.room.avatar"@ || kind
            == "m.room.pinned_events"@,
    ensures
        spec_reading(true, Some((kind, key)), Some((kind, key))) is Taken,
        spec_sending(kind, Some(true), true) is Sealed,
        spec_sending(kind, Some(true), false) is Refused,
        spec_sending(kind, None, true) is Refused,
        spec_sending("m.room.canonical_alias"@, Some(true), true) is Plain,
{
}

} // verus!
