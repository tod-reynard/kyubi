// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::own_member`, which says whether the
//! account's own member event is written and what goes along (component 182
//! of verification.md, OM-1 to OM-6; D77), kept here because the verified
//! core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by the session that built the two commands, which wrote neither
//! the spec nor the proof, from D469 and the prose of section 182. What the
//! commands send of all this is tested in `own_member.rs`. Tested here,
//! verified in `kyubi-core`.

use kyubi_core::own_member::{Refusal, Step, Wanted, Which, carries, step};
use kyubi_core::room_list::Membership;

const NAME: &str = "Ada";

/// Every membership, and none. The match has no wildcard, so that a new one
/// stops the build here.
fn memberships() -> Vec<(Option<Membership>, bool)> {
    let all = [
        Membership::Joined,
        Membership::Left,
        Membership::Invited,
        Membership::Knocked,
        Membership::Banned,
    ];
    let known = all.map(|membership| {
        let member = match membership {
            Membership::Joined => true,
            Membership::Left | Membership::Invited | Membership::Knocked | Membership::Banned => {
                false
            }
        };
        (Some(membership), member)
    });
    known.into_iter().chain([(None, false)]).collect()
}

/// Texts that are empty, blank, the name, and not quite the name. The last
/// blank is a no-break space, which is a text like any other.
const TEXTS: [&str; 10] = [
    "",
    " ",
    "\t \r\n\u{c}",
    NAME,
    "ada",
    "Ada ",
    " Ada",
    "A",
    "\u{e4}da",
    "\u{a0}",
];

/// Whether a text has nothing in it but the whitespace of ASCII.
fn is_blank(text: &str) -> bool {
    let rest = text.trim_matches([' ', '\t', '\n', '\u{c}', '\r']);
    rest.is_empty()
}

/// What the field is to hold afterwards; none for no field.
fn target<'a>(wanted: &Wanted<'a>) -> Option<&'a str> {
    match wanted {
        Wanted::This(text) => Some(text),
        Wanted::AccountOwn(own) => own.filter(|own| !own.is_empty()),
    }
}

/// OM-1 to OM-4, for every membership, field and wish: only a member writes,
/// a blank text is refused, and what is written is what was asked for, where
/// it is not there yet.
#[test]
fn a_step_is_what_the_design_says() {
    let fields: Vec<Option<&str>> = TEXTS.into_iter().map(Some).chain([None]).collect();
    let mut wishes: Vec<Wanted<'_>> = TEXTS.into_iter().map(Wanted::This).collect();
    wishes.extend(fields.iter().copied().map(Wanted::AccountOwn));
    let mut met = [0_usize; 5];
    for (membership, member) in memberships() {
        for now in &fields {
            for wanted in &wishes {
                let here = now.filter(|now| !now.is_empty());
                let (kind, expected) = match wanted {
                    _ if !member => (0, Step::Refused(Refusal::NotJoined)),
                    Wanted::This(text) if is_blank(text) => (1, Step::Refused(Refusal::Blank)),
                    _ if here == target(wanted) => (2, Step::Same),
                    _ if target(wanted).is_none() => (3, Step::Write(None)),
                    _ => (4, Step::Write(target(wanted))),
                };
                met[kind] += 1;
                assert_eq!(
                    step(membership, *now, *wanted),
                    expected,
                    "{membership:?}, {now:?}, {wanted:?}"
                );
            }
        }
    }
    assert!(met.iter().all(|times| *times > 0), "{met:?}");
}

/// OM-5: the fields that the specification has for `m.room.member`, some
/// it does not have, and names that are nearly one of them.
#[test]
fn only_the_fields_of_the_join_and_the_changed_one_stay_behind() {
    let left = [
        "membership",
        "join_authorised_via_users_server",
        "reason",
        "third_party_invite",
    ];
    let along = [
        "is_direct",
        "org.example.field",
        "",
        "Displayname",
        "displayname ",
        "avatar",
        "avatar_url_",
        "reasons",
        "member",
    ];
    for (which, own, other) in [
        (Which::Name, "displayname", "avatar_url"),
        (Which::Picture, "avatar_url", "displayname"),
    ] {
        for key in left.into_iter().chain([own]) {
            assert!(!carries(which, key), "{which:?} {key:?}");
        }
        for key in along.into_iter().chain([other]) {
            assert!(carries(which, key), "{which:?} {key:?}");
        }
    }
}
