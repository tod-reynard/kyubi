// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what a person view takes from the other accounts of its
//! profile (`shared_rooms.rs`; D442, D443), with fake accounts: that a room
//! stands once with a badge for each account in it and opens as any of them;
//! that the others ask only for something the user did, each at a turn of its
//! own; which account names the devices; and what stays, goes and is said
//! when one of them is offline, late, new or gone. The order of the badges,
//! the account a room opens as and who is asked for the names are the core's,
//! proved there (PV-18 to PV-29).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{BorrowAppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::person::{DeviceReads, Trust};
use kyubi_matrix::account::avatars::{AvatarKey, Face};
use kyubi_matrix::account::members::{Membership, Power, Role};
use kyubi_matrix::account::person::{
    Asked, CutText, DeviceNotes, DeviceOf, PersonDetails, PersonEvent, PersonRef, RoleThere, Seen,
    SeenRoom,
};
use kyubi_matrix::account::rows::{RoomKey, SpaceTab};

use kyubi_settings::edit::EditOp;
use kyubi_settings::write::{Edit, Target};

use super::super::person::actions as person;
use super::super::{PanelKind, Workspace};
use super::device_blocks::facts;
use super::person::{
    HANA, Heard, details, focused, in_room_of, knowing, model, said, seen, settle, status, tell,
    text,
};
use crate::settings::SettingsGlobal;
use crate::snapshot::{ModelSnap, PersonRoomSnap};

/// Longer than two of the longest gaps between two accounts (D332).
const LONG: Duration = Duration::from_secs(12);

/// The user IDs of the accounts, by their place.
const USERS: [&str; 3] = ["@one:example.net", "@two:example.org", "@three:example.com"];

fn who() -> PersonRef {
    PersonRef::of("@hana:example.org").expect("a user ID")
}

/// A room the person is not in, by the account's store.
fn without(room: SeenRoom) -> SeenRoom {
    SeenRoom {
        person: false,
        role: None,
        ..room
    }
}

/// What an account knows whose devices of the person are called `called`.
fn called(called: BTreeMap<String, CutText>) -> Arc<DeviceNotes> {
    Arc::new(DeviceNotes {
        called,
        blocked: BTreeSet::new(),
    })
}

/// What an account that asked nothing yet knows: that it is in `rooms`.
pub(super) fn knows(rooms: Vec<SeenRoom>) -> Seen {
    Seen {
        own: false,
        rooms: Arc::new(rooms),
        rooms_asked: Asked::No,
        follows: false,
        names: Arc::default(),
        names_asked: Asked::No,
    }
}

/// The view of the first of `count` accounts on Hana, opened by key.
pub(super) fn viewed(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<Workspace>, Vec<Heard>, &mut VisualTestContext) {
    asking("always", cx);
    viewed_as_set(cx, count)
}

/// Sets when the other accounts ask about a person (D1204).
fn asking(when: &str, cx: &mut TestAppContext) {
    let (settings, _) = crate::keymap::live::tests::store(&format!("others-ask-{when}"));
    let edit = Edit {
        target: Target::Application,
        condition: None,
        key: "privacy.people.other_accounts".to_owned(),
        op: EditOp::Set(when.into()),
    };
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(settings));
        let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
        written.expect("written");
    });
}

/// The same as the settings are.
fn viewed_as_set(
    cx: &mut TestAppContext,
    count: usize,
) -> (Entity<Workspace>, Vec<Heard>, &mut VisualTestContext) {
    let (workspace, heard, _, cx) = in_room_of(cx, count);
    workspace.update(cx, |ws, _| {
        for (account, user) in ws.accounts.iter_mut().zip(USERS) {
            account.user_id = Some(user.to_owned());
        }
    });
    cx.simulate_keystrokes("u");
    settle(cx);
    (workspace, heard, cx)
}

/// What the first account knows of Hana, whose devices have names, in
/// `rooms`.
pub(super) fn in_rooms(rooms: Vec<SeenRoom>) -> PersonDetails {
    PersonDetails {
        rooms: Arc::new(rooms),
        ..details()
    }
}

/// The same with devices the account has no name for.
fn nameless(rooms: Vec<SeenRoom>) -> PersonDetails {
    let mut read = in_rooms(rooms);
    for device in &mut read.devices {
        device.name = None;
    }
    read
}

pub(super) fn looked(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    seen: Seen,
) {
    workspace.update(cx, |ws, cx| {
        let event = PersonEvent::Looked {
            who: who(),
            seen: Box::new(seen),
        };
        ws.person_event(account, event, cx);
    });
    settle(cx);
}

pub(super) fn wait(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    settle(cx);
}

/// The view's rooms and spaces, and what it says of asking for them.
fn lists(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<PersonRoomSnap>, Vec<PersonRoomSnap>, Option<String>) {
    match model(workspace, cx) {
        ModelSnap::Person {
            rooms,
            spaces,
            rooms_note,
            ..
        } => (rooms, spaces, rooms_note),
        other => panic!("{other:?}"),
    }
}

/// Each room's name, the account it opens as and the accounts in it.
fn badges(rooms: &[PersonRoomSnap]) -> Vec<(&str, usize, &[usize])> {
    rooms
        .iter()
        .map(|room| (room.name.as_str(), room.account, room.accounts.as_slice()))
        .collect()
}

/// The names of the devices, and the account they came through.
fn names(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<Option<String>>, Option<usize>) {
    match model(workspace, cx) {
        ModelSnap::Person {
            devices,
            names_through,
            ..
        } => (
            devices.into_iter().map(|device| device.name).collect(),
            names_through,
        ),
        other => panic!("{other:?}"),
    }
}

pub(super) fn click(cx: &mut VisualTestContext, selector: String) {
    let selector: &'static str = selector.leak();
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(at.center(), Modifiers::default());
    settle(cx);
}

/// A room several accounts are in stands once, with all of them, the ones
/// that do not know of the person there too, and opens as the view's own
/// account where that is in it. `a` and a click on a badge open it as
/// another, by that account's own key for the room.
#[gpui::test]
fn a_room_stands_once_and_opens_as_any_account_in_it(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 3);
    tell(
        &workspace,
        cx,
        in_rooms(vec![
            seen("tea", 1, "Tea"),
            without(seen("yarn", 2, "Yarn")),
        ]),
    );
    looked(
        &workspace,
        cx,
        1,
        knows(vec![
            without(seen("tea", 41, "Tea")),
            seen("yarn", 42, "Yarn"),
            seen("boats", 43, "Boats"),
            without(seen("alone", 44, "Alone")),
        ]),
    );
    looked(&workspace, cx, 2, knows(vec![seen("boats", 71, "Boats")]));
    let (rooms, _, _) = lists(&workspace, cx);
    assert_eq!(
        badges(&rooms),
        [
            ("Boats", 2, &[2, 3][..]),
            ("Tea", 1, &[1, 2][..]),
            ("Yarn", 1, &[1, 2][..]),
        ]
    );
    let panel = focused(&workspace, cx).0.raw();

    cx.simulate_keystrokes("a");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: select a room first")
    );
    cx.simulate_keystrokes("shift-j a");
    settle(cx);
    assert_eq!(lists(&workspace, cx).0[0].account, 3);
    cx.simulate_keystrokes("a");
    settle(cx);
    assert_eq!(lists(&workspace, cx).0[0].account, 2, "round to the first");
    cx.simulate_keystrokes("a enter");
    settle(cx);
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(2, RoomKey(71))
    );

    let (tea, yarn) = (rooms[1].room, rooms[2].room);
    super::person::to_panel(&workspace, cx, panel);
    click(cx, format!("person-{panel}-room-{tea}-as-2"));
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(1, RoomKey(41))
    );
    super::person::to_panel(&workspace, cx, panel);
    click(cx, format!("person-{panel}-room-{yarn}"));
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(0, RoomKey(2))
    );
}

/// In a profile of one account no badge stands, and `a` has nothing to go on
/// to.
#[gpui::test]
fn one_account_has_no_badges(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 1);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    let (rooms, _, note) = lists(&workspace, cx);
    assert_eq!(badges(&rooms), [("Tea", 1, &[1][..])]);
    assert_eq!(note, None);
    let panel = focused(&workspace, cx).0.raw();
    let badge = format!("person-{panel}-room-{}-as-1", rooms[0].room).leak();
    assert!(cx.debug_bounds(badge).is_none());
    cx.simulate_keystrokes("shift-j a");
    settle(cx);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no other account of yours is in it")
    );
    assert_eq!(said(&heard[0]), ["open 5 opened"]);
}

/// The other accounts read their stores at once, and each asks its
/// homeserver at a turn of its own, one at a time, only because the user
/// opened the view or refreshed it. A closed view's turns are not taken.
#[gpui::test(iterations = 5)]
fn every_other_account_asks_at_its_own_turn(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 3);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    assert_eq!(said(&heard[0]), ["open 5 opened"]);
    for other in &heard[1..] {
        assert_eq!(said(other), ["look"], "nothing is asked yet");
    }
    let (_, _, note) = lists(&workspace, cx);
    assert_eq!(
        note.as_deref(),
        Some("Asking for rooms this device has not read")
    );
    let mut at = Vec::new();
    for tenth in 1..=120 {
        wait(cx, Duration::from_millis(100));
        for (account, other) in heard.iter().enumerate().skip(1) {
            for turn in said(other) {
                assert_eq!(turn, "turn opened online rooms");
                at.push((tenth, account));
            }
        }
    }
    let [(first, one), (second, other)] = at[..] else {
        panic!("one turn each: {at:?}");
    };
    assert_ne!(one, other);
    assert!(first >= 10, "a second after the first account: {at:?}");
    assert!(second >= first + 10, "and after each other: {at:?}");

    cx.simulate_keystrokes("r");
    settle(cx);
    let panel = focused(&workspace, cx).0;
    workspace.update_in(cx, |ws, window, cx| ws.edit(window, cx, |l| l.close(panel)));
    settle(cx);
    wait(cx, LONG);
    assert_eq!(said(&heard[0]), ["ask 5 refreshed", "close 5"]);
    for other in &heard[1..] {
        assert_eq!(said(other), ["end look"], "a closed view asks nothing");
    }
}

/// A view that came back with a saved window has the others read their
/// stores and ask nothing, and one account that joins the window while a view
/// is open does the same.
#[gpui::test]
fn a_restored_view_and_a_new_account_ask_nothing(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room_of(cx, 2);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_person((None, Some(HANA.user.0)), false, window, cx);
        // As a window that is restored: nobody opened it.
        ws.person.opened.clear();
    });
    settle(cx);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    wait(cx, LONG);
    assert_eq!(said(&heard[0]), ["open 5 restored"]);
    assert_eq!(said(&heard[1]), ["look"]);
    looked(&workspace, cx, 1, knows(vec![seen("yarn", 42, "Yarn")]));
    let (_, _, note) = lists(&workspace, cx);
    assert!(
        note.is_some_and(|note| note.contains("Refresh asks")),
        "the view says so"
    );

    let late = Heard::default();
    workspace.update(cx, |ws, cx| {
        ws.accounts.push(super::model(knowing(&late), 2));
        cx.notify();
    });
    settle(cx);
    looked(&workspace, cx, 2, knows(vec![seen("tea", 9, "Tea")]));
    wait(cx, LONG);
    assert_eq!(said(&late), ["look"]);
    assert_eq!(
        badges(&lists(&workspace, cx).0),
        [("Tea", 1, &[1, 3][..]), ("Yarn", 2, &[2][..])],
        "what it knows is shown"
    );
}

/// "Load the profile", in a view that came back with a saved window, asks
/// through the view's own account alone, as opening it does (D1204). A refresh
/// after that has the others ask.
#[gpui::test]
fn loading_a_restored_profile_has_no_other_account_ask(cx: &mut TestAppContext) {
    let (workspace, heard, _, cx) = in_room_of(cx, 2);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_person((None, Some(HANA.user.0)), false, window, cx);
        ws.person.opened.clear();
    });
    settle(cx);
    let unread = PersonDetails {
        profile_asked: Asked::No,
        ..in_rooms(vec![seen("tea", 1, "Tea")])
    };
    tell(&workspace, cx, unread);
    wait(cx, LONG);
    said(&heard[0]);
    assert_eq!(said(&heard[1]), ["look"]);

    cx.simulate_keystrokes("r");
    settle(cx);
    wait(cx, LONG);
    assert_eq!(said(&heard[0]), ["ask 5 opened"]);
    assert_eq!(said(&heard[1]), Vec::<String>::new());

    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    cx.simulate_keystrokes("r");
    settle(cx);
    wait(cx, LONG);
    assert_eq!(said(&heard[1]).len(), 1, "a refresh is one");
}

/// An account that is offline takes a turn that asks nothing, what it knows
/// stands all the same, and the view says that there may be more. One that
/// fails is said to have, and one that is slow holds nothing up.
#[gpui::test]
fn an_account_that_is_offline_or_fails_is_said_to_be(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 3);
    workspace.update(cx, |ws, _| ws.accounts[1].state = AccountState::Offline);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    looked(&workspace, cx, 1, knows(vec![seen("yarn", 42, "Yarn")]));
    let asking = Seen {
        rooms_asked: Asked::Running,
        ..knows(Vec::new())
    };
    looked(&workspace, cx, 2, asking);
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["look", "turn opened rooms"], "not online");
    let (rooms, _, note) = lists(&workspace, cx);
    assert_eq!(
        badges(&rooms),
        [("Tea", 1, &[1][..]), ("Yarn", 2, &[2][..])],
        "nothing waits for the slow one"
    );
    assert_eq!(
        note.as_deref(),
        Some("Asking for rooms this device has not read")
    );
    let ended = |rooms_asked| Seen {
        rooms_asked,
        ..knows(Vec::new())
    };
    looked(&workspace, cx, 2, ended(Asked::Failed));
    let (_, _, note) = lists(&workspace, cx);
    assert_eq!(
        note.as_deref(),
        Some("Not every homeserver said which others there are")
    );
    looked(&workspace, cx, 2, ended(Asked::Answered));
    let (_, _, note) = lists(&workspace, cx);
    assert_eq!(
        note.as_deref(),
        Some("One of your accounts is offline, so there may be more")
    );
}

/// An account that leaves the window, removed or moved to another profile,
/// takes along what only it knew, its badge and the names it gave.
#[gpui::test]
fn an_account_that_leaves_takes_along_what_it_gave(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 2);
    tell(&workspace, cx, nameless(vec![seen("tea", 1, "Tea")]));
    let gave = Seen {
        names: called([("TABLETID".to_owned(), text("Kitchen tablet"))].into()),
        names_asked: Asked::Answered,
        ..knows(vec![seen("tea", 41, "Tea"), seen("yarn", 42, "Yarn")])
    };
    looked(&workspace, cx, 1, gave);
    assert_eq!(lists(&workspace, cx).0.len(), 2);
    assert_eq!(names(&workspace, cx).1, Some(2));
    // A choice that names the account goes with it.
    cx.simulate_keystrokes("shift-j a");
    settle(cx);
    assert_eq!(lists(&workspace, cx).0[0].account, 2);
    said(&heard[1]);
    workspace.update(cx, |ws, cx| {
        ws.accounts[1].removed = true;
        ws.empty_slot(1, cx);
        cx.notify();
    });
    settle(cx);
    wait(cx, LONG);
    assert_eq!(badges(&lists(&workspace, cx).0), [("Tea", 1, &[1][..])]);
    assert_eq!(names(&workspace, cx), (vec![None, None], None));
    assert_eq!(said(&heard[1]), Vec::<String>::new(), "it is asked no more");
}

/// The view goes by where the accounts stand now, with nothing else that
/// would have it put together again: once the first account on the person's
/// homeserver is back, the names are the ones it gave.
#[gpui::test]
fn an_account_that_comes_back_is_looked_through_at_once(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 3);
    workspace.update(cx, |ws, _| {
        ws.accounts[1].state = AccountState::Offline;
        ws.accounts[2].user_id = Some("@three:example.org".to_owned());
    });
    tell(&workspace, cx, nameless(Vec::new()));
    let gave = |name: &str| Seen {
        names: called([("TABLETID".to_owned(), text(name))].into()),
        names_asked: Asked::Answered,
        ..knows(Vec::new())
    };
    looked(&workspace, cx, 1, gave("Kitchen tablet"));
    looked(&workspace, cx, 2, gave("Tablet"));
    assert_eq!(names(&workspace, cx).1, Some(3), "the first that is online");
    workspace.update(cx, |ws, cx| {
        ws.accounts[1].state = AccountState::Syncing;
        cx.notify();
    });
    settle(cx);
    assert_eq!(
        names(&workspace, cx),
        (vec![Some("Kitchen tablet".to_owned()), None], Some(2))
    );
}

/// Names of devices the view's account has none for come through an account
/// on the person's homeserver, which the view names; a name the account has
/// itself stays its own. They stay while that account is offline.
#[gpui::test]
fn names_come_through_an_account_on_the_persons_server(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 3);
    let mut read = nameless(vec![seen("tea", 1, "Tea")]);
    read.devices.push(DeviceOf {
        name: Some(text("Own name")),
        id: "THIRD".to_owned(),
        trust: DeviceTrust::Signed,
        reads: DeviceReads::Reads,
        this: false,
        facts: facts(Trust::Unset),
    });
    tell(&workspace, cx, read);
    for account in [1, 2] {
        looked(&workspace, cx, account, knows(Vec::new()));
    }
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["look", "turn opened online rooms names"]);
    assert_eq!(said(&heard[2]), ["look", "turn opened online rooms"]);
    let name = |id: &str, name: &str| (id.to_owned(), text(name));
    let gave: BTreeMap<String, CutText> =
        [name("TABLETID", "Kitchen tablet"), name("THIRD", "Another")].into();
    looked(
        &workspace,
        cx,
        1,
        Seen {
            names: called(gave),
            names_asked: Asked::Answered,
            ..knows(Vec::new())
        },
    );
    let expected = || {
        let some = |name: &str| Some(name.to_owned());
        (
            vec![some("Kitchen tablet"), None, some("Own name")],
            Some(2),
        )
    };
    assert_eq!(names(&workspace, cx), expected());
    workspace.update(cx, |ws, cx| {
        ws.accounts[1].state = AccountState::Offline;
        cx.notify();
    });
    settle(cx);
    tell(&workspace, cx, {
        let mut read = nameless(vec![seen("tea", 1, "Tea")]);
        read.devices.push(DeviceOf {
            name: Some(text("Own name")),
            id: "THIRD".to_owned(),
            trust: DeviceTrust::Signed,
            reads: DeviceReads::Reads,
            this: false,
            facts: facts(Trust::Unset),
        });
        read
    });
    assert_eq!(names(&workspace, cx), expected());
}

/// After the button that asks for the devices, the names are asked for once
/// the view's account was answered, however late that is, once for each
/// press, and not at all where it failed.
#[gpui::test]
fn names_are_asked_for_when_the_devices_have_come(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 2);
    let read = |asked| PersonDetails {
        devices_followed: false,
        devices_askable: true,
        devices_asked: asked,
        ..nameless(vec![seen("tea", 1, "Tea")])
    };
    let empty = PersonDetails {
        devices: Vec::new(),
        ..read(Asked::No)
    };
    tell(&workspace, cx, empty.clone());
    looked(&workspace, cx, 1, knows(Vec::new()));
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["look", "turn opened online rooms"]);

    for (asked, turns) in [
        (Asked::Failed, &[][..]),
        (Asked::Answered, &["turn keys online rooms names"][..]),
    ] {
        cx.simulate_keystrokes("d");
        settle(cx);
        tell(
            &workspace,
            cx,
            PersonDetails {
                devices_asked: Asked::Running,
                ..empty.clone()
            },
        );
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), Vec::<String>::new(), "no answer yet");
        tell(&workspace, cx, read(asked));
        tell(&workspace, cx, read(asked));
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), turns, "{asked:?}");
    }

    // A refresh while the devices are still asked for takes nothing away.
    cx.simulate_keystrokes("d");
    settle(cx);
    let running = PersonDetails {
        devices_asked: Asked::Running,
        ..empty
    };
    tell(&workspace, cx, running);
    cx.simulate_keystrokes("r");
    settle(cx);
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["turn refreshed online rooms"]);
    tell(&workspace, cx, read(Asked::Answered));
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["turn keys online rooms names"]);
}

/// By default, and with "never", the other accounts ask nothing when the view
/// opens and when its devices are asked for, and the view says so. A refresh
/// has them ask by default, and not with "never" (D1204).
#[gpui::test]
fn the_others_ask_only_as_is_set(cx: &mut TestAppContext) {
    for when in [None, Some("on-refresh"), Some("never")] {
        let mut cx = cx.clone();
        if let Some(when) = when {
            asking(when, &mut cx);
        }
        let asks = when != Some("never");
        let (workspace, heard, cx) = viewed_as_set(&mut cx, 2);
        let met = || nameless(vec![seen("tea", 1, "Tea")]);
        tell(&workspace, cx, met());
        looked(&workspace, cx, 1, knows(vec![seen("yarn", 42, "Yarn")]));
        cx.simulate_keystrokes("d");
        settle(cx);
        tell(&workspace, cx, met());
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), ["look"], "{when:?}");
        let (rooms, _, note) = lists(&workspace, cx);
        assert_eq!(rooms.len(), 2, "what this computer knows is there");
        let note = note.expect("it says so");
        assert!(note.contains("this computer knows of"), "{note}");
        assert_eq!(note.contains("Refresh asks"), asks, "{note}");

        cx.simulate_keystrokes("r");
        settle(cx);
        wait(cx, LONG);
        let turn = "turn refreshed online rooms names".to_owned();
        let turns: Vec<String> = asks.then_some(turn).into_iter().collect();
        assert_eq!(said(&heard[1]), turns, "{when:?}");
        let (_, _, note) = lists(&workspace, cx);
        let still = note.is_some_and(|note| note.contains("this computer knows of"));
        assert_eq!(still, !asks, "{when:?}");
    }
}

/// An account whose turn is still to come when the user sets "never" asks
/// nothing any more, and the view says what the setting says now (D1204).
#[gpui::test]
fn never_counts_for_turns_that_wait(cx: &mut TestAppContext) {
    asking("on-refresh", cx);
    let (workspace, heard, cx) = viewed_as_set(cx, 2);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    looked(&workspace, cx, 1, knows(vec![seen("yarn", 42, "Yarn")]));
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), ["look"]);
    let (_, _, note) = lists(&workspace, cx);
    assert!(note.is_some_and(|note| note.contains("Refresh asks")));

    cx.simulate_keystrokes("r");
    cx.run_until_parked();
    assert_eq!(said(&heard[1]), Vec::<String>::new(), "its turn is later");
    let edit = Edit {
        target: Target::Application,
        condition: None,
        key: "privacy.people.other_accounts".to_owned(),
        op: EditOp::Set("never".into()),
    };
    cx.update(|_, cx| {
        let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
        written.expect("written");
    });
    wait(cx, LONG);
    assert_eq!(said(&heard[1]), Vec::<String>::new());
}

/// Somebody the view's account has not met, as a link may name them: the
/// others ask nothing until the user asks again (PV-39, D714). That the
/// account learns of a room it shares with them changes nothing: whoever wrote
/// the link can bring them into one after the click (B724).
#[gpui::test]
fn nobody_else_asks_about_a_stranger(cx: &mut TestAppContext) {
    for learns in [true, false] {
        let mut cx = cx.clone();
        let (workspace, heard, cx) = viewed(&mut cx, 2);
        let stranger = || nameless(vec![without(seen("tea", 1, "Tea"))]);
        tell(&workspace, cx, stranger());
        // What another account knows of them changes nothing.
        looked(&workspace, cx, 1, knows(vec![seen("yarn", 42, "Yarn")]));
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), ["look"]);
        let (_, _, note) = lists(&workspace, cx);
        assert!(note.is_some_and(|note| note.contains("were not asked")));
        if learns {
            tell(&workspace, cx, nameless(vec![seen("tea", 1, "Tea")]));
            settle(cx);
            wait(cx, LONG);
            assert_eq!(said(&heard[1]), Vec::<String>::new(), "met too late");
        }
        cx.simulate_keystrokes("r");
        let turn = "turn refreshed online rooms names";
        settle(cx);
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), [turn]);
        tell(&workspace, cx, stranger());
        wait(cx, LONG);
        assert_eq!(said(&heard[1]), Vec::<String>::new(), "once");
    }
}

/// The picture of a room is asked for through the view's own account alone,
/// which the user looks through. The others ask for nothing but at their
/// turns, so a room only they are in shows its initials (D442).
#[gpui::test]
fn drawing_the_rooms_has_no_other_account_ask(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = viewed(cx, 2);
    let pictured = |id: &str, room, name: &str, avatar| SeenRoom {
        face: Face {
            avatar: Some(AvatarKey(avatar)),
            ..Face::default()
        },
        ..seen(id, room, name)
    };
    tell(&workspace, cx, in_rooms(vec![pictured("tea", 1, "Tea", 7)]));
    assert!(said(&heard[0]).contains(&"pictures 7".to_owned()));
    let theirs = vec![
        pictured("tea", 41, "Tea", 17),
        pictured("yarn", 42, "Yarn", 18),
    ];
    looked(&workspace, cx, 1, knows(theirs));
    // The one both are in opens as the other account now.
    cx.simulate_keystrokes("shift-j a");
    settle(cx);
    wait(cx, LONG);
    assert_eq!(lists(&workspace, cx).0[0].account, 2);
    assert_eq!(said(&heard[1]), ["look", "turn opened online rooms"]);
}

/// Spaces stand in a group of their own after the rooms, and the keys go
/// through both. A space of the account's strip is shown in the navigator.
#[gpui::test]
fn spaces_stand_in_a_group_of_their_own(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 2);
    let space = |id: &str, room, name: &str| SeenRoom {
        space: true,
        ..seen(id, room, name)
    };
    let rooms = vec![space("arts", 3, "Arts"), seen("tea", 1, "Tea")];
    tell(&workspace, cx, in_rooms(rooms));
    looked(&workspace, cx, 1, knows(vec![space("arts", 30, "Arts")]));
    let (rooms, spaces, _) = lists(&workspace, cx);
    assert_eq!(badges(&rooms), [("Tea", 1, &[1][..])]);
    assert_eq!(badges(&spaces), [("Arts", 1, &[1, 2][..])]);
    workspace.update(cx, |ws, _| {
        ws.accounts[1].strip.push_back(SpaceTab {
            space: RoomKey(30),
            name: "Arts".to_owned(),
            face: Face::default(),
        });
    });
    cx.simulate_keystrokes("shift-j shift-j a enter");
    settle(cx);
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.nav.account, 1);
        let shown = super::super::navigator::tab_key(ws.nav.tab);
        assert_eq!(shown, "30");
    });
}

/// The role stands with each room, a level without a name as its number, and
/// so does the name the person has only there. The view's own facts name no
/// role, and a room only where the person is not in it (D443).
#[gpui::test]
fn a_role_belongs_to_its_room(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 1);
    let with = |id: &str, room, role, nick: Option<&str>| SeenRoom {
        role,
        nick: nick.map(text),
        ..seen(id, room, id)
    };
    let there = |role, power, everyone| {
        Some(RoleThere {
            role,
            power,
            everyone,
        })
    };
    let level = |role, level| there(role, Power::Level(level), 0);
    tell(
        &workspace,
        cx,
        in_rooms(vec![
            with("a", 1, level(Role::Moderator, 50), Some("Hana")),
            with("b", 2, level(Role::User, 30), Some("Hana S.")),
            with("c", 3, there(Role::Creator, Power::Creator, 0), None),
            with("d", 4, None, None),
            // Whoever has no level of their own has 10 in this one.
            with("e", 5, there(Role::User, Power::Level(10), 10), None),
        ]),
    );
    let (rooms, _, _) = lists(&workspace, cx);
    let said: Vec<_> = rooms
        .iter()
        .map(|room| (room.role, room.power, room.nick.as_deref()))
        .collect();
    assert_eq!(
        said,
        [
            (Some("moderator"), Some(50), None),
            (Some("user"), Some(30), Some("Hana S.")),
            (Some("creator"), None, None),
            (None, None, None),
            (Some("user"), Some(10), None),
        ]
    );
    let panel = focused(&workspace, cx).0.raw();
    let drawn = |cx: &mut VisualTestContext, room: u64| {
        let role: &'static str = format!("person-{panel}-role-{room}").leak();
        cx.debug_bounds(role).is_some()
    };
    assert!(drawn(cx, rooms[0].room) && drawn(cx, rooms[2].room));
    assert!(!drawn(cx, rooms[3].room), "nothing is made up");

    let facts = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.debug_a11y_tree_json())
            .expect("the tree is there")
    };
    let read = facts(cx);
    assert!(read.contains("Moderator, power level 50"));
    assert!(read.contains("Power level 30"));
    assert!(read.contains("Member, power level 10"));
    assert!(!read.contains("Membership:"), "they are in the room");
    let banned = PersonDetails {
        membership: Some(Membership::Banned),
        ..in_rooms(Vec::new())
    };
    tell(&workspace, cx, banned);
    assert!(facts(cx).contains("Membership: Banned from general"));
}

/// `person::OpenRoom` takes a room and an account, as a script gives them, and
/// refuses an account that is not in the room.
#[gpui::test]
fn the_action_names_a_room_and_an_account(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = viewed(cx, 2);
    tell(&workspace, cx, in_rooms(vec![seen("tea", 1, "Tea")]));
    looked(&workspace, cx, 1, knows(vec![seen("tea", 41, "Tea")]));
    let room = lists(&workspace, cx).0[0].room;
    for account in [0, 3] {
        cx.dispatch_action(person::OpenRoom {
            room: Some(room),
            account: Some(account),
        });
        settle(cx);
        assert_eq!(
            status(&workspace, cx).as_deref(),
            Some("Refused: that account is not in the room")
        );
    }
    cx.dispatch_action(person::OpenRoom {
        room: Some(room),
        account: Some(2),
    });
    settle(cx);
    assert_eq!(
        focused(&workspace, cx).1,
        PanelKind::Timeline(1, RoomKey(41))
    );
}
