// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of blocking one device of a person (`device_blocks.rs`, D444),
//! with fake accounts: that it is asked first, by key and by mouse; what the
//! question says, and whom its answers cover; that each account takes its own
//! part, at a turn of its own where it has to ask; and that a later act, a
//! closed view and an account that leaves are kept to. Which way a button goes
//! and whom an answer covers is the core's, proved there (PV-30 to PV-33), and
//! what an account's actor does is tested in `kyubi-matrix`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::person::{BlockFailure, PersonDevice, Trust};
use kyubi_matrix::account::device_blocks::{BlockOf, BlockSaid, DeviceRef};
use kyubi_matrix::account::person::{DeviceNotes, PersonDetails, PersonEvent, PersonRef, Seen};

use super::super::Workspace;
use super::super::context_menu_tests::drawn;
use super::super::link_opener::LINK_WAITS;
use super::super::person::{Followed, actions as person};
use super::person::{Heard, focused, model, said, seen, settle, status, tell};
use super::shared_rooms::{click, in_rooms, knows, looked, viewed, wait};
use crate::snapshot::{BlockAskSnap, ModelSnap, PersonDeviceSnap};

/// Longer than two of the longest gaps between two accounts (D332).
const LONG: Duration = Duration::from_secs(12);

/// What a store has of a signed device of somebody else, which is trusted by
/// hand as `trust`.
pub(super) const fn facts(trust: Trust) -> PersonDevice {
    PersonDevice {
        own_user: false,
        this: false,
        signed: true,
        verified: false,
        trust,
        dehydrated: false,
    }
}

/// What the first account knows of Hana, whose tablet it trusts as `trust`.
fn trusting(trust: Trust) -> PersonDetails {
    let mut read = in_rooms(vec![seen("tea", 1, "Tea")]);
    read.devices[0].facts = facts(trust);
    read
}

/// What another account in the same room knows, which blocks the devices
/// `blocks`.
fn blocking(blocks: &[&str]) -> Seen {
    Seen {
        names: Arc::new(DeviceNotes {
            called: BTreeMap::new(),
            blocked: blocks.iter().map(|id| (*id).to_owned()).collect(),
        }),
        ..knows(vec![seen("tea", 41, "Tea")])
    }
}

fn tablet() -> BlockOf {
    BlockOf {
        who: PersonRef::of("@hana:example.org").expect("a user ID"),
        device: DeviceRef::of("TABLETID"),
    }
}

/// `account` says what came of its part in act `id` on the tablet.
fn says(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    id: u64,
    said: BlockSaid,
) {
    workspace.update(cx, |ws, cx| {
        let event = PersonEvent::Block {
            of: tablet(),
            id,
            said,
        };
        ws.person_event(account, event, cx);
    });
    settle(cx);
}

/// The devices, the selected one and the question.
fn shown(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<PersonDeviceSnap>, Option<u64>, Option<BlockAskSnap>) {
    match model(workspace, cx) {
        ModelSnap::Person {
            devices,
            device,
            block,
            ..
        } => (devices, device, block),
        other => panic!("{other:?}"),
    }
}

fn asked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> BlockAskSnap {
    shown(workspace, cx).2.expect("a question")
}

/// A view of three accounts that share a room with Hana, none of which
/// blocks her tablet but those of `blocks` (by place, after the first).
fn three<'a>(
    cx: &'a mut TestAppContext,
    own: Trust,
    blocks: [&[&str]; 2],
) -> (Entity<Workspace>, Vec<Heard>, &'a mut VisualTestContext) {
    let (workspace, heard, cx) = viewed(cx, 3);
    tell(&workspace, cx, trusting(own));
    for (account, blocks) in [(1, blocks[0]), (2, blocks[1])] {
        looked(&workspace, cx, account, blocking(blocks));
    }
    wait(cx, LONG);
    for heard in &heard {
        said(heard);
    }
    (workspace, heard, cx)
}

/// `]` selects a device and `shift-b` asks. `escape` leaves it as it is, and
/// `enter` blocks it; then the same keys lift the block. With one account the
/// question has one answer and names no account.
#[gpui::test]
fn a_device_is_blocked_by_key(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    said(&heard[0]);
    cx.simulate_keystrokes("shift-b");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no device selected")
    );
    cx.simulate_keystrokes("] shift-b");
    settle(cx);
    let (devices, selected, block) = shown(&workspace, cx);
    assert_eq!(selected, Some(devices[0].device));
    assert_eq!(devices[0].button, Some("block"));
    let block = block.expect("a question");
    assert_eq!(
        (block.device, block.act),
        (Some(devices[0].device), "block")
    );
    assert_eq!((block.all, block.others), (vec![1], Vec::new()));
    let start = "Block “Kitchen tablet” of Hana? From your next message on, it gets no key";
    assert!(block.text.starts_with(start), "{}", block.text);
    for word in ["could already read", "told that you", "still pass on"] {
        assert!(block.text.contains(word), "{word}: {}", block.text);
    }
    // The question has the keys, and answers it has not are refused.
    cx.simulate_keystrokes("m a");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the question has no such answer")
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), Vec::<String>::new(), "nothing was done");

    cx.simulate_keystrokes("shift-b enter");
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), ["block 1"]);
    says(&workspace, cx, 0, 1, BlockSaid::Done);
    tell(&workspace, cx, trusting(Trust::Blocked));
    assert_eq!(status(&workspace, cx).as_deref(), Some("The block is set"));
    let devices = shown(&workspace, cx).0;
    assert_eq!(
        (devices[0].reads, devices[1].reads),
        ("blocked", "not_signed")
    );
    assert_eq!(devices[0].button, Some("unblock"));
    assert_eq!(devices[0].blocked_by, [1]);
    assert_eq!(devices[0].blocking, Vec::<usize>::new());

    cx.simulate_keystrokes("shift-b enter");
    settle(cx);
    assert_eq!(said(&heard[0]), ["unblock 2"]);
}

/// What the view says of a block of all devices: whether there is one, and
/// what its button does.
fn blocked(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<bool>, Option<&'static str>) {
    match model(workspace, cx) {
        ModelSnap::Person {
            blocked,
            block_button,
            ..
        } => (blocked, block_button),
        other => panic!("{other:?}"),
    }
}

/// `g shift-b` asks about all devices of the person, those they add later
/// too. `escape` does nothing and `enter` blocks; then the same keys ask to
/// lift the block. An answer that a device's question has is none of this
/// one's.
#[gpui::test]
fn a_person_is_blocked_by_key(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    said(&heard[0]);
    assert_eq!(blocked(&workspace, cx), (Some(false), Some("block")));
    cx.simulate_keystrokes("g shift-b");
    settle(cx);
    let block = asked(&workspace, cx);
    assert_eq!((block.device, block.act), (None, "block"));
    assert_eq!((block.all, block.others), (vec![1], Vec::new()));
    let start = "Block all devices of Hana? From your next message on, none of them gets a key";
    assert!(block.text.starts_with(start), "{}", block.text);
    for word in [
        "add later",
        "could already read",
        "told that you",
        "pass on",
    ] {
        assert!(block.text.contains(word), "{word}: {}", block.text);
    }
    cx.simulate_keystrokes("a");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the question has no such answer")
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), Vec::<String>::new(), "nothing was done");

    cx.simulate_keystrokes("g shift-b enter");
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), ["block all of 5"]);
    assert_eq!(status(&workspace, cx).as_deref(), Some("The block is set"));
    let after = PersonDetails {
        blocked: Some(true),
        ..trusting(Trust::Blocked)
    };
    tell(&workspace, cx, after);
    assert_eq!(blocked(&workspace, cx), (Some(true), Some("unblock")));
    cx.simulate_keystrokes("g shift-b enter");
    settle(cx);
    assert_eq!(said(&heard[0]), ["unblock all of 5"]);
}

/// The button under the devices asks, and the question's answers are
/// buttons. It takes the place of a question about one device, and the
/// reverse.
#[gpui::test]
fn a_person_is_blocked_by_mouse(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    said(&heard[0]);
    let panel = focused(&workspace, cx).0.raw();
    let (devices, ..) = shown(&workspace, cx);
    let phone = devices[1].device;
    let press_all = |cx: &mut VisualTestContext| {
        let at = drawn(cx, "kyubi.panel.person.", ".block_person");
        cx.simulate_click(at, Modifiers::default());
        settle(cx);
    };
    click(cx, format!("person-{panel}-block-{phone}"));
    press_all(cx);
    assert_eq!(asked(&workspace, cx).device, None);
    click(cx, format!("person-{panel}-block-{phone}"));
    assert_eq!(asked(&workspace, cx).device, Some(phone));
    press_all(cx);
    click(cx, format!("kyubi.panel.person.{panel}.block.cancel"));
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), Vec::<String>::new());
    press_all(cx);
    click(cx, format!("kyubi.panel.person.{panel}.block.here"));
    assert_eq!(said(&heard[0]), ["block all of 5"]);
}

/// Where the account does not know whether it blocks the person there is no
/// button. A question that no longer fits does nothing.
#[gpui::test]
fn a_person_whose_block_is_unknown_has_no_button(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    let unknown = PersonDetails {
        blocked: None,
        ..trusting(Trust::Unset)
    };
    tell(&workspace, cx, unknown.clone());
    said(&heard[0]);
    assert_eq!(blocked(&workspace, cx), (None, None));
    cx.simulate_keystrokes("g shift-b");
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: whether this person is blocked is not known")
    );
    tell(&workspace, cx, trusting(Trust::Unset));
    cx.simulate_keystrokes("g shift-b");
    tell(&workspace, cx, unknown);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(said(&heard[0]), Vec::<String>::new());
    assert!(shown(&workspace, cx).2.is_none());
}

/// The account answers that there is no direct chat while the question about
/// a device is open: the question keeps the keys, and no second one opens
/// until the user asks again.
#[gpui::test]
fn a_late_answer_about_a_chat_opens_no_second_question(cx: &mut TestAppContext) {
    let chat = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        matches!(
            model(workspace, cx),
            ModelSnap::Person { chat: Some(_), .. }
        )
    };
    let (workspace, _heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    cx.simulate_keystrokes("]");
    workspace.update_in(cx, |ws, window, cx| {
        ws.message_person(window, cx);
        ws.ask_to_block(None, cx);
    });
    settle(cx);
    assert_eq!(asked(&workspace, cx).act, "block");
    assert!(!chat(&workspace, cx));
    assert_eq!(status(&workspace, cx).as_deref(), Some(LINK_WAITS));
    cx.simulate_keystrokes("escape");
    workspace.update_in(cx, Workspace::message_person);
    settle(cx);
    assert!(shown(&workspace, cx).2.is_none());
    assert!(chat(&workspace, cx));
}

/// Each device has a button, which asks, and the question's answers are
/// buttons.
#[gpui::test]
fn a_device_is_blocked_by_mouse(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    said(&heard[0]);
    let panel = focused(&workspace, cx).0.raw();
    let (devices, ..) = shown(&workspace, cx);
    let phone = devices[1].device;
    click(cx, format!("person-{panel}-block-{phone}"));
    let block = asked(&workspace, cx);
    assert_eq!(block.device, Some(phone));
    assert!(block.text.contains("“Old phone”"), "{}", block.text);
    // Another device's button asks about that one instead.
    click(cx, format!("person-{panel}-block-{}", devices[0].device));
    assert_eq!(asked(&workspace, cx).device, Some(devices[0].device));
    click(cx, format!("kyubi.panel.person.{panel}.block.cancel"));
    assert!(shown(&workspace, cx).2.is_none());
    click(cx, format!("person-{panel}-block-{phone}"));
    click(cx, format!("kyubi.panel.person.{panel}.block.here"));
    assert_eq!(said(&heard[0]), ["block 1"]);
}

/// With several accounts the question names the view's, and offers all that
/// share a room with the person, whom it names too. Each blocks for itself;
/// one that does not know the device asks at its turn, and one that cannot is
/// named with the reason until the next act.
#[gpui::test]
fn every_account_that_shares_a_room_can_block(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&[], &[]]);
    cx.simulate_keystrokes("] shift-b");
    settle(cx);
    let block = asked(&workspace, cx);
    assert_eq!((block.all, block.others), (vec![1, 2, 3], Vec::new()));
    for word in [
        "of Hana for account 1?",
        "account 1, account 2 and account 3",
    ] {
        let text = block.text.to_lowercase();
        assert!(text.contains(&word.to_lowercase()), "{word}: {text}");
    }
    cx.simulate_keystrokes("a");
    settle(cx);
    for heard in &heard {
        assert_eq!(said(heard), ["block 1"], "all at once");
    }
    assert_eq!(shown(&workspace, cx).0[0].blocking, [1, 2, 3]);
    says(&workspace, cx, 0, 1, BlockSaid::Done);
    says(&workspace, cx, 1, 1, BlockSaid::NeedsTurn);
    says(&workspace, cx, 2, 1, BlockSaid::NeedsTurn);
    let mut turns = Vec::new();
    for tenth in 0..120 {
        for (account, heard) in heard.iter().enumerate() {
            for turn in said(heard) {
                assert_eq!(turn, "block turn 1");
                turns.push((tenth, account));
            }
        }
        wait(cx, Duration::from_millis(100));
    }
    let [(first, _), (second, _)] = turns[..] else {
        panic!("one turn each: {turns:?}");
    };
    assert!(second >= first + 10, "a second apart: {turns:?}");

    says(&workspace, cx, 1, 1, BlockSaid::Done);
    let failed = BlockSaid::Failed(BlockFailure::NotListed);
    says(&workspace, cx, 2, 1, failed);
    let tablet = shown(&workspace, cx).0.remove(0);
    assert_eq!(tablet.blocking, Vec::<usize>::new());
    let why: Vec<_> = tablet
        .block_failed
        .iter()
        .map(|f| (f.account, f.why))
        .collect();
    assert_eq!(why, [(3, "not_listed")]);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("One of your accounts could not block the device")
    );
    cx.simulate_keystrokes("shift-b enter");
    settle(cx);
    assert_eq!(shown(&workspace, cx).0[0].block_failed, Vec::new());
}

/// Where the accounts differ, a third answer does the reverse for the others
/// alone: they block and the view's does not, or the other way round.
#[gpui::test]
fn the_others_can_be_reversed_alone(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&["TABLETID"], &[]]);
    let tablet = shown(&workspace, cx).0.remove(0);
    assert_eq!((tablet.reads, tablet.button), ("reads", Some("block")));
    assert_eq!(tablet.blocked_by, [2]);
    cx.simulate_keystrokes("] shift-b");
    settle(cx);
    let block = asked(&workspace, cx);
    assert_eq!((block.all, block.others), (vec![1, 3], vec![2]));
    cx.simulate_keystrokes("o");
    settle(cx);
    let all: Vec<_> = heard.iter().map(said).collect();
    assert_eq!(all, [vec![], vec!["unblock 1"], vec![]]);

    tell(&workspace, cx, trusting(Trust::Blocked));
    looked(&workspace, cx, 1, blocking(&[]));
    let panel = focused(&workspace, cx).0.raw();
    let number = shown(&workspace, cx).0[0].device;
    click(cx, format!("person-{panel}-block-{number}"));
    let block = asked(&workspace, cx);
    assert_eq!(block.act, "unblock");
    assert_eq!((block.all, block.others), (vec![1], vec![2, 3]));
    click(cx, format!("kyubi.panel.person.{panel}.block.others"));
    let all: Vec<_> = heard.iter().map(said).collect();
    assert_eq!(all, [vec![], vec!["block 2"], vec!["block 2"]]);
}

/// The next act on the device ends the one before: an account that it does
/// not cover is told, no turn it waited for is taken, and what it still says
/// of the earlier act counts for nothing.
#[gpui::test]
fn a_later_act_ends_the_one_before(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&[], &[]]);
    cx.simulate_keystrokes("] shift-b a");
    settle(cx);
    says(&workspace, cx, 0, 1, BlockSaid::Done);
    tell(&workspace, cx, trusting(Trust::Blocked));
    says(&workspace, cx, 1, 1, BlockSaid::NeedsTurn);
    says(&workspace, cx, 2, 1, BlockSaid::NeedsTurn);
    for heard in &heard {
        said(heard);
    }
    cx.simulate_keystrokes("shift-b enter");
    settle(cx);
    says(&workspace, cx, 1, 1, BlockSaid::NeedsTurn);
    says(
        &workspace,
        cx,
        2,
        1,
        BlockSaid::Failed(BlockFailure::Offline),
    );
    wait(cx, LONG);
    let taken: Vec<Vec<String>> = heard.iter().map(said).collect();
    assert_eq!(taken[0], ["unblock 2"]);
    for other in &taken[1..] {
        // A turn may have come before the second act, never after it.
        let last = other.last().map(String::as_str);
        assert_eq!(last, Some("end block"), "{other:?}");
    }
    assert_eq!(shown(&workspace, cx).0[0].blocking, [1]);
}

/// An act goes on when the view closes, turns included, and a failure is said
/// in the status line. An account that leaves the window does nothing more.
#[gpui::test]
fn an_act_outlives_the_view_and_not_the_account(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&[], &[]]);
    workspace.update(cx, |ws, _| ws.accounts[1].state = AccountState::Offline);
    cx.simulate_keystrokes("] shift-b a");
    settle(cx);
    let first: Vec<_> = heard.iter().map(said).collect();
    assert_eq!(first, [["block 1"], ["block 1 offline"], ["block 1"]]);
    says(&workspace, cx, 0, 1, BlockSaid::Done);
    says(&workspace, cx, 1, 1, BlockSaid::NeedsTurn);
    says(&workspace, cx, 2, 1, BlockSaid::NeedsTurn);
    let panel = focused(&workspace, cx).0;
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.close(panel));
        ws.accounts[2].removed = true;
        ws.empty_slot(2, cx);
        cx.notify();
    });
    settle(cx);
    let gone_before = said(&heard[2]);
    assert!(!gone_before.contains(&"end block".to_owned()));
    wait(cx, LONG);
    assert_eq!(said(&heard[2]), Vec::<String>::new(), "it left");
    let turn = said(&heard[1]);
    assert!(
        turn.contains(&"block turn 1 offline".to_owned()),
        "{turn:?}"
    );
    says(
        &workspace,
        cx,
        1,
        1,
        BlockSaid::Failed(BlockFailure::Offline),
    );
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("One of your accounts could not block the device")
    );
    let left = cx.update(|_, cx| workspace.read(cx).blocks.holds_anything());
    assert!(!left, "nobody is there to read of it");
}

/// The accounts named in each line under Hana's tablet, by place.
fn named_under(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Vec<usize>> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let read = ws.person.people.iter().find_map(|(whom, held)| match held {
            Followed::Read(details) => Some((*whom, details)),
            _ => None,
        });
        let (whom, details) = read.expect("somebody is shown");
        let notes = ws.block_notes(whom, details, &details.devices[0]);
        notes.into_iter().map(|(_, named)| named).collect()
    })
}

/// The user's own devices have no button: neither the account's nor those of
/// a person who is another account of the profile. An account that blocked one
/// before that was known is still named.
#[gpui::test]
fn the_users_own_devices_have_no_button(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&[], &[]]);
    looked(
        &workspace,
        cx,
        1,
        Seen {
            own: true,
            ..blocking(&[])
        },
    );
    let (devices, ..) = shown(&workspace, cx);
    assert!(devices.iter().all(|device| device.button.is_none()));
    assert_eq!(named_under(&workspace, cx), Vec::<Vec<usize>>::new());
    looked(&workspace, cx, 2, blocking(&["TABLETID"]));
    assert_eq!(named_under(&workspace, cx), [[2]]);
    assert_eq!(shown(&workspace, cx).0[0].button, None);
    cx.simulate_keystrokes("] shift-b");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: this is a device of your own, which you can sign out instead")
    );
    cx.dispatch_action(person::BlockDevice { device: Some(99) });
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no device selected")
    );
    for heard in &heard {
        assert_eq!(said(heard), Vec::<String>::new());
    }
}

/// What an account says while a question stands counts at the answer: a person
/// who turns out to be another account of the profile is not blocked, and an
/// account that left does nothing. A block that the profile set before it knew
/// can be lifted, and nobody else is offered to set one then.
#[gpui::test]
fn an_answer_is_held_to_what_is_known_by_then(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = three(cx, Trust::Unset, [&[], &[]]);
    cx.simulate_keystrokes("] shift-b");
    settle(cx);
    assert_eq!(asked(&workspace, cx).all, [1, 2, 3]);
    workspace.update(cx, |ws, cx| {
        ws.accounts[2].removed = true;
        ws.empty_slot(2, cx);
    });
    cx.simulate_keystrokes("a");
    settle(cx);
    let taken: Vec<_> = heard.iter().map(said).collect();
    assert_eq!(taken, [vec!["block 1"], vec!["block 1"], vec![]]);
    says(&workspace, cx, 0, 1, BlockSaid::Done);
    says(&workspace, cx, 1, 1, BlockSaid::Done);

    cx.simulate_keystrokes("shift-b");
    settle(cx);
    assert_eq!(asked(&workspace, cx).act, "block");
    let us = Seen {
        own: true,
        ..blocking(&[])
    };
    looked(&workspace, cx, 1, us);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: this is a device of your own, which you can sign out instead")
    );
    assert!(shown(&workspace, cx).2.is_none());
    assert_eq!(said(&heard[0]), Vec::<String>::new());

    tell(&workspace, cx, trusting(Trust::Blocked));
    let devices = shown(&workspace, cx).0;
    assert_eq!(
        (devices[0].button, devices[1].button),
        (Some("unblock"), None)
    );
    cx.simulate_keystrokes("shift-b");
    settle(cx);
    let block = asked(&workspace, cx);
    assert_eq!((block.all, block.others), (vec![1], Vec::new()));
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(said(&heard[0]), ["unblock 2"]);
}

/// `]` and `[` go through the devices drawn, and one of them or a room has
/// the keys, never both.
#[gpui::test]
fn the_keys_are_on_a_device_or_a_room(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, trusting(Trust::Unset));
    let on = |cx: &mut VisualTestContext| match model(&workspace, cx) {
        ModelSnap::Person {
            device, selected, ..
        } => (device, selected.is_some()),
        other => panic!("{other:?}"),
    };
    let numbers: Vec<u64> = shown(&workspace, cx).0.iter().map(|d| d.device).collect();
    for (keys, device, room) in [
        ("]", Some(numbers[0]), false),
        ("alt-shift-down", Some(numbers[1]), false),
        ("[", Some(numbers[0]), false),
        ("shift-j", None, true),
        ("alt-shift-up", Some(numbers[1]), false),
    ] {
        cx.simulate_keystrokes(keys);
        settle(cx);
        assert_eq!(on(cx), (device, room), "{keys}");
    }
}
