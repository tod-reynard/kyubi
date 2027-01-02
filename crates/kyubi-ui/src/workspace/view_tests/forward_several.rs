// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of forwarding a message to several rooms (`forward.rs`,
//! D235), with the two fake accounts of the tests of a broadcast: the rooms
//! are ticked in the list by keyboard alone and by mouse alone, `enter`
//! with nothing ticked forwards to one room as ever, and what is sent goes
//! by the rules of a broadcast.

use std::sync::atomic::Ordering;

use eyeball_im::VectorDiff;
use gpui::{Modifiers, TestAppContext};
use kyubi_core::account_state::AccountState;
use kyubi_matrix::account::attachments::Item;
use kyubi_matrix::account::mentions::ReadAs;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};

use super::broadcast::{Home, keep_out};
use super::forward::{file, text};
use super::rich::{draw, html_row};
use crate::palette::Listing;
use crate::workspace::Workspace;
use crate::workspace::attachment_review::ReviewStep;
use crate::workspace::switcher::Destination;

/// The window of a broadcast's tests, whose first panel shows `rows`, the
/// last selected, with every room in the accounts' room lists.
fn home(cx: &mut TestAppContext, rows: Vec<TimelineRow>) -> Home<'_> {
    let mut home = Home::new(cx);
    home.module(true);
    let kitchen = home.one.room("kitchen");
    let selected = rows.last().expect("a message").key;
    let panel = home.panel;
    let lists = [
        (0, vec!["kitchen", "garden", "lobby"]),
        (1, vec!["kitchen", "attic"]),
    ];
    let lists = lists.map(|(at, names)| {
        let account = [&home.one, &home.two][at];
        let entry = |name: &&str| {
            let mut entry = home.entry.clone();
            entry.room = account.room(name);
            entry.name = (*name).to_owned();
            entry
        };
        names.iter().map(entry).collect::<Vec<_>>()
    });
    home.workspace.update(home.cx, |ws, cx| {
        for (at, list) in lists.into_iter().enumerate() {
            ws.accounts[at].rooms = list.into_iter().collect();
        }
        let reset = VectorDiff::Reset {
            values: rows.into_iter().collect(),
        };
        let batch = ws.accounts[0].apply_timeline(kitchen, vec![reset], &[]);
        ws.timeline_batch(0, kitchen, &batch, cx);
        ws.select_message(panel, selected);
        cx.notify();
    });
    home.cx.run_until_parked();
    home.workspace.update_in(home.cx, Workspace::sync_focus);
    settle(&mut home);
    home
}

fn settle(home: &mut Home<'_>) {
    draw(home.cx);
    home.cx.run_until_parked();
}

/// The list that asks for the rooms, by its rooms' names with a mark at
/// each that is ticked; none while it is closed.
fn list(home: &mut Home<'_>) -> Option<Vec<String>> {
    settle(home);
    home.workspace.read_with(home.cx, |ws, cx| {
        let palette = ws.palette.as_ref()?.read(cx);
        (palette.listing() == Listing::Forward).then(|| {
            let ticked = |to: &Destination| ws.forward_tick(*to).is_some_and(|t| t.ticked);
            let mut names: Vec<String> = palette
                .shown_places()
                .into_iter()
                .map(|(to, name)| format!("{}{name}", if ticked(&to) { "+" } else { "" }))
                .collect();
            names.sort();
            names
        })
    })
}

fn ticks(home: &mut Home<'_>) -> Option<usize> {
    home.workspace
        .read_with(home.cx, |ws, _| ws.forward_ticks())
}

/// Finds `query` and ticks the first room that matches.
fn tick(home: &mut Home<'_>, query: &str) {
    home.keys("secondary-a backspace");
    home.cx.simulate_input(query);
    settle(home);
    home.keys("tab");
}

/// The part of the list's row of `room` of the account at `account`.
fn row(home: &Home<'_>, account: usize, room: &str, part: &str) -> &'static str {
    let room = [&home.one, &home.two][account].room(room);
    let to = Destination::Room(account, room).name();
    Box::leak(format!("kyubi.switcher.item.{to}{part}").into_boxed_str())
}

/// By keyboard alone: `tab` ticks a room of each account, `enter` then
/// ticks too and sends nothing, and the key of a broadcast sends. Two
/// accounts are asked about; going back finds the ticks again. Each account
/// then sends the text as it was, and the window stays where it was.
#[gpui::test]
fn a_message_is_forwarded_to_the_ticked_rooms(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at *six*")]);
    home.keys("g f");
    assert_eq!(ticks(&mut home), Some(0));
    tick(&mut home, "garden");
    tick(&mut home, "attic");
    tick(&mut home, "lobby");
    home.keys("enter");
    home.keys("secondary-a backspace");
    let ticked = ["+attic", "+garden", "kitchen", "kitchen", "lobby"];
    assert_eq!(list(&mut home).expect("still open"), ticked);
    assert!(home.one.out().is_empty() && home.two.out().is_empty());

    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"), "two accounts: it asks");
    assert_eq!(list(&mut home), None);
    home.keys("escape");
    assert_eq!(list(&mut home).expect("open again"), ticked);
    home.keys("secondary-enter");
    home.keys("ctrl-enter");
    assert_eq!(home.snap().expect("a run").flow, None);
    assert_eq!(home.one.out(), ["garden"]);
    assert_eq!(home.two.out(), ["attic"]);
    let as_it_was = home.one.sends.lock().expect("the sends")[0].body.read_as == ReadAs::Typed;
    assert!(as_it_was, "a text without formatting is sent as typed");
    let sent = home.one.end(home.cx, true);
    assert_eq!(sent, ("see you at *six*".to_owned(), true, false));
    home.two.end(home.cx, true);
    assert_eq!(home.status().as_deref(), Some("Sent to 2 rooms"));
    assert_eq!(home.draft(), "");
    let panel = home.panel;
    let at = home
        .workspace
        .read_with(home.cx, |ws, _| ws.layout.focused_panel());
    assert_eq!(at, panel);
}

/// `enter` with nothing ticked forwards to one room as it always did, and
/// no account sends anything.
#[gpui::test]
fn one_room_is_as_quick_as_before(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.keys("g f");
    home.cx.simulate_input("garden");
    settle(&mut home);
    home.keys("enter");
    assert_eq!(list(&mut home), None);
    assert_eq!(home.snap(), None, "nothing is left of the list");
    let garden = home.one.room("garden");
    let shown = home.workspace.read_with(home.cx, |ws, _| {
        ws.message_panel(ws.layout.focused_panel())
            .map(|at| (at.account, at.room))
    });
    assert_eq!(shown, Some((0, garden)));
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// A room its settings keep out (D237) cannot be ticked for a forward, and
/// says why. Forwarding to it alone, with nothing ticked, works.
#[gpui::test]
fn a_room_kept_out_takes_a_forward_of_its_own(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.one.change("garden", keep_out);
    home.keys("g f");
    tick(&mut home, "garden");
    assert_eq!(ticks(&mut home), Some(0));
    let garden = home.one.room("garden");
    let barred = home.workspace.read_with(home.cx, |ws, _| {
        let tick = ws.forward_tick(Destination::Room(0, garden));
        tick.and_then(|tick| tick.barred)
    });
    assert_eq!(barred, Some("kept out by its settings"));
    home.keys("enter");
    assert_eq!(list(&mut home), None);
    let shown = home.workspace.read_with(home.cx, |ws, _| {
        ws.message_panel(ws.layout.focused_panel())
            .map(|at| (at.account, at.room))
    });
    assert_eq!(shown, Some((0, garden)));
}

/// By mouse alone: a press on a box ticks its room and opens nothing, a
/// press on a row then ticks that one, and the button sends. A room of the
/// same account asks nothing.
#[gpui::test]
fn rooms_are_ticked_with_the_mouse(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.keys("g f");
    settle(&mut home);
    let garden = row(&home, 0, "garden", ".tick");
    home.click(garden);
    assert_eq!(ticks(&mut home), Some(1));
    settle(&mut home);
    // Beside the box, on the row itself.
    let lobby = row(&home, 0, "lobby", ".tick");
    let at = home.cx.debug_bounds(lobby).expect("it is drawn");
    let beside = gpui::point(at.right() + gpui::px(60.), at.center().y);
    home.cx.simulate_click(beside, Modifiers::none());
    assert_eq!(ticks(&mut home), Some(2));
    settle(&mut home);
    home.click(garden);
    assert_eq!(ticks(&mut home), Some(1), "again unticks it");
    home.click(garden);
    settle(&mut home);
    home.click("broadcast-forward_send");
    assert_eq!(list(&mut home), None);
    assert_eq!(home.one.out(), ["lobby"], "in the order they were ticked");
    home.one.end(home.cx, true);
    assert_eq!(home.one.out(), ["garden"]);
}

/// A text with formatting keeps it in every room, and one that hides
/// something in a way no Markdown gives again goes nowhere.
#[gpui::test]
fn formatting_goes_along_and_what_is_hidden_stays_so(cx: &mut TestAppContext) {
    let bold = html_row(5, "very loud", "very <strong>loud</strong>");
    let hidden = "<span data-mx-spoiler=\"the end\">it was the cook</span>";
    let mut home = home(cx, vec![html_row(6, "it was the cook", hidden), bold]);
    home.keys("g f");
    tick(&mut home, "garden");
    home.keys("secondary-enter");
    {
        let sends = home.one.sends.lock().expect("the sends");
        assert_eq!(sends[0].body.text, "very **loud**");
        assert_eq!(sends[0].body.read_as, ReadAs::Markdown);
    }
    home.one.end(home.cx, true);

    let panel = home.panel;
    home.workspace
        .update(home.cx, |ws, _| ws.select_message(panel, RowKey(6)));
    home.keys("g f");
    tick(&mut home, "garden");
    home.keys("secondary-enter");
    assert_eq!(home.one.out(), [""; 0]);
    let said = home.status().expect("it says why");
    assert!(said.contains("hides text"), "{said}");
}

/// A room that cannot receive the message says why and cannot be ticked; it
/// can still be gone to. A tick in one account takes the same room's tick
/// in the other, so that it gets the message once.
#[gpui::test]
fn a_room_that_cannot_receive_is_not_ticked(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.one.change("garden", |room| room.read_only = true);
    home.one.change("lobby", |room| {
        room.may_send_message = false;
        room.may_send_encrypted = false;
    });
    home.keys("g f");
    tick(&mut home, "garden");
    tick(&mut home, "lobby");
    assert_eq!(ticks(&mut home), Some(0));
    let [garden, lobby] = ["garden", "lobby"].map(|name| home.one.room(name));
    let barred = home.workspace.read_with(home.cx, |ws, _| {
        [garden, lobby].map(|room| {
            let tick = ws.forward_tick(Destination::Room(0, room));
            tick.and_then(|tick| tick.barred)
        })
    });
    let why = ["read-only for this account", "you may not write here"];
    assert_eq!(barred, why.map(Some));

    home.keys("secondary-a backspace");
    let kitchens = [home.one.room("kitchen"), home.two.room("kitchen")];
    for (account, room) in kitchens.into_iter().enumerate() {
        home.workspace.update(home.cx, |ws, cx| {
            ws.tick_forward(Destination::Room(account, room), cx);
        });
    }
    assert_eq!(home.accounts(), [(2, 1)], "one room, one message");
}

/// What is ticked before the accounts have told of their rooms is ticked
/// once they have.
#[gpui::test]
fn a_tick_before_the_rooms_are_read_counts(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    let garden: RoomKey = home.one.room("garden");
    home.workspace.update_in(home.cx, |ws, window, cx| {
        ws.forward_selected(window, cx);
        ws.tick_forward(Destination::Room(0, garden), cx);
        assert_eq!(ws.forward_ticks(), Some(1));
        ws.forward_to_ticked(window, cx);
        assert!(ws.palette.is_some(), "nothing goes before they are read");
    });
    home.cx.run_until_parked();
    assert_eq!(ticks(&mut home), Some(1));
    home.keys("secondary-enter");
    assert_eq!(home.one.out(), ["garden"]);
}

/// A file is fetched once and opens in the review of the first ticked room,
/// which names all of them and has one button. That sends it to each, with
/// its caption, by the rules of a broadcast.
#[gpui::test]
fn a_file_is_reviewed_once_for_all_rooms(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", Some("the list"), None)]);
    home.keys("g f");
    tick(&mut home, "garden");
    tick(&mut home, "attic");
    home.keys("secondary-enter");
    settle(&mut home);
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
    home.panel = home
        .workspace
        .read_with(home.cx, |ws, _| ws.layout.focused_panel());
    assert_eq!(home.dialog(), (true, true));
    let garden = home.one.room("garden");
    let shown = home.workspace.read_with(home.cx, |ws, _| {
        let at = ws.message_panel(ws.layout.focused_panel()).expect("a room");
        (at.account, at.room)
    });
    assert_eq!(shown, (0, garden));

    home.keys("ctrl-enter");
    assert_eq!(home.stage(), Some("asking"), "two accounts: it asks");
    home.keys("escape");
    assert_eq!(home.dialog(), (true, true), "back to the review");
    home.keys("ctrl-enter");
    home.keys("ctrl-enter");
    for account in [&home.one, &home.two] {
        let sends = account.sends.lock().expect("the sends");
        assert_eq!(sends.len(), 1);
        assert_eq!(sends[0].body.text, "the list");
        assert!(sends[0].file.is_some());
    }
    assert!(!home.dialog().0, "the review closed when it began");
}

/// The account is asked about all the ticked rooms at once. A file that may go
/// to each as it is is sent so to each.
#[gpui::test]
fn a_file_goes_to_several_rooms_as_it_is(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", Some("the list"), None)]);
    home.one.shares.store(true, Ordering::SeqCst);
    home.keys("g f");
    tick(&mut home, "garden");
    tick(&mut home, "lobby");
    home.keys("secondary-enter");
    settle(&mut home);
    home.panel = home
        .workspace
        .read_with(home.cx, |ws, _| ws.layout.focused_panel());
    let (stage, at) = home.workspace.read_with(home.cx, |ws, cx| {
        let panel = ws.layout.focused_panel();
        let review = ws.review_snap(panel.raw(), cx).expect("a review");
        (review.stage, ws.message_panel(panel).expect("a room").room)
    });
    assert_eq!(stage, "same");
    let asked = home.one.same_for.lock().expect("the rooms").clone();
    assert_eq!(asked[0].1, at, "the room it is reviewed in comes first");
    let mut asked: Vec<_> = asked.into_iter().map(|(_, room)| room).collect();
    asked.sort_by_key(|room| room.0);
    let mut rooms = vec![home.one.room("garden"), home.one.room("lobby")];
    rooms.sort_by_key(|room| room.0);
    assert_eq!(asked, rooms);

    home.keys("enter");
    for _ in 0..2 {
        settle(&mut home);
        if home.one.sends.lock().expect("the sends").is_empty() {
            home.keys("ctrl-enter");
        }
    }
    let sends = home.one.sends.lock().expect("the sends");
    assert!(!sends.is_empty());
    for send in sends.iter() {
        let file = send.file.as_ref().expect("a file");
        assert!(matches!(file.item, Item::Same(_)));
        assert_eq!(send.body.text, "the list");
    }
}

/// With one room ticked a file goes the way of one room: its review is that
/// room's own.
#[gpui::test]
fn a_file_for_one_ticked_room_is_that_rooms(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", None, None)]);
    home.keys("g f");
    tick(&mut home, "garden");
    home.keys("secondary-enter");
    settle(&mut home);
    let rooms = home.workspace.read_with(home.cx, |ws, _| {
        let panel = ws.layout.focused_panel().raw();
        ws.review_dialogs.dialogs[&panel].rooms.len()
    });
    assert_eq!(rooms, 0);
}

/// Where sending to several rooms is off the list ticks nothing, and while
/// another message is still on its way the list says so and keeps its
/// ticks.
#[gpui::test]
fn the_list_ticks_only_where_it_may_send(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.module(false);
    home.keys("g f");
    home.keys("tab");
    assert_eq!(ticks(&mut home), None);
    home.keys("escape");
    home.module(true);
    home.keys("g f");
    tick(&mut home, "garden");
    home.keys("secondary-enter");
    assert_eq!(home.one.out(), ["garden"]);

    home.keys("g f");
    tick(&mut home, "lobby");
    home.keys("secondary-enter");
    let note = home.note().expect("it says why");
    assert!(note.contains("still being sent"), "{note}");
    assert_eq!(ticks(&mut home), Some(1));
    home.one.end(home.cx, true);
    home.keys("secondary-enter");
    assert_eq!(home.one.out(), ["lobby"]);
}

/// A message deleted while its rooms were ticked goes to none, and closing
/// the list forgets the ticks.
#[gpui::test]
fn a_message_that_is_gone_goes_to_no_room(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    home.keys("g f");
    tick(&mut home, "garden");
    home.keys("escape");
    assert_eq!(home.snap(), None);
    home.keys("g f");
    assert_eq!(ticks(&mut home), Some(0));
    tick(&mut home, "garden");
    let kitchen = home.one.room("kitchen");
    home.workspace.update(home.cx, |ws, cx| {
        let batch = ws.accounts[0].apply_timeline(kitchen, vec![VectorDiff::Clear], &[]);
        ws.timeline_batch(0, kitchen, &batch, cx);
    });
    home.keys("secondary-enter");
    assert_eq!(home.one.out(), [""; 0]);
    let said = home.status().expect("it says why");
    assert!(said.contains("is gone"), "{said}");
}

/// Ticks the garden and the attic and has the file reviewed for them.
fn review(home: &mut Home<'_>) {
    home.keys("g f");
    tick(home, "garden");
    tick(home, "attic");
    home.keys("secondary-enter");
    settle(home);
    home.panel = home
        .workspace
        .read_with(home.cx, |ws, _| ws.layout.focused_panel());
    assert_eq!(home.dialog(), (true, true));
}

/// From the press on Send on, the review is as it was when it was pressed:
/// nothing in it changes, and closing it stops the file, also while the
/// accounts are still being asked for their rooms.
#[gpui::test]
fn a_file_whose_review_is_closed_goes_nowhere(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", None, None)]);
    review(&mut home);
    let panel = home.panel;
    home.workspace.update_in(home.cx, |ws, window, cx| {
        ws.review_step(ReviewStep::Send, window, cx);
        assert!(ws.broadcasts.flow.is_some(), "the accounts are asked");
        let quality = |ws: &Workspace| {
            let draft = &ws.review_dialogs.dialogs[&panel.raw()];
            draft.original_quality
        };
        let before = quality(ws);
        ws.review_step(ReviewStep::ToggleOriginalQuality, window, cx);
        assert_eq!(quality(ws), before);
        ws.review_step(ReviewStep::Cancel, window, cx);
        assert!(ws.broadcasts.flow.is_none());
    });
    settle(&mut home);
    assert_eq!(home.snap(), None);
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
}

/// A ticked room whose account loses its connection keeps its tick and says
/// why it receives nothing now, and can be unticked. Its account is no
/// place to review a file in.
#[gpui::test]
fn a_ticked_room_that_goes_offline_can_be_unticked(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", None, None)]);
    home.keys("g f");
    tick(&mut home, "attic");
    tick(&mut home, "garden");
    tick(&mut home, "lobby");
    let attic = Destination::Room(1, home.two.room("attic"));
    let state = home.workspace.update(home.cx, |ws, cx| {
        cx.notify();
        std::mem::replace(&mut ws.accounts[1].state, AccountState::Offline)
    });
    settle(&mut home);
    let shown = |home: &mut Home<'_>| {
        let tick = home
            .workspace
            .read_with(home.cx, |ws, _| ws.forward_tick(attic));
        tick.map(|tick| (tick.ticked, tick.barred))
    };
    assert_eq!(shown(&mut home), Some((true, Some("not connected"))));
    let toggle = |home: &mut Home<'_>| {
        home.workspace
            .update(home.cx, |ws, cx| ws.tick_forward(attic, cx));
    };
    toggle(&mut home);
    assert_eq!(shown(&mut home), Some((false, Some("not connected"))));
    toggle(&mut home);
    assert_eq!(ticks(&mut home), Some(2), "and is not ticked again");

    home.workspace
        .update(home.cx, |ws, _| ws.accounts[1].state = state);
    toggle(&mut home);
    // Behind the others now, so the garden goes offline with its account.
    home.workspace.update(home.cx, |ws, _| {
        ws.accounts[0].state = AccountState::Offline;
    });
    home.keys("secondary-enter");
    settle(&mut home);
    let at = home.workspace.read_with(home.cx, |ws, _| {
        let at = ws.message_panel(ws.layout.focused_panel());
        at.map(|at| Destination::Room(at.account, at.room))
    });
    assert_eq!(at, Some(attic));
}

/// Older messages that come while the question is open leave the ticks and
/// the message alone. One that was edited meanwhile is not sent as it was.
#[gpui::test]
fn the_message_is_looked_at_again_after_the_question(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    let kitchen = home.one.room("kitchen");
    let change = |home: &mut Home<'_>, diff| {
        home.workspace.update(home.cx, |ws, cx| {
            let batch = ws.accounts[0].apply_timeline(kitchen, vec![diff], &[]);
            ws.timeline_batch(0, kitchen, &batch, cx);
        });
    };
    home.keys("g f");
    tick(&mut home, "garden");
    tick(&mut home, "attic");
    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"));
    let value = text(4, "an older one");
    change(&mut home, VectorDiff::PushFront { value });
    home.keys("escape");
    assert_eq!(ticks(&mut home), Some(2));

    home.keys("secondary-enter");
    assert_eq!(home.stage(), Some("asking"));
    let value = text(5, "see you at seven");
    change(&mut home, VectorDiff::Set { index: 1, value });
    home.keys("ctrl-enter");
    assert!(home.one.out().is_empty() && home.two.out().is_empty());
    let said = home.status().expect("it says why");
    assert!(said.contains("was changed"), "{said}");
}

/// A removed account leaves no room in a review; what is left goes to the
/// review's own room.
#[gpui::test]
fn a_removed_account_leaves_the_review(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![file(5, "notes.txt", None, None)]);
    review(&mut home);
    let panel = home.panel.raw();
    let left = home.workspace.update(home.cx, |ws, _| {
        assert_eq!(ws.review_dialogs.dialogs[&panel].rooms.len(), 2);
        ws.forget_review_account(1);
        ws.review_dialogs.dialogs[&panel].rooms.len()
    });
    assert_eq!(left, 0);
}

/// Another layout ends a list with ticks, and says so; one without has
/// nothing to lose.
#[gpui::test]
fn a_dropped_list_counts_only_with_ticks(cx: &mut TestAppContext) {
    let mut home = home(cx, vec![text(5, "see you at six")]);
    for ticked in [false, true] {
        home.keys("g f");
        if ticked {
            tick(&mut home, "garden");
        }
        let lost = home
            .workspace
            .update(home.cx, |ws, _| ws.broadcasts.forget_panels());
        assert_eq!(lost, ticked);
        home.keys("escape");
    }
}
