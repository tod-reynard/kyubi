// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How all devices of a person are blocked at once, those they add later too
//! (D1301).
//!
//! Component 218 of [verification.md](../../../docs/verification.md),
//! properties PB-1 to PB-6.
//!
//! [`person_button`] says what the one button of a person's devices does,
//! [`offers_block`] for whom the warning about a changed identity offers the
//! block, and [`settled_by_block`] whether that answer still fits and what
//! settles the change once the block is stored. The block of one device is
//! [`block_button`](crate::person::block_button)'s, and the other answers to
//! the warning are [`settle`](crate::identity_change::settle)'s.
use crate::identity_change::{Answer, Seen, Settlement, Standing, settle};
#[cfg(verus_only)]
use crate::identity_change::{
    IdentityFacts, lemma_ck6_what_an_answer_leads_to, spec_after_remember, spec_after_sdk_withdraw,
    spec_after_writing, spec_settled, spec_standing,
};
#[cfg(verus_only)]
use crate::person::spec_block_button;
use crate::person::{BlockAct, Local, PersonDevice, Trust, block_button};
use vstd::prelude::*;

verus! {

/// PB-1 and PB-2. What the button for all devices of a person does: nothing
/// for the account's own user, lift the block the account has set, and else
/// set one, unless the person is the user of an account that stands in the
/// profile.
pub closed spec fn spec_person_button(
    own_user: bool,
    accounts: Seq<Local>,
    blocked: bool,
) -> Option<BlockAct> {
    if own_user {
        None
    } else if blocked {
        Some(BlockAct::Lift)
    } else if exists|i: int|
        0 <= i < accounts.len() && !(#[trigger] accounts[i]).gone && accounts[i].itself {
        None
    } else {
        Some(BlockAct::Set)
    }
}

/// PB-1 and PB-2. A device of a person, blocked where they are, and with
/// nothing else to say of it.
pub open spec fn spec_device_of(own_user: bool, blocked: bool) -> PersonDevice {
    PersonDevice {
        this: false,
        own_user,
        signed: false,
        verified: false,
        trust: if blocked {
            Trust::Blocked
        } else {
            Trust::Unset
        },
        dehydrated: false,
    }
}

/// PB-3. Whether the warning about a person who stands so offers to block
/// them: their identity is another one than it was, and they are not the user
/// of an account that stands in the profile.
pub closed spec fn spec_offers_block(standing: Standing, accounts: Seq<Local>) -> bool {
    match standing {
        Standing::Reset | Standing::Broken => !exists|i: int|
            0 <= i < accounts.len() && !(#[trigger] accounts[i]).gone && accounts[i].itself,
        Standing::Lapsed | Standing::Fine => false,
    }
}

/// PB-4 and PB-5. What settles the change once the person is blocked: what the
/// answer that the warning has beside the block would do, "OK" for a reset and
/// "Go on without verifying" for a broken identity.
pub closed spec fn spec_settled_by_block(shown: Seen, now: Seen) -> Settlement {
    match shown.standing {
        Standing::Reset => spec_settled(Answer::Dismiss, shown, now),
        Standing::Broken => spec_settled(Answer::GoOn, shown, now),
        Standing::Lapsed | Standing::Fine => Settlement::Nothing,
    }
}

/// Decides whether the devices of a person have a button for all of them, and
/// what a press does. `own_user` says that the person is the account's own
/// user, `accounts` is the profile's, as
/// [`looked_through`](crate::person::looked_through) takes it, and `blocked`
/// whether the account blocks the person, whatever it does with single devices
/// of theirs.
///
/// - PB-1: it lifts the block exactly where the account blocks the person and
///   they are not its own user. The profile has no say in it: an account may
///   say only after the block was set that the person is its user.
/// - PB-2: it sets one exactly where the account does not block them, and they
///   are neither its own user nor that of an account that stands in the
///   profile. In every other case there is none.
/// - So asked with `blocked` false it says whether the person may be blocked
///   at all: exactly where the answer is [`BlockAct::Set`].
/// - PB-6: the function has no precondition and never panics.
pub fn person_button(own_user: bool, accounts: &[Local], blocked: bool) -> (button: Option<
    BlockAct,
>)
    ensures
        button == spec_person_button(own_user, accounts@, blocked),
        // PB-1.
        button == Some(BlockAct::Lift) <==> blocked && !own_user,
        // PB-2.
        button == Some(BlockAct::Set) <==> !blocked && !own_user && forall|i: int|
            0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]).gone || !accounts@[i].itself,
        // PB-1 and PB-2. As the button of one device of theirs (PV-30).
        button == spec_block_button(accounts@, spec_device_of(own_user, blocked)),
{
    let trust = if blocked {
        Trust::Blocked
    } else {
        Trust::Unset
    };
    let device = PersonDevice {
        this: false,
        own_user,
        signed: false,
        verified: false,
        trust,
        dehydrated: false,
    };
    let button = block_button(accounts, device);
    assert(button matches Some(act) ==> act is Set || act is Lift);
    button
}

/// Decides whether the answer that blocks covers this person, one of those the
/// warning is about. `accounts` is the profile's, as [`person_button`] takes
/// it. The warning has the answer where it covers anybody.
///
/// - PB-3: exactly where their identity was reset or is broken, and they are
///   not the user of an account that stands in the profile. Where a
///   verification has lapsed nothing changed on the person's side. That they
///   are blocked already makes no difference: the block then covers every
///   device again.
/// - PB-6: the function has no precondition and never panics.
pub fn offers_block(standing: Standing, accounts: &[Local]) -> (offers: bool)
    ensures
        offers == spec_offers_block(standing, accounts@),
        // PB-3.
        offers <==> (standing is Reset || standing is Broken) && forall|i: int|
            0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]).gone || !accounts@[i].itself,
{
    match standing {
        // Whom the button of a person who is not blocked would block.
        Standing::Reset
        | Standing::Broken => matches!(
            person_button(false, accounts, false),
            Some(BlockAct::Set)
        ),
        Standing::Lapsed | Standing::Fine => false,
    }
}

/// Decides what settles the change of a person's identity once they are
/// blocked, and so whether they are to be blocked at all: `shown` is what the
/// warning that the user answered was about, and `now` what the store holds.
///
/// [`Settlement::Nothing`] says that this answer does nothing. Asked before
/// the block is stored, it says that none is to be stored; asked after, that
/// the change is not settled.
///
/// - PB-4: a reset is remembered, as [`Answer::Dismiss`] does it, and the
///   verification of a broken person is taken back, as [`Answer::GoOn`] does.
/// - PB-5: nothing is done exactly where the key or the standing is another
///   one than was shown, or where it is neither a reset nor broken. So what
///   the warning offers does something as long as nothing moved.
/// - PB-6: the function has no precondition and never panics.
///
/// [`Answer::Dismiss`]: crate::identity_change::Answer::Dismiss
/// [`Answer::GoOn`]: crate::identity_change::Answer::GoOn
pub fn settled_by_block(shown: Seen, now: Seen) -> (does: Settlement)
    ensures
        does == spec_settled_by_block(shown, now),
        // PB-4. As the answer that stands beside the block in the warning (CK-6).
        shown.standing is Reset ==> does == spec_settled(Answer::Dismiss, shown, now),
        shown.standing is Broken ==> does == spec_settled(Answer::GoOn, shown, now),
        // PB-4. When each is done, and that nothing else is.
        does is Remember <==> shown.key == now.key && shown.standing is Reset
            && now.standing is Reset,
        does is Withdraw <==> shown.key == now.key && shown.standing is Broken
            && now.standing is Broken,
        !(does is Owe),
        // PB-5.
        does is Nothing <==> shown.key != now.key || shown.standing != now.standing
            || now.standing is Lapsed || now.standing is Fine,
        // PB-5 with PB-3. Whoever is offered the block can be blocked.
        forall|accounts: Seq<Local>| #[trigger]
            spec_offers_block(shown.standing, accounts) && shown == now ==> !(does is Nothing),
{
    match shown.standing {
        Standing::Reset => settle(Answer::Dismiss, shown, now),
        Standing::Broken => settle(Answer::GoOn, shown, now),
        Standing::Lapsed | Standing::Fine => Settlement::Nothing,
    }
}

/// PB-1 and PB-2. The button does what it says. Once it set the block it lifts
/// it, whatever the profile has become by then (`later`), so no block is
/// without a way back. Once it lifted one it sets one again, or is gone where
/// the person is the user of an account that stands in the profile. Where
/// there is none, a block that is there all the same can be lifted, unless the
/// person is the account's own user.
pub proof fn lemma_pb1_a_block_has_a_way_back(
    own_user: bool,
    accounts: Seq<Local>,
    later: Seq<Local>,
    blocked: bool,
)
    ensures
        match spec_person_button(own_user, accounts, blocked) {
            Some(BlockAct::Set) => {
                &&& !blocked
                &&& spec_person_button(own_user, later, true) == Some(BlockAct::Lift)
            },
            Some(BlockAct::Lift) => {
                let us = exists|i: int|
                    0 <= i < accounts.len() && !(#[trigger] accounts[i]).gone && accounts[i].itself;
                &&& blocked
                &&& us ==> spec_person_button(own_user, accounts, false) is None
                &&& !us ==> spec_person_button(own_user, accounts, false) == Some(BlockAct::Set)
            },
            None => {
                &&& own_user ==> spec_person_button(own_user, later, true) is None
                &&& !own_user ==> spec_person_button(own_user, later, true) == Some(BlockAct::Lift)
            },
        },
{
}

/// PB-1 and PB-2 in people written out: a stranger, the account's own user,
/// and the user of another account of the profile, which then leaves it.
pub proof fn lemma_pb2_people_in_values()
    ensures
        ({
            let plain = Local {
                gone: false,
                online: true,
                itself: false,
                same_server: true,
                follows: true,
            };
            let us = Local { itself: true, online: false, ..plain };
            let left = Local { gone: true, ..us };
            let set = Some(BlockAct::Set);
            let lift = Some(BlockAct::Lift);
            let none = None::<BlockAct>;
            &&& spec_person_button(false, seq![plain, plain], false) == set
            &&& spec_person_button(false, seq![plain, plain], true) == lift
            &&& spec_person_button(false, Seq::empty(), false) == set
            &&& spec_person_button(true, seq![us, plain], false) == none
            &&& spec_person_button(true, seq![us, plain], true)
                == none
            // The account has not said yet who its user is.
            &&& spec_person_button(true, seq![plain], false) == none
            &&& spec_person_button(false, seq![plain, us], false) == none
            &&& spec_person_button(false, seq![plain, us], true) == lift
            &&& spec_person_button(false, seq![plain, left], false) == set
            &&& spec_person_button(false, seq![plain, left], true) == lift
        }),
{
}

/// PB-3 with PB-1 and PB-2. The warning blocks nobody whom the button would
/// not: for a changed identity it offers the block exactly where the button of
/// a person who is not blocked sets one. And whoever was blocked from it can be
/// unblocked, whatever the profile has become by then (`later`).
pub proof fn lemma_pb3_offered_where_the_button_blocks(
    standing: Standing,
    accounts: Seq<Local>,
    later: Seq<Local>,
)
    ensures
        standing is Reset || standing is Broken ==> (spec_offers_block(standing, accounts)
            <==> spec_person_button(false, accounts, false) == Some(BlockAct::Set)),
        spec_offers_block(standing, accounts) ==> {
            &&& spec_person_button(false, accounts, false) == Some(BlockAct::Set)
            &&& spec_person_button(false, later, true) == Some(BlockAct::Lift)
        },
{
}

/// PB-3 in values: each change for a stranger, and a reset and a broken
/// identity of the user of another account of the profile, which then leaves
/// it.
pub proof fn lemma_pb3_changes_in_values()
    ensures
        ({
            let plain = Local {
                gone: false,
                online: true,
                itself: false,
                same_server: true,
                follows: true,
            };
            let us = Local { itself: true, online: false, ..plain };
            let left = Local { gone: true, ..us };
            &&& spec_offers_block(Standing::Reset, seq![plain, plain])
            &&& spec_offers_block(Standing::Broken, seq![plain, plain])
            &&& !spec_offers_block(Standing::Lapsed, seq![plain, plain])
            &&& !spec_offers_block(Standing::Fine, seq![plain, plain])
            &&& !spec_offers_block(Standing::Reset, seq![plain, us])
            &&& !spec_offers_block(Standing::Broken, seq![plain, us])
            &&& spec_offers_block(Standing::Reset, seq![plain, left])
            &&& spec_offers_block(Standing::Broken, seq![plain, left])
        }),
{
}

/// PB-4. What the block leads to, by what the stores hold once the shell has
/// done what [`settled_by_block`] says: there is nothing more to say about the
/// person. The warning about them is gone, and a broken identity holds the room
/// back no longer.
pub proof fn lemma_pb4_the_room_is_free_again(key: u64, facts: IdentityFacts)
    ensures
        ({
            let seen = Seen { key, standing: spec_standing(facts) };
            let does = spec_settled_by_block(seen, seen);
            &&& does is Remember ==> spec_standing(spec_after_remember(facts)) is Fine
            &&& does is Withdraw ==> spec_standing(
                spec_after_sdk_withdraw(spec_after_writing(facts, None)),
            ) is Fine
        }),
{
    lemma_ck6_what_an_answer_leads_to(Answer::Dismiss, key, facts);
    lemma_ck6_what_an_answer_leads_to(Answer::GoOn, key, facts);
}

} // verus!
