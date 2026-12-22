// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of a space child's parent that does not come from the
//! specification (RL-21, RL-22, [D77](../../../docs/architecture.md#decision-records)),
//! written by neither Verus role: `kyubi_core::room_list::parent_offered`
//! and `space_add_permit` over a table of reports of the child room and
//! both choices of the add dialog, against the owner's answer to Q146
//! written here as code. The expected values come from that answer in
//! open-questions.md, D81 and features-and-mscs.md's "Spaces" and "Creators
//! have unlimited power (MSC4289)".
//!
//! Since 2026-12-22 (D381) also against two readings of Q285: an add that
//! asks for a parent it may not send is refused whole (1), and a child room
//! that gives no level for `m.space.parent`, which the actor reports as the
//! highest level, offers nothing to an account below it (3). The actor's
//! part (an add sends one state event, or two with the option) is in
//! `space_edits.rs`.

use std::iter::successors;

use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{AddRefusal, EditorFacts, ParentAsk, parent_offered, space_add_permit};

/// The account the add is sent through.
const ME: u32 = 1;
/// Another local account of the profile.
const OTHER: u32 = 2;
/// The space and the child room, as interned room identities.
const SPACE: u64 = 7;
const CHILD: u64 = 11;
/// The level the child room's power levels give for `m.space.parent`.
const PARENT_LEVEL: i64 = 50;

/// The choice after `ask` in the add dialog. A match with no wildcard, so
/// that a choice added to the core fails to build here until the list
/// takes it.
fn next_ask(ask: ParentAsk) -> Option<ParentAsk> {
    match ask {
        ParentAsk::ChildOnly => Some(ParentAsk::Canonical),
        ParentAsk::Canonical => None,
    }
}

fn asks() -> Vec<ParentAsk> {
    successors(Some(ParentAsk::ChildOnly), |a| next_ask(*a)).collect()
}

/// What account `raw` reports of the child room.
fn report(raw: u32, joined: bool, power: i64) -> EditorFacts {
    EditorFacts {
        account: AcctRef::new(raw),
        joined,
        power,
        required: PARENT_LEVEL,
        creators_unlimited: false,
        is_creator: false,
    }
}

/// A creator's report of the child room, of a room version that does or
/// does not give creators unlimited power.
fn creator(power: i64, joined: bool, creators_unlimited: bool) -> EditorFacts {
    EditorFacts {
        creators_unlimited,
        is_creator: true,
        ..report(ME, joined, power)
    }
}

/// The reports of the child room, each with whether the answer to Q146
/// offers the option for it: "The option is offered only where the
/// account's level in the child room allows that event, and the core
/// decides it: the permit names the second event and the child room,
/// checked like the first", the first being the space edit's check (RL-7):
/// a joined account whose power level reaches the level the event needs,
/// and a creator of a room whose version gives creators "power above every
/// number" (features-and-mscs.md, MSC4289).
fn table() -> Vec<(&'static str, Option<EditorFacts>, bool)> {
    vec![
        // Nothing reported of the child room: its level is not known.
        ("no report", None, false),
        // "the account's level": another account's report says nothing of
        // the account the add is sent through.
        ("another account's", Some(report(OTHER, true, 100)), false),
        // An account that has not joined the room cannot send its state.
        ("not joined", Some(report(ME, false, 100)), false),
        (
            "a level below",
            Some(report(ME, true, PARENT_LEVEL - 1)),
            false,
        ),
        ("at the level", Some(report(ME, true, PARENT_LEVEL)), true),
        ("above the level", Some(report(ME, true, 100)), true),
        (
            "a creator with unlimited power",
            Some(creator(0, true, true)),
            true,
        ),
        (
            "a creator with unlimited power who left",
            Some(creator(0, false, true)),
            false,
        ),
        // A room of an older version: a creator holds the power the power
        // levels give it.
        (
            "a creator without unlimited power, below",
            Some(creator(0, true, false)),
            false,
        ),
        (
            "a creator without unlimited power, at the level",
            Some(creator(PARENT_LEVEL, true, false)),
            true,
        ),
        (
            "unlimited power for creators, not a creator",
            Some(EditorFacts {
                creators_unlimited: true,
                ..report(ME, true, 0)
            }),
            false,
        ),
        // A room that gives no level for the event asks for the highest
        // (Q285 (3)), which no number of the power levels passes.
        (
            "no level for the event",
            Some(EditorFacts {
                required: i64::MAX,
                ..report(ME, true, 100)
            }),
            false,
        ),
    ]
}

/// RL-21: the dialog's option over every report of the table.
#[test]
fn rl21_the_option_is_offered_where_the_account_may_send_the_parent() {
    let mut offered = 0_u32;
    for (case, in_child, expected) in table() {
        assert_eq!(
            parent_offered(in_child, AcctRef::new(ME)),
            expected,
            "{case}: {in_child:?}"
        );
        offered += u32::from(expected);
    }
    assert_eq!(offered, 4);
}

/// RL-22: the add's permit over every report of the table, both choices of
/// the dialog, and a space the account may and may not edit.
#[test]
fn rl22_the_permit_names_the_parent_only_when_asked_and_allowed() {
    // The space's candidates: the account at the level `m.space.child`
    // needs, or below it (RL-7, RL-15).
    let editor = EditorFacts {
        required: 50,
        ..report(ME, true, 100)
    };
    let below = EditorFacts { power: 0, ..editor };
    let mut issued = 0_u32;
    for (case, in_child, offered) in table() {
        for ask in asks() {
            // The space's edit refused: nothing is added, whatever was asked
            // of the parent. Where the parent is unasked or allowed, the
            // space's refusal is the only reason; where it was asked and is
            // not allowed either, the test does not choose between the two.
            for candidates in [vec![below], vec![], vec![report(OTHER, true, 100)]] {
                let r =
                    space_add_permit(SPACE, &candidates, AcctRef::new(ME), CHILD, in_child, ask);
                let case = format!("{case}, {ask:?}, {candidates:?}: {r:?}");
                if ask == ParentAsk::Canonical && !offered {
                    assert!(r.is_err(), "{case}");
                } else {
                    assert!(matches!(r, Err(AddRefusal::Space)), "{case}");
                }
            }
            let r = space_add_permit(SPACE, &[editor], AcctRef::new(ME), CHILD, in_child, ask);
            match ask {
                // "adding a room to a space sends only `m.space.child`,
                // unless the user ticks an option in the add dialog":
                // whatever the account may do in the child room.
                ParentAsk::ChildOnly => {
                    let permit = r.expect("the space's edit is allowed");
                    assert_eq!(permit.account(), AcctRef::new(ME), "{case}");
                    assert_eq!((permit.space(), permit.child()), (SPACE, CHILD));
                    assert!(!permit.parent(), "{case}: the parent unasked");
                    issued += 1;
                }
                // The option ticked "also writes the child room's
                // `m.space.parent` with `canonical: true`", where the
                // account's level allows it.
                ParentAsk::Canonical if offered => {
                    let permit = r.expect("the space's edit and the parent allowed");
                    assert_eq!(permit.account(), AcctRef::new(ME), "{case}");
                    assert_eq!((permit.space(), permit.child()), (SPACE, CHILD));
                    assert!(permit.parent(), "{case}: the parent asked and allowed");
                    issued += 1;
                }
                // Asked where the account may not send it: the add is
                // refused whole, for that reason (Q285 (1)).
                ParentAsk::Canonical => {
                    assert!(
                        matches!(r, Err(AddRefusal::Parent)),
                        "{case}: a parent the account may not send: {r:?}"
                    );
                }
            }
        }
    }
    // Every report with the option unticked, and the four that offer it.
    assert_eq!(issued, 12 + 4);
}
