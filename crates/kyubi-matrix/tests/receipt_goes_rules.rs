// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a read receipt goes (SA-9), for `kyubi_core::send::receipt_goes`.
//!
//! Every answer of the setting is tried with every answer of the gate. What is
//! expected is written out from the prose of SA-9 in `docs/verification.md`
//! and of D522 in `docs/architecture.md`. The author read that prose and the
//! public signatures, and had not read the specification functions or the
//! code (D77).

use std::iter;

use kyubi_core::send::{ReceiptGoes, ReceiptRead, ReceiptSetting, receipt_goes};
use kyubi_core::wrong_account::{ActAnswer, ActRefusal};

/// One row: what the setting gave, what the gate answered, where the receipt goes.
type Row = (ReceiptRead, ActAnswer, ReceiptGoes);

/// The setting was read as `none`.
const SET_NONE: ReceiptRead = ReceiptRead::Value(ReceiptSetting::None);
/// The setting was read as `private`.
const SET_PRIVATE: ReceiptRead = ReceiptRead::Value(ReceiptSetting::Private);
/// The setting was read as `public`.
const SET_PUBLIC: ReceiptRead = ReceiptRead::Value(ReceiptSetting::Public);
/// The gate refuses since the room is read-only.
const READ_ONLY: ActAnswer = ActAnswer::Refused(ActRefusal::ReadOnly);
/// The gate refuses since it could not read its own setting.
const UNREAD: ActAnswer = ActAnswer::Refused(ActRefusal::Unread);

/// What the prose says of each pair, one row for each.
const EXPECTED: [Row; 25] = [
    // `none` covers every receipt, and a gate leaves it as it is.
    (SET_NONE, ActAnswer::Allowed, ReceiptGoes::Nowhere),
    (SET_NONE, ActAnswer::Private, ReceiptGoes::Nowhere),
    (SET_NONE, ActAnswer::Withheld, ReceiptGoes::Nowhere),
    (SET_NONE, READ_ONLY, ReceiptGoes::Nowhere),
    (SET_NONE, UNREAD, ReceiptGoes::Nowhere),
    // `private` is private, unless the act is not done at all.
    (SET_PRIVATE, ActAnswer::Allowed, ReceiptGoes::Private),
    (SET_PRIVATE, ActAnswer::Private, ReceiptGoes::Private),
    (SET_PRIVATE, ActAnswer::Withheld, ReceiptGoes::Nowhere),
    (SET_PRIVATE, READ_ONLY, ReceiptGoes::Nowhere),
    (SET_PRIVATE, UNREAD, ReceiptGoes::Nowhere),
    // `public` is public where allowed, and private in a read-only room.
    (SET_PUBLIC, ActAnswer::Allowed, ReceiptGoes::Public),
    (SET_PUBLIC, ActAnswer::Private, ReceiptGoes::Private),
    (SET_PUBLIC, ActAnswer::Withheld, ReceiptGoes::Nowhere),
    (SET_PUBLIC, READ_ONLY, ReceiptGoes::Nowhere),
    (SET_PUBLIC, UNREAD, ReceiptGoes::Nowhere),
    // What cannot be read counts as `none`.
    (
        ReceiptRead::Failed,
        ActAnswer::Allowed,
        ReceiptGoes::Nowhere,
    ),
    (
        ReceiptRead::Failed,
        ActAnswer::Private,
        ReceiptGoes::Nowhere,
    ),
    (
        ReceiptRead::Failed,
        ActAnswer::Withheld,
        ReceiptGoes::Nowhere,
    ),
    (ReceiptRead::Failed, READ_ONLY, ReceiptGoes::Nowhere),
    (ReceiptRead::Failed, UNREAD, ReceiptGoes::Nowhere),
    // So does a setting with no route to it.
    (
        ReceiptRead::Absent,
        ActAnswer::Allowed,
        ReceiptGoes::Nowhere,
    ),
    (
        ReceiptRead::Absent,
        ActAnswer::Private,
        ReceiptGoes::Nowhere,
    ),
    (
        ReceiptRead::Absent,
        ActAnswer::Withheld,
        ReceiptGoes::Nowhere,
    ),
    (ReceiptRead::Absent, READ_ONLY, ReceiptGoes::Nowhere),
    (ReceiptRead::Absent, UNREAD, ReceiptGoes::Nowhere),
];

/// The value after this one. A new value breaks the build here.
fn setting_after(setting: ReceiptSetting) -> Option<ReceiptSetting> {
    match setting {
        ReceiptSetting::None => Some(ReceiptSetting::Private),
        ReceiptSetting::Private => Some(ReceiptSetting::Public),
        ReceiptSetting::Public => None,
    }
}

/// The read after this one. A new kind of read breaks the build here.
fn read_after(read: ReceiptRead) -> Option<ReceiptRead> {
    match read {
        ReceiptRead::Value(setting) => {
            Some(setting_after(setting).map_or(ReceiptRead::Failed, ReceiptRead::Value))
        }
        ReceiptRead::Failed => Some(ReceiptRead::Absent),
        ReceiptRead::Absent => None,
    }
}

/// The reason after this one. A new reason breaks the build here.
fn refusal_after(refusal: ActRefusal) -> Option<ActRefusal> {
    match refusal {
        ActRefusal::ReadOnly => Some(ActRefusal::Unread),
        ActRefusal::Unread => None,
    }
}

/// The gate's answer after this one. A new answer breaks the build here.
fn act_after(act: ActAnswer) -> Option<ActAnswer> {
    match act {
        ActAnswer::Allowed => Some(ActAnswer::Private),
        ActAnswer::Private => Some(ActAnswer::Withheld),
        ActAnswer::Withheld => Some(READ_ONLY),
        ActAnswer::Refused(refusal) => refusal_after(refusal).map(ActAnswer::Refused),
    }
}

/// Everything that reading the setting can give.
fn all_reads() -> Vec<ReceiptRead> {
    iter::successors(Some(SET_NONE), |&read| read_after(read)).collect()
}

/// Everything that the gate can answer.
fn all_acts() -> Vec<ActAnswer> {
    iter::successors(Some(ActAnswer::Allowed), |&act| act_after(act)).collect()
}

/// A name of a read, for a failure's message.
fn read_name(read: ReceiptRead) -> &'static str {
    match read {
        SET_NONE => "none",
        SET_PRIVATE => "private",
        SET_PUBLIC => "public",
        ReceiptRead::Failed => "failed",
        ReceiptRead::Absent => "absent",
    }
}

/// A name of a gate's answer, for a failure's message.
fn act_name(act: ActAnswer) -> &'static str {
    match act {
        ActAnswer::Allowed => "allowed",
        ActAnswer::Private => "private",
        ActAnswer::Withheld => "withheld",
        READ_ONLY => "refused as read-only",
        UNREAD => "refused as unread",
    }
}

/// A name of an answer, for a failure's message.
fn goes_name(goes: ReceiptGoes) -> &'static str {
    match goes {
        ReceiptGoes::Nowhere => "nowhere",
        ReceiptGoes::Private => "private",
        ReceiptGoes::Public => "public",
    }
}

/// How much an answer gives away: nothing, to the server, to the room.
fn told(goes: ReceiptGoes) -> u8 {
    match goes {
        ReceiptGoes::Nowhere => 0,
        ReceiptGoes::Private => 1,
        ReceiptGoes::Public => 2,
    }
}

/// How much a setting lets out. What was not read is as safe as `none`.
fn let_out(read: ReceiptRead) -> u8 {
    match read {
        SET_NONE | ReceiptRead::Failed | ReceiptRead::Absent => 0,
        SET_PRIVATE => 1,
        SET_PUBLIC => 2,
    }
}

/// How much the gate lets through.
fn let_through(act: ActAnswer) -> u8 {
    match act {
        ActAnswer::Withheld | ActAnswer::Refused(_) => 0,
        ActAnswer::Private => 1,
        ActAnswer::Allowed => 2,
    }
}

/// Where the rows say that a receipt goes. There must be one row for the pair.
fn expected(read: ReceiptRead, act: ActAnswer) -> ReceiptGoes {
    let mut rows = EXPECTED.iter().filter(|row| row.0 == read && row.1 == act);
    let row = rows.next().expect("every pair has a row");
    assert!(
        rows.next().is_none(),
        "two rows: {} under {}",
        read_name(read),
        act_name(act)
    );
    row.2
}

/// SA-9: each pair gives what the prose says of it.
#[test]
fn a_receipt_goes_where_the_setting_and_the_gate_say() {
    let mut tried = 0;
    for read in all_reads() {
        for act in all_acts() {
            let (found, wanted) = (receipt_goes(read, act), expected(read, act));
            assert!(
                found == wanted,
                "setting {}, gate {}: goes {}, not {}",
                read_name(read),
                act_name(act),
                goes_name(found),
                goes_name(wanted),
            );
            tried += 1;
        }
    }
    assert_eq!(tried, EXPECTED.len(), "a pair was left out");
}

/// SA-9: a safer setting never sends more, and nor does a stricter gate.
#[test]
fn a_safer_setting_or_a_stricter_gate_never_sends_more() {
    for (read, act) in pairs() {
        let more = told(receipt_goes(read, act));
        for (safer, stricter) in pairs() {
            if let_out(safer) <= let_out(read) && let_through(stricter) <= let_through(act) {
                assert!(
                    told(receipt_goes(safer, stricter)) <= more,
                    "setting {} and gate {} send more than setting {} and gate {}",
                    read_name(safer),
                    act_name(stricter),
                    read_name(read),
                    act_name(act),
                );
            }
        }
    }
}

/// D522: a setting that was not read is the same as `none`, under every gate.
#[test]
fn what_cannot_be_read_counts_as_none() {
    for act in all_acts() {
        for read in [ReceiptRead::Failed, ReceiptRead::Absent] {
            assert!(
                receipt_goes(read, act) == receipt_goes(SET_NONE, act),
                "setting {}, gate {}",
                read_name(read),
                act_name(act),
            );
        }
    }
}

/// Every read with every answer of the gate.
fn pairs() -> impl Iterator<Item = (ReceiptRead, ActAnswer)> {
    all_reads()
        .into_iter()
        .flat_map(|read| all_acts().into_iter().map(move |act| (read, act)))
}
