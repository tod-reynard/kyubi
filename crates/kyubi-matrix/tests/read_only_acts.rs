// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of what an account may do where it only reads
//! (`kyubi_core::wrong_account::act_check`, WA-1 to WA-4; component 102;
//! [verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! It is written from
//! [D350](../../../docs/architecture.md#decision-records) alone, by somebody
//! who did not read the module's specification functions (D77). Every act is
//! held against every read of `writing.composer.read_only`, and each list is built
//! through a `match` with no wildcard, so an act or a read added later does
//! not compile until somebody says here what D350 wants of it.

use kyubi_core::send::PrivacyRead;
use kyubi_core::wrong_account::{Act, ActAnswer, ActRefusal, act_check};

/// The act after `act`, or none after the last.
fn act_after(act: Act) -> Option<Act> {
    Some(match act {
        Act::Message => Act::Reaction,
        Act::Reaction => Act::Poll,
        Act::Poll => Act::Pin,
        Act::Pin => Act::Invite,
        Act::Invite => Act::SpaceEdit,
        Act::SpaceEdit => Act::NewRoom,
        Act::NewRoom => Act::Join,
        Act::Join => Act::Leave,
        Act::Leave => Act::Report,
        Act::Report => Act::Verify,
        Act::Verify => Act::ReadReceipt,
        Act::ReadReceipt => Act::Typing,
        Act::Typing => return None,
    })
}

/// The read after `read`, or none after the last.
fn read_after(read: PrivacyRead) -> Option<PrivacyRead> {
    Some(match read {
        PrivacyRead::Value(true) => PrivacyRead::Value(false),
        PrivacyRead::Value(false) => PrivacyRead::Failed,
        PrivacyRead::Failed => PrivacyRead::Absent,
        PrivacyRead::Absent => return None,
    })
}

/// How an act is named when a case fails.
fn act_name(act: Act) -> &'static str {
    match act {
        Act::Message => "message",
        Act::Reaction => "reaction",
        Act::Poll => "poll",
        Act::Pin => "pin",
        Act::Invite => "invitation",
        Act::SpaceEdit => "space's list of rooms",
        Act::NewRoom => "new room",
        Act::Join => "join",
        Act::Leave => "leave",
        Act::Report => "report",
        Act::Verify => "verification",
        Act::ReadReceipt => "read receipt",
        Act::Typing => "typing notice",
    }
}

/// How a read is named when a case fails.
fn name(read: PrivacyRead) -> &'static str {
    match read {
        PrivacyRead::Value(true) => "on",
        PrivacyRead::Value(false) => "off",
        PrivacyRead::Failed => "not read",
        PrivacyRead::Absent => "no settings",
    }
}

/// What D350 says of an act where the setting is on.
#[derive(Clone, Copy)]
enum Fate {
    /// "Refused are ...".
    Refused,
    /// "a read receipt goes out private".
    Private,
    /// "A typing notice is not sent".
    NotSent,
    /// "What stays possible".
    Stays,
}

/// D350, "What it means" and "What stays possible".
fn fate(act: Act) -> Fate {
    match act {
        // "Refused are messages, replies, reactions, attachments, polls and
        // votes, pins, invitations, changes to a space's list of rooms, and
        // making a room or a direct chat."
        Act::Message
        | Act::Reaction
        | Act::Poll
        | Act::Pin
        | Act::Invite
        | Act::SpaceEdit
        | Act::NewRoom => Fate::Refused,
        // "Joining and leaving ...; reporting ...; verifying a device or a
        // person".
        Act::Join | Act::Leave | Act::Report | Act::Verify => Fate::Stays,
        Act::ReadReceipt => Fate::Private,
        Act::Typing => Fate::NotSent,
    }
}

/// The answer D350 wants for `act` where reading the setting gave `read`.
fn wanted(act: Act, read: PrivacyRead) -> ActAnswer {
    let why = match read {
        // "off by default". An actor with no settings has the default.
        PrivacyRead::Value(false) | PrivacyRead::Absent => return ActAnswer::Allowed,
        PrivacyRead::Value(true) => ActRefusal::ReadOnly,
        // "Unread fails closed. When the setting cannot be read, what others
        // would see is refused".
        PrivacyRead::Failed => ActRefusal::Unread,
    };
    match fate(act) {
        Fate::Refused => ActAnswer::Refused(why),
        Fate::Private => ActAnswer::Private,
        Fate::NotSent => ActAnswer::Withheld,
        Fate::Stays => ActAnswer::Allowed,
    }
}

/// An answer in words, for the message of a case that fails.
fn say(answer: ActAnswer) -> &'static str {
    match answer {
        ActAnswer::Allowed => "allowed",
        ActAnswer::Private => "private",
        ActAnswer::Withheld => "withheld",
        ActAnswer::Refused(ActRefusal::ReadOnly) => "refused: read-only",
        ActAnswer::Refused(ActRefusal::Unread) => "refused: not read",
    }
}

/// Every act under every read of `writing.composer.read_only`, against D350.
#[test]
fn every_act_under_every_read_of_the_setting() {
    let acts: Vec<Act> = std::iter::successors(Some(Act::Message), |act| act_after(*act)).collect();
    let reads: Vec<PrivacyRead> =
        std::iter::successors(Some(PrivacyRead::Value(true)), |read| read_after(*read)).collect();
    assert_eq!((acts.len(), reads.len()), (13, 4));
    let mut wrong = Vec::new();
    for act in acts {
        for read in &reads {
            let (got, want) = (say(act_check(act, *read)), say(wanted(act, *read)));
            if got != want {
                wrong.push(format!(
                    "{}, setting {}: {got}, not {want}",
                    act_name(act),
                    name(*read)
                ));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}
