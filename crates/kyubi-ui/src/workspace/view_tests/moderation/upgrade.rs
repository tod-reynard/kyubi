// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of upgrading a room from its Manage view, and of the ways
//! between a room and the one that replaced it (D1266).

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{self, Own};
use kyubi_core::room_upgrade::{Line, Other, Version, Why};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::facts::RoomFactsData;
use kyubi_matrix::account::room_admin::RoomAdmin;
use kyubi_matrix::account::room_upgrade::{
    Known, Leads, Linked, Look, OfferedVersion, Place, Somebody, Upgrade, UpgradeAnswer,
};
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use tokio::sync::mpsc::UnboundedSender;

use super::{
    Heard, click, deliver, drawn, hear, manage, managed, open, open_manage, press, room, said,
    select,
};
use crate::workspace::Workspace;
use crate::workspace::upgrade::{UpgradeSnap, actions, ways};

const NEW: &str = "https://matrix.to/#/!new:example.org?via=example.org";
const OLD: &str = "https://matrix.to/#/!old:example.org?via=example.org";

fn somebody(user: u64) -> Somebody {
    Somebody {
        user: UserKey(user),
        name: Some(format!("Person {user}")),
        id: format!("@user{user}:example.org"),
    }
}

/// An encrypted room of version 10 that only the invited join: persons 3 and
/// 5 have as much power as the account, person 4 has none. It is in space 2,
/// whose list the account may change, and in space 7, whose it may not. The
/// homeserver has versions 11 and 12, and one that it does not call finished.
fn look() -> Look {
    let version = |text: &str, stable, creators| Version {
        text: text.as_bytes().to_vec(),
        stable,
        known: true,
        creators,
    };
    let offered = |text: &str, stable| OfferedVersion {
        text: text.to_owned(),
        stable,
    };
    let other = |user, level| Other {
        user,
        joined: true,
        power: moderation::Power::Level(level),
    };
    Look {
        room: RoomKey(1),
        line: Line::Upgrade,
        new_room: None,
        new_name: None,
        versions: vec![
            offered("12", true),
            offered("11", true),
            offered("13", false),
        ],
        chosen: Some(0),
        others: vec![somebody(3), somebody(4), somebody(5)],
        invite: true,
        leaders: vec![somebody(3), somebody(5)],
        places: vec![
            Place {
                space: RoomKey(2),
                name: Some("Tea society".to_owned()),
                may: true,
            },
            Place {
                space: RoomKey(7),
                name: None,
                may: false,
            },
        ],
        known: Known {
            me: UserKey(1),
            own: Own {
                joined: true,
                power: moderation::Power::Level(100),
            },
            needed: 100,
            replaced: false,
            version: Some("10".to_owned()),
            unlimited: false,
            available: Some(vec![
                version("10", true, false),
                version("11", true, false),
                version("12", true, true),
                version("13", false, true),
            ]),
            default: "12".to_owned(),
            people: vec![other(3, 100), other(4, 0), other(5, 100)],
            others: 3,
            join: JoinRule::Invite,
            encrypted: true,
        },
    }
}

/// The same room once it is replaced by room 9: person 4 is not in that yet.
fn replaced() -> Look {
    let mut look = look();
    look.line = Line::BringAlong;
    look.new_room = Some(RoomKey(9));
    look.new_name = Some("New garden".to_owned());
    look.versions = Vec::new();
    look.chosen = None;
    look.others = vec![somebody(3), somebody(5)];
    look.leaders = Vec::new();
    look.known.replaced = true;
    look
}

/// What room 1 is set to once room 9 replaced it.
fn replaced_admin() -> RoomAdmin {
    let mut admin = room(100);
    admin.version.line = Line::BringAlong;
    admin.version.linked = Linked {
        replaced: true,
        new_room: Some(leads(NEW, 9)),
        old_room: None,
    };
    admin
}

fn leads(href: &str, room: u64) -> Leads {
    Leads {
        href: href.to_owned(),
        room: RoomKey(room),
    }
}

/// The Manage view of room 1, where an upgrade would mean `look`.
fn manage_with(
    cx: &mut TestAppContext,
    look: fn() -> Look,
) -> (Entity<Workspace>, Arc<Mutex<Heard>>, &mut VisualTestContext) {
    let (workspace, heard, cx) = open(cx);
    heard.lock().expect("no thread panicked with it").look = Some(look);
    open_manage(&workspace, cx, 100);
    (workspace, heard, cx)
}

fn snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<UpgradeSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel().raw();
        let state = ws.manage.panel(panel)?;
        Some(state.upgrading.as_ref()?.snap())
    })
}

fn asked(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> UpgradeSnap {
    let snap = snap(workspace, cx).expect("the upgrade is asked about");
    assert_eq!(snap.stage, "upgrade_asked");
    snap
}

fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().expect("the tree is there")
    })
}

fn sent(heard: &Mutex<Heard>) -> usize {
    hear(heard, |h| h.upgraded.len())
}

/// The spaces and the people of an upgrade.
fn also(upgrade: &Upgrade) -> (Vec<u64>, Vec<u64>) {
    let spaces = upgrade.spaces.iter().map(|space| space.0);
    let people = upgrade.people.iter().map(|person| person.0);
    (spaces.collect(), people.collect())
}

/// By keys alone: `v` asks, which sends nothing; the version, the creators,
/// the invitations and the spaces are chosen; Enter agrees to nothing, and
/// `y` sends what was chosen and the question as it stood.
#[gpui::test]
fn a_room_is_upgraded_by_keys(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    press(cx, "v");
    let first = asked(&workspace, cx);
    assert_eq!(first.versions, ["12", "11", "13"]);
    assert!(!first.bring);
    assert_eq!(first.version, Some(0), "the recommended one");
    assert_eq!(first.creators, (2, 0), "nobody had unlimited power");
    assert_eq!((first.invite, first.spaces), ((3, true), (1, true)));
    assert_eq!(
        managed(&workspace, cx).saving,
        Some("upgrade_asked"),
        "a script can wait for it"
    );
    let read = tree(cx);
    for words in [
        "Upgrade this room?",
        "This cannot be undone.",
        "The 3 other people here are not in the new room at first, and it may take an invitation",
        "Nobody can read it from the new one.",
        "You will be the creator of the new room",
        "It stays as it is in 1 space whose list you may not change.",
        "Put the new room in this one's place in Tea society",
        "Person 3",
    ] {
        assert!(read.contains(words), "{words} in {read}");
    }
    assert!(!read.contains("example.org"), "no ID is read out: {read}");

    // The next one is not finished and has such creators, 11 has none.
    press(cx, "l l l");
    assert_eq!(asked(&workspace, cx).version, Some(2));
    let read = tree(cx);
    let words = "does not call version 13 finished";
    assert!(read.contains(words), "{read}");
    press(cx, "h");
    let eleven = asked(&workspace, cx);
    assert_eq!((eleven.version, eleven.creators), (Some(1), (0, 0)));
    assert!(!tree(cx).contains("the creator of the new room"));
    press(cx, "h c i s");
    let chosen = asked(&workspace, cx);
    assert_eq!(chosen.creators, (2, 2));
    assert_eq!((chosen.invite, chosen.spaces), ((3, false), (1, false)));
    assert!(tree(cx).contains("2 others beside you will be creators"));
    press(cx, "s enter");
    assert_eq!(sent(&heard), 0, "enter agrees to nothing");

    press(cx, "y");
    hear(&heard, |h| {
        let [upgrade] = &h.upgraded[..] else {
            panic!("one upgrade: {:?}", h.upgraded);
        };
        let agreed = upgrade.agreed.as_ref().expect("an upgrade");
        assert_eq!(upgrade.room, RoomKey(1));
        assert_eq!(agreed.wish.version, b"12");
        assert_eq!(agreed.wish.creators, [3, 5]);
        assert_eq!(agreed.question.creators, [3, 5]);
        assert!(agreed.question.shut && agreed.question.encrypted);
        assert_eq!(also(upgrade), (vec![2], vec![]));
    });
    assert_eq!(snap(&workspace, cx), None, "it is over");
    assert_eq!(managed(&workspace, cx).problems, 0);
}

/// By the mouse alone: the button beside the version, a version, one creator
/// and the boxes. Whoever could not be invited is counted in the view.
#[gpui::test]
fn a_room_is_upgraded_by_mouse(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    let press_on = |cx: &mut VisualTestContext, end: &str| {
        let at = drawn(cx, "kyubi.panel.manage.", end);
        click(cx, at);
    };
    // The line is below the fold.
    let at = managed(&workspace, cx).at("version");
    select(cx, at);
    press_on(cx, "version.upgrade");
    press_on(cx, ".upgrade.version.1");
    assert_eq!(asked(&workspace, cx).version, Some(1));
    press_on(cx, ".upgrade.version.0");
    press_on(cx, ".upgrade.creator.1");
    press_on(cx, ".upgrade.spaces");
    let chosen = asked(&workspace, cx);
    assert_eq!((chosen.version, chosen.creators), (Some(0), (2, 1)));
    press_on(cx, ".upgrade.confirm");
    hear(&heard, |h| {
        let upgrade = h.upgraded.first().expect("one upgrade");
        let agreed = upgrade.agreed.as_ref().expect("an upgrade");
        assert_eq!(agreed.wish.creators, [5]);
        assert_eq!(also(upgrade), (vec![], vec![3, 4, 5]));
    });
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(managed(&workspace, cx).problems, 1);
    assert!(tree(cx).contains("1 person was not invited"));
}

/// The question closes by Escape and by its button, and nothing was sent.
/// Nothing else in the view is changed while it is open.
#[gpui::test]
fn an_upgrade_is_given_up(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    press(cx, "v");
    let at = managed(&workspace, cx).at("level.ban");
    cx.dispatch_action(manage::Choose { line: at, value: 0 });
    cx.run_until_parked();
    assert_eq!(managed(&workspace, cx).changes, 0);
    press(cx, "escape");
    assert_eq!(snap(&workspace, cx), None);
    press(cx, "v");
    let at = drawn(cx, "kyubi.panel.manage.", ".upgrade.cancel");
    click(cx, at);
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!((sent(&heard), hear(&heard, |h| h.looked)), (0, 2));
    // A choice without a question is refused.
    cx.dispatch_action(actions::NextVersion);
    cx.run_until_parked();
    assert!(said(&workspace, cx).starts_with("Refused: no question"));
}

/// The new room is made from what the old one is set to, so what waits to be
/// saved comes first.
#[gpui::test]
fn changes_are_saved_before_an_upgrade(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    let at = managed(&workspace, cx).at("level.ban");
    select(cx, at);
    press(cx, "l v");
    assert_eq!(snap(&workspace, cx), None);
    assert!(said(&workspace, cx).contains("save or discard the changes first"));
    assert_eq!(hear(&heard, |h| h.looked), 0);
}

/// Where the room changed after the question, nothing is done and the
/// question comes again as it is now.
#[gpui::test]
fn a_changed_room_is_asked_about_again(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    press(cx, "v");
    {
        let mut heard = heard.lock().expect("no thread panicked with it");
        heard.changed = true;
        heard.look = Some(|| {
            let mut look = look();
            look.known.join = JoinRule::Public;
            look
        });
    }
    press(cx, "y");
    asked(&workspace, cx);
    let read = tree(cx);
    assert!(read.contains("nothing was done"), "{read}");
    assert!(read.contains("anybody can join it"), "{read}");
    assert_eq!(hear(&heard, |h| (h.looked, h.upgraded.len())), (2, 1));
    press(cx, "y");
    assert_eq!(snap(&workspace, cx), None);
    hear(&heard, |h| {
        let agreed = h.upgraded.last().and_then(|u| u.agreed.as_ref());
        assert!(!agreed.expect("an upgrade").question.shut);
    });
    assert_eq!(managed(&workspace, cx).problems, 1, "person 4");
}

/// The view may be closed while the task goes on: what came of it is said all
/// the same, a room that changed as such.
#[gpui::test]
fn a_changed_room_is_told_of_without_its_view(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    press(cx, "v");
    heard.lock().expect("no thread panicked with it").hold = true;
    press(cx, "y");
    workspace.update_in(cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.close(panel));
    });
    cx.run_until_parked();
    {
        let mut heard = heard.lock().expect("no thread panicked with it");
        let (_stop, channel) = heard.held.pop().expect("the upgrade is under way");
        let answers = channel.downcast::<UnboundedSender<(usize, UpgradeAnswer)>>();
        let _sent = answers
            .expect("the upgrade's")
            .send((0, UpgradeAnswer::Changed));
    }
    cx.run_until_parked();
    assert!(said(&workspace, cx).contains("so nothing was done"));
}

/// What can't be read, or isn't possible any more, is said in the view.
#[gpui::test]
fn what_cannot_be_asked_is_said(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = open(cx);
    open_manage(&workspace, cx, 100);
    press(cx, "v");
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(managed(&workspace, cx).problems, 1);
    heard.lock().expect("no thread panicked with it").look = Some(|| {
        let mut look = look();
        look.line = Line::Nothing(Why::Newest);
        look
    });
    press(cx, "v");
    assert_eq!(snap(&workspace, cx), None);
    assert_eq!(managed(&workspace, cx).problems, 1);
    assert_eq!(sent(&heard), 0);
}

/// The line says which version the room has and why it stays so; the action
/// says it too, and nothing is read.
#[gpui::test]
fn why_a_room_is_not_upgraded(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    for (why, words) in [
        (Why::NotInRoom, "you are not in it"),
        (Why::Level(100), "can upgrade it"),
        (Why::NotRead, "is not known"),
        (Why::Newest, "no newer version"),
        (Why::NotInNewRoom, "which room replaced it"),
    ] {
        let mut admin = room(100);
        admin.version.line = Line::Nothing(why);
        deliver(&workspace, cx, admin);
        let view = managed(&workspace, cx);
        assert!(view.line("version").locked, "{why:?}");
        assert!(view.line("version").value.starts_with("10"), "{why:?}");
        press(cx, "v");
        let told = said(&workspace, cx);
        assert!(told.contains(words), "{why:?}: {told}");
    }
    assert_eq!(hear(&heard, |h| h.looked), 0);
}

/// A room that is replaced already brings the others along: no version is
/// asked about, and only what is chosen is done.
#[gpui::test]
fn the_others_are_brought_along(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, replaced);
    deliver(&workspace, cx, replaced_admin());
    let value = managed(&workspace, cx).line("version").value.clone();
    assert!(value.contains("replaced"), "{value}");
    press(cx, "v");
    let view = asked(&workspace, cx);
    assert!(view.bring && view.versions.is_empty());
    assert!(tree(cx).contains("replaced by \u{201c}New garden\u{201d}"));
    assert_eq!((view.invite, view.spaces), ((2, true), (1, true)));
    press(cx, "i s y");
    assert!(said(&workspace, cx).contains("nothing is chosen"));
    assert_eq!(sent(&heard), 0);
    press(cx, "i y");
    hear(&heard, |h| {
        let upgrade = h.upgraded.first().expect("one upgrade");
        assert!(upgrade.agreed.is_none());
        assert_eq!(upgrade.new_room, Some(RoomKey(9)), "the one asked about");
        assert_eq!(also(upgrade), (vec![], vec![3, 5]));
    });
    assert_eq!(snap(&workspace, cx), None);
}

/// Where everybody is in the new room and no space is left, it says so and
/// offers nothing.
#[gpui::test]
fn nothing_is_left_to_bring_along(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, || {
        let mut look = replaced();
        look.others.clear();
        look.places.clear();
        look
    });
    deliver(&workspace, cx, replaced_admin());
    press(cx, "v");
    let tree = tree(cx);
    assert!(tree.contains("Nobody is left to invite"));
    assert!(tree.contains("Close") && !tree.contains("Bring them along"));
    press(cx, "y");
    assert_eq!(sent(&heard), 0);
    press(cx, "escape");
    assert_eq!(snap(&workspace, cx), None);
}

/// While the account reads or sends, the view says so, and Cancel stops it.
#[gpui::test]
fn an_upgrade_under_way_is_stopped(cx: &mut TestAppContext) {
    let (workspace, heard, cx) = manage_with(cx, look);
    let hold = |on| heard.lock().expect("no thread panicked with it").hold = on;
    let stage = |cx: &mut VisualTestContext| snap(&workspace, cx).map(|snap| snap.stage);
    hold(true);
    press(cx, "v");
    assert_eq!(stage(cx), Some("upgrade_looking"));
    press(cx, "escape");
    assert_eq!(stage(cx), None);
    assert!(hear(&heard, |h| h.held[0].0.asked()));
    hold(false);
    press(cx, "v");
    hold(true);
    press(cx, "y");
    assert_eq!(stage(cx), Some("upgrade_running"));
    press(cx, "v");
    assert_eq!(hear(&heard, |h| h.held.len()), 2, "one at a time");
    press(cx, "escape");
    assert!(hear(&heard, |h| h.held[1].0.asked()));
    heard
        .lock()
        .expect("no thread panicked with it")
        .held
        .clear();
    cx.run_until_parked();
    assert_eq!(stage(cx), None);
    assert!(tree(cx).contains("The room was not upgraded."));
}

/// Tells the workspace where room 1 leads.
fn lead(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, linked: Linked) {
    workspace.update_in(cx, |ws, _, cx| {
        let handle = ws.accounts.first().map(|a| Arc::clone(&a.handle));
        let event = AccountEvent::RoomFacts {
            room: RoomKey(1),
            facts: RoomFactsData {
                linked,
                ..RoomFactsData::default()
            },
        };
        let handle = handle.expect("the test's account");
        let state = AccountState::Syncing;
        let features = &mut ws.features;
        features.before_event(0, "acct-test", &handle, state, &event, cx);
        cx.notify();
    });
    cx.run_until_parked();
}

/// A replaced room says so over its composer, with the way to the new one:
/// by the button, by the action, and back. Each is a link like any other, so
/// nothing is joined without a question.
#[gpui::test]
fn a_replaced_room_leads_on(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (workspace, heard, cx) = open(cx);
    cx.dispatch_action(ways::GoToNewRoom);
    cx.run_until_parked();
    assert!(said(&workspace, cx).contains("no room replaced this one"));
    assert!(!tree(cx).contains("replaced by a newer one"));
    let linked = Linked {
        replaced: true,
        new_room: Some(leads(NEW, 9)),
        old_room: Some(leads(OLD, 8)),
    };
    lead(&workspace, cx, linked);
    let read = tree(cx);
    assert!(read.contains("replaced by a newer one"), "{read}");
    assert!(!read.contains("example.org"), "{read}");
    let at = drawn(cx, "kyubi.panel.timeline.", ".replaced.go");
    click(cx, at);
    cx.dispatch_action(ways::GoToNewRoom);
    cx.run_until_parked();
    cx.dispatch_action(ways::GoToOldRoom);
    cx.run_until_parked();
    let opened = [NEW, NEW, OLD].map(|href| (href.to_owned(), false));
    assert_eq!(hear(&heard, |h| h.opened.clone()), opened);

    // Somebody marked it as replaced and named no room that says the same.
    lead(
        &workspace,
        cx,
        Linked {
            replaced: true,
            ..Linked::default()
        },
    );
    let read = tree(cx);
    assert!(read.contains("replaced by a newer one"));
    assert!(!read.contains("Go to the new room"));
}

/// In a narrow panel the question wraps instead of leaving the view.
#[gpui::test]
fn the_question_fits_a_narrow_panel(cx: &mut TestAppContext) {
    let (workspace, _heard, cx) = manage_with(cx, look);
    press(cx, "v");
    let p = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
    for width in [320., 420., 1100.] {
        cx.simulate_resize(size(px(width), px(900.)));
        cx.run_until_parked();
        let question = cx
            .debug_bounds(format!("upgrade-{p}-question").leak())
            .expect("the question is drawn");
        for end in [".upgrade.confirm", ".upgrade.cancel", ".upgrade.version.2"] {
            let at = drawn(cx, "kyubi.panel.manage.", end);
            assert!(at.x < px(width), "{width}: {end} at {at:?}");
            assert!(at.x >= question.left(), "{width}: {end} at {at:?}");
        }
    }
}
