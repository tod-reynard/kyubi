// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what waits while another layout opens (D480). A load numbers its
//! panels afresh (LT-12), so an answer, a question or a draft of one
//! workspace must not reach the panel that has its number in the next, which
//! may be another room's or another account's; and what is kept of a
//! workspace that is not shown must neither be lost nor outlive its account.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use gpui::{ClipboardItem, Entity, Image, ImageFormat, TestAppContext, VisualTestContext};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::long_messages::LongMessage;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::{ThreadCommand, ThreadError, ThreadKey};
use kyubi_matrix::storage::AcctId;
use serde_json::json;

use super::layout_list::Asking;
use super::link_opener::Agreed;
use super::saved_layouts_tests::{
    Rooms, alone, asking, centre, click, draft, focused, kept, keys, listed, names, open,
    open_named, refusal, room, run, save, started, write,
};
use super::session_plan::Saving;
use super::{PanelKind, Workspace};
use crate::actions;

/// The answer the first message `rooms` was asked to send waits for.
fn sent(rooms: &Rooms, answer: Result<(), SendError>, cx: &mut VisualTestContext) {
    let sent = rooms.take(|c| matches!(c, Command::SendText { .. }));
    let Some(Command::SendText { done, .. }) = sent else {
        panic!("a message is on its way");
    };
    done.send(answer).expect("it is waited for");
    cx.run_until_parked();
}

/// Sends the draft of the focused panel.
fn send(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let panel = focused(workspace, cx);
    workspace.update_in(cx, |ws, window, cx| ws.send_from(panel, window, cx));
    cx.run_until_parked();
}

/// The panels whose sends wait for the user, and those that are sending.
fn waiting(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<u64>, Vec<u64>) {
    cx.update(|_, cx| {
        let ui = &workspace.read(cx).timeline_ui;
        let of = |f: &dyn Fn(&super::row_actions::TimelineUi) -> bool| {
            ui.iter().filter(|(_, u)| f(u)).map(|(p, _)| *p).collect()
        };
        (
            of(&|u| u.send_confirm.is_some()),
            of(&|u| !u.sends.is_empty()),
        )
    })
}

fn says(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let status = &workspace.read(cx).status;
        status
            .as_ref()
            .map_or_else(String::new, |s| s.text().to_string())
    })
}

/// Saves two layouts of one panel each, with one number: `one` with room 1 of
/// the first account and `other` with room 5 of account `account`, and opens
/// `one`.
fn alike(workspace: &Entity<Workspace>, account: usize, cx: &mut VisualTestContext) {
    open(workspace, 0, 1, cx);
    save(cx, "one");
    open(workspace, account, 5, cx);
    open(workspace, 0, 1, cx);
    run(cx, actions::Close);
    save(cx, "other");
    open_named(cx, "one");
    assert_eq!(centre(workspace, cx).concat(), [room(0, 1)]);
}

/// A message on its way while another layout opens: its answer goes to the
/// panel it was sent from, in the previous workspace, though the one shown
/// has a panel of that number, of another account; and the question it asks
/// is there when the user goes back.
#[gpui::test]
fn an_answer_goes_to_the_panel_it_was_sent_from(cx: &mut TestAppContext) {
    let (one, two) = (
        Rooms::new(AcctId::new_random()),
        Rooms::new(AcctId::new_random()),
    );
    let (workspace, cx) = started(cx, vec![Arc::clone(&one), two]);
    alike(&workspace, 1, cx);
    write(&workspace, "hello", cx);
    send(&workspace, cx);
    let from = focused(&workspace, cx).raw();
    assert_eq!(waiting(&workspace, cx).1, [from]);

    open_named(cx, "other");
    assert_eq!(centre(&workspace, cx).concat(), [room(1, 5)]);
    assert_eq!(focused(&workspace, cx).raw(), from, "the same number");
    assert_eq!(waiting(&workspace, cx), (vec![], vec![]));
    write(&workspace, "hello", cx);
    sent(&one, Err(SendError::ConfirmSend), cx);
    assert_eq!(waiting(&workspace, cx), (vec![], vec![]), "not its panel");
    assert!(says(&workspace, cx).contains("previous layout"));

    open_named(cx, "previous");
    assert_eq!(waiting(&workspace, cx), (vec![from], vec![]));
    assert_eq!(draft(&workspace, cx).as_deref(), Some("hello"));
    workspace.update_in(cx, Workspace::send_confirm_continue);
    cx.run_until_parked();
    open_named(cx, "other");
    write(&workspace, "hello", cx);
    sent(&one, Ok(()), cx);
    assert_eq!(draft(&workspace, cx).as_deref(), Some("hello"), "another's");
    open_named(cx, "previous");
    assert_eq!(draft(&workspace, cx).as_deref(), Some(""), "it went out");
    assert_eq!(waiting(&workspace, cx), (vec![], vec![]));
}

/// The question about a long message goes to the panel it was sent from too,
/// though a layout opens while the account is still asked where the setting
/// comes from (D670); and it cannot be asked where that panel has closed.
#[gpui::test]
fn the_question_about_a_long_message_goes_where_it_was_sent(cx: &mut TestAppContext) {
    let (one, two) = (
        Rooms::new(AcctId::new_random()),
        Rooms::new(AcctId::new_random()),
    );
    let (workspace, cx) = started(cx, vec![Arc::clone(&one), two]);
    let long = || {
        Err(SendError::Long(LongMessage {
            characters: 5000,
            lines: 1,
            message: true,
            loses: None,
        }))
    };
    let report = |cx: &mut VisualTestContext| {
        let asked = one.take(|c| matches!(c, Command::ReportRoomSettings { .. }));
        let Some(Command::ReportRoomSettings { done, .. }) = asked else {
            panic!("the account is asked about the setting");
        };
        done.send(Ok(())).expect("it is waited for");
        cx.run_until_parked();
    };
    alike(&workspace, 1, cx);
    write(&workspace, "hello", cx);
    send(&workspace, cx);
    let from = focused(&workspace, cx).raw();
    sent(&one, long(), cx);
    assert_eq!(waiting(&workspace, cx).0, Vec::<u64>::new(), "not yet");

    open_named(cx, "other");
    assert_eq!(focused(&workspace, cx).raw(), from, "the same number");
    report(cx);
    assert_eq!(waiting(&workspace, cx), (vec![], vec![]), "not its panel");
    assert!(says(&workspace, cx).contains("previous layout"));

    open_named(cx, "previous");
    assert_eq!(waiting(&workspace, cx), (vec![from], vec![]));
    assert_eq!(draft(&workspace, cx).as_deref(), Some("hello"));
    workspace.update_in(cx, Workspace::send_confirm_cancel);
    send(&workspace, cx);
    sent(&one, long(), cx);
    run(cx, actions::Close);
    report(cx);
    assert!(says(&workspace, cx).starts_with("Not sent"));
    assert_eq!(waiting(&workspace, cx).0, Vec::<u64>::new());
}

/// A message on its way whose room goes along into the layout that opens: the
/// answer clears the draft where it is now.
#[gpui::test]
fn an_answer_follows_a_draft_that_was_carried(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    open(&workspace, 0, 2, cx);
    open(&workspace, 0, 1, cx);
    write(&workspace, "hello", cx);
    send(&workspace, cx);
    open_named(cx, "two chats");
    assert_eq!(draft(&workspace, cx).as_deref(), Some("hello"));
    assert_eq!(waiting(&workspace, cx).1.len(), 1);
    sent(&rooms, Ok(()), cx);
    assert_eq!(draft(&workspace, cx).as_deref(), Some(""));
    assert_eq!(waiting(&workspace, cx).1, Vec::<u64>::new());
}

/// The question of a send whose panel has closed since cannot be asked, which
/// is said.
#[gpui::test]
fn a_send_whose_panel_closed_says_it_did_not_go_out(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    open(&workspace, 0, 1, cx);
    write(&workspace, "hello", cx);
    send(&workspace, cx);
    run(cx, actions::Close);
    sent(&rooms, Err(SendError::ConfirmSend), cx);
    assert!(says(&workspace, cx).starts_with("Not sent"));
    assert_eq!(waiting(&workspace, cx).0, Vec::<u64>::new());
}

/// A room has one draft, whichever layout shows it (D412): what is written in
/// one is there in the next, and what is changed there is in the previous one
/// when it comes back.
#[gpui::test]
fn a_room_has_one_draft_in_every_layout(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 5, cx);
    save(cx, "other");
    run(cx, actions::ResetLayout);
    open(&workspace, 0, 1, cx);
    write(&workspace, "first", cx);
    open_named(cx, "other");
    open(&workspace, 0, 1, cx);
    assert_eq!(draft(&workspace, cx).as_deref(), Some("first"));
    write(&workspace, "second", cx);
    for _ in 0..3 {
        open_named(cx, "previous");
        assert_eq!(draft(&workspace, cx).as_deref(), Some("second"));
    }
}

/// A draft that waits for the user's answer in the previous layout is not sent
/// from the one shown too, where it would go out twice; once it was answered
/// there, it is.
#[gpui::test]
fn a_draft_asked_about_in_the_previous_layout_is_not_sent_twice(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    alike(&workspace, 0, cx);
    write(&workspace, "hello", cx);
    send(&workspace, cx);
    sent(&rooms, Err(SendError::ConfirmSend), cx);
    open_named(cx, "other");
    open(&workspace, 0, 1, cx);
    assert_eq!(draft(&workspace, cx).as_deref(), Some("hello"));
    send(&workspace, cx);
    let again = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        rooms.take(|c| matches!(c, Command::SendText { .. }))
    };
    assert!(again(cx).is_none());
    assert!(says(&workspace, cx).contains("previous layout already asks"));

    open_named(cx, "previous");
    workspace.update_in(cx, Workspace::send_confirm_cancel);
    open_named(cx, "previous");
    send(&workspace, cx);
    assert!(again(cx).is_some());
}

fn thread_panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let mut panels = ws.layout.panels().into_iter();
        panels
            .find(|p| matches!(ws.panel_kind(*p), PanelKind::Thread(..)))
            .expect("a thread is open")
    })
}

fn reply(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    let panel = thread_panel(workspace, cx);
    cx.update(|_, cx| {
        let composer = workspace.read(cx).thread_composer(panel);
        composer.expect("a composer").read(cx).value().to_string()
    })
}

/// A reply being written in a thread is there when its workspace comes back,
/// and so is the question it asks when its answer came meanwhile.
#[gpui::test]
fn a_thread_keeps_its_reply(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    open(&workspace, 0, 1, cx);
    let from = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let panel = thread_panel(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let composer = ws.thread_composer(panel).expect("a composer");
        composer.update(cx, |state, cx| state.set_value("a reply", window, cx));
        ws.send_from(panel, window, cx);
    });
    cx.run_until_parked();
    open(&workspace, 0, 1, cx);
    run(cx, actions::ResetLayout);
    let sent = rooms.take(|c| matches!(c, Command::Threads(ThreadCommand::Send { .. })));
    let Some(Command::Threads(ThreadCommand::Send { done, .. })) = sent else {
        panic!("a reply is on its way");
    };
    done.send(Err(ThreadError::SendAs(SendError::ConfirmSend)))
        .expect("it is waited for");
    cx.run_until_parked();
    assert!(says(&workspace, cx).contains("previous layout"));

    open_named(cx, "previous");
    assert_eq!(reply(&workspace, cx), "a reply");
    let panel = thread_panel(&workspace, cx);
    cx.update(|_, cx| assert!(workspace.read(cx).thread_send_confirming(panel.raw())));
}

/// What a reaction to a thread's message asks waits with its thread in a
/// workspace that was replaced (D614). An answer that comes while the thread
/// is not shown asks nothing and says that the reaction was not sent.
#[gpui::test]
fn a_waiting_reaction_goes_with_its_thread(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    open(&workspace, 0, 1, cx);
    let from = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    cx.run_until_parked();
    let panel = thread_panel(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(panel).expect("a thread");
        let row = super::view_tests::message_row(2, false);
        ws.react_at(at, "+".to_owned(), &row, window, cx);
    });
    cx.run_until_parked();
    let answer = |cx: &mut VisualTestContext| {
        let sent = rooms.take(|c| matches!(c, Command::React { .. }));
        let Some(Command::React { done, .. }) = sent else {
            panic!("a reaction is on its way");
        };
        done.send(Err(SendError::ConfirmSend))
            .expect("it is waited for");
        cx.run_until_parked();
    };
    let asks = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| workspace.read(cx).thread_send_confirming(panel.raw()))
    };
    answer(cx);
    assert!(asks(cx));

    open(&workspace, 0, 1, cx);
    run(cx, actions::ResetLayout);
    assert!(!asks(cx), "the thread is not shown");
    open_named(cx, "previous");
    assert_eq!(thread_panel(&workspace, cx), panel);
    assert!(asks(cx));

    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(panel.raw(), window, cx);
    });
    cx.dispatch_action(crate::accounts::send_as::Confirm);
    cx.run_until_parked();
    assert!(!asks(cx));
    open(&workspace, 0, 1, cx);
    run(cx, actions::ResetLayout);
    answer(cx);
    assert_eq!(says(&workspace, cx), super::send_as::PANEL_GONE);
    open_named(cx, "previous");
    assert!(!asks(cx));
}

/// A question, and an answer that would ask one, stay with the panel they are
/// about: a layout that opens shows none of them.
#[gpui::test]
fn no_question_goes_to_another_panel(cx: &mut TestAppContext) {
    let (one, two) = (
        Rooms::new(AcctId::new_random()),
        Rooms::new(AcctId::new_random()),
    );
    let (workspace, cx) = started(cx, vec![Arc::clone(&one), two]);
    alike(&workspace, 1, cx);
    let from = focused(&workspace, cx).raw();
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_invite(window, cx);
        let href = "matrix:roomid/room:example.org".to_owned();
        ws.send_link(from, 0, href, Agreed::No, window, cx);
    });
    cx.run_until_parked();
    open_named(cx, "other");
    assert_eq!(focused(&workspace, cx).raw(), from, "the same number");
    let asked = one.take(|c| matches!(c, Command::Links(_)));
    let Some(Command::Links(LinkCommand::Open { done, .. })) = asked else {
        panic!("the link was asked about");
    };
    done.send(Ok(LinkTarget::AskJoin))
        .expect("it is waited for");
    cx.run_until_parked();
    workspace.update(cx, |ws, cx| {
        assert!(ws.invite_snap(from, cx).is_none());
        assert!(ws.timeline_ui.values().all(|ui| ui.link.is_none()));
    });
    assert!(says(&workspace, cx).contains("another layout"));
}

/// A save keeps what was open when it was asked for, however long an account
/// takes to name its rooms; meanwhile there is no second one, and a list
/// opened since stays.
#[gpui::test]
fn a_save_keeps_what_was_open_when_it_was_asked_for(cx: &mut TestAppContext) {
    let rooms = Rooms::new(AcctId::new_random());
    let (workspace, cx) = started(cx, vec![Arc::clone(&rooms)]);
    alike(&workspace, 0, cx);
    open(&workspace, 0, 3, cx);
    rooms.slow.store(true, Ordering::Relaxed);
    save(cx, "first");
    save(cx, "second");
    assert!(says(&workspace, cx).contains("being saved"));
    open_named(cx, "other");
    run(cx, actions::OpenLayout::default());
    assert!(rooms.name());
    cx.run_until_parked();
    assert_eq!(names(&workspace, cx), ["one", "other", "first"]);
    assert_eq!(asking(&workspace, cx), Some(Asking::Which), "still open");
    run(cx, actions::OpenLayout::default());
    run(cx, actions::ResetLayout);
    open_named(cx, "first");
    assert_eq!(centre(&workspace, cx).concat(), [room(0, 1), room(0, 3)]);
    save(cx, "second");
    assert_eq!(names(&workspace, cx).len(), 4);
}

/// Nothing of an account that left stays in memory with the workspace that is
/// not shown: no draft, no member list and no panel kept for it.
#[gpui::test]
fn an_account_that_left_leaves_no_draft(cx: &mut TestAppContext) {
    let (a, b) = (AcctId::new_random(), AcctId::new_random());
    let (one, two) = (Rooms::new(a), Rooms::new(b));
    let (workspace, cx) = started(cx, vec![one, two]);
    open(&workspace, 0, 1, cx);
    write(&workspace, "a secret", cx);
    run(cx, actions::ResetLayout);
    open(&workspace, 1, 5, cx);
    let drafts = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let previous = workspace.read(cx).session.previous.as_ref();
            let state = &previous.expect("one was replaced").timelines;
            state.composers.len() + state.ui.len()
        })
    };
    // The room read went along; the way back takes it to the previous one.
    open_named(cx, "previous");
    open_named(cx, "previous");
    let before = drafts(cx);
    assert!(before > 0);
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.part_with(0, window, cx).is_some());
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let previous = ws.session.previous.as_ref().expect("still there");
        let live: Vec<u64> = previous.layout.panels().iter().map(PanelId::raw).collect();
        let state = &previous.timelines;
        assert!(state.composers.keys().all(|p| live.contains(p)));
        assert!(state.ui.keys().all(|p| live.contains(p)));
        assert!(ws.session.kept.values().all(|k| k.account != Some(0)));
    });
}

/// While the file of the layouts cannot be written, nothing says that a
/// layout was renamed or deleted.
#[gpui::test]
fn nothing_changes_while_the_file_cannot_be_written(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    save(cx, "a");
    workspace.update(cx, |ws, _| ws.session.saving = Saving::Off);
    run(cx, actions::OpenLayout::default());
    let name = || "a".to_owned();
    run(
        cx,
        actions::RenameLayout {
            name: name(),
            to: Some("b".to_owned()),
            place: None,
        },
    );
    assert!(refusal(&workspace, cx).is_some_and(|why| why.contains("cannot be changed")));
    run(
        cx,
        actions::DeleteLayout {
            name: name(),
            place: None,
        },
    );
    assert!(refusal(&workspace, cx).is_some_and(|why| why.contains("cannot be changed")));
    assert_eq!(names(&workspace, cx), ["a"]);
}

/// A picture pasted for one room is not attached for the room that has its
/// panel's number in the layout opened while it was made ready, and a menu
/// and a question about a room close with the workspace they were opened in.
#[gpui::test]
fn a_pasted_picture_a_menu_and_a_question_stay_behind(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    alike(&workspace, 0, cx);
    run(cx, crate::workspace::quiet::actions::Mute::default());
    let asks =
        |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.quiet.dialog.is_some());
    assert!(asks(cx), "how long to mute for");
    open_named(cx, "other");
    assert!(!asks(cx));
    open_named(cx, "one");
    run(cx, crate::workspace::context_menu::actions::Open::default());
    let menu = |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.menu.is_some());
    assert!(menu(cx));
    let panel = focused(&workspace, cx);
    let picture = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
    workspace.update_in(cx, |ws, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_image(&picture));
        assert!(ws.paste_attachment(panel, window, cx));
        let other = actions::OpenLayout {
            name: Some("other".to_owned()),
            place: None,
        };
        ws.open_layout(&other, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(centre(&workspace, cx).concat(), [room(0, 5)]);
    assert_eq!(focused(&workspace, cx), panel, "the same number");
    assert!(!menu(cx));
    assert!(workspace.read_with(cx, |ws, _| ws.review_dialogs.dialogs.is_empty()));
    assert!(says(&workspace, cx).contains("another layout"));
}

/// Of layouts with one name, which a damaged file may hold, and of one that
/// has a name that comes with kyubi, each row acts on its own.
#[gpui::test]
fn a_row_acts_on_its_own_layout(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    save(cx, "same");
    open(&workspace, 0, 2, cx);
    save(cx, "other");
    save(cx, "third");
    workspace.update(cx, |ws, _| {
        assert!(ws.session.layouts.rename(1, "same"));
        assert!(ws.session.layouts.rename(2, "classic"));
    });
    run(cx, actions::ResetLayout);
    run(cx, actions::OpenLayout::default());
    assert_eq!(
        listed(&workspace, cx)[1..4],
        ["same", "same", "classic"].map(str::to_owned)
    );
    click(cx, "kyubi.layouts.delete.1");
    assert_eq!(
        asking(&workspace, cx),
        Some(Asking::Delete(kept("same", 1)))
    );
    keys(cx, "enter");
    assert_eq!(names(&workspace, cx), ["same", "classic"]);
    let left = cx.update(|_, cx| workspace.read(cx).session.layouts.layout(0));
    let left = left.expect("read");
    let rooms = left.panels().iter().filter(|p| p.room.is_some()).count();
    assert_eq!(rooms, 1, "the first of the two");
    keys(cx, "down down enter");
    assert!(
        centre(&workspace, cx).concat().contains(&room(0, 2)),
        "the user's"
    );
}

/// A panel this build cannot show, closed in a workspace that was replaced
/// since, is itself when it is opened again there.
#[gpui::test]
fn a_closed_panel_comes_back_in_the_previous_layout(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    open(&workspace, 0, 1, cx);
    open(&workspace, 0, 2, cx);
    save(cx, "later");
    workspace.update(cx, |ws, _| {
        let layouts = serde_json::to_string(&ws.session.layouts).expect("written");
        let later = layouts.replacen("\"view\":\"timeline\"", "\"view\":\"hologram\"", 1);
        assert_ne!(layouts, later);
        ws.session.layouts = serde_json::from_str(&later).expect("a list");
    });
    open_named(cx, "later");
    let kept = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let mut panels = ws.layout.panels().into_iter();
            panels.find(|p| matches!(ws.panel_kind(*p), PanelKind::Kept(_)))
        })
    };
    let panel = kept(cx).expect("a panel kept as written");
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.close(panel));
    });
    assert!(kept(cx).is_none());
    run(cx, actions::ResetLayout);
    open_named(cx, "previous");
    run(cx, actions::ReopenClosed);
    assert!(kept(cx).is_some());
}

/// An account is found in a kept layout under whatever key a later version
/// names it, as a value or as a key.
#[gpui::test]
fn an_account_goes_from_a_later_form(cx: &mut TestAppContext) {
    let (workspace, cx) = alone(cx);
    let gone = AcctId::new_random().to_string();
    let entries = json!([
        { "name": "a", "owners": [gone] },
        { "name": "b", "by": { gone.clone(): 1 } },
        { "name": "c", "spiral": 2 },
    ]);
    workspace.update(cx, |ws, cx| {
        ws.session.layouts = serde_json::from_value(entries).expect("a list");
        ws.drop_layout_account(&gone, cx);
        let left = serde_json::to_value(&ws.session.layouts).expect("written");
        let bare = json!([{ "name": "a" }, { "name": "b" }, { "name": "c", "spiral": 2 }]);
        assert_eq!(left, bare);
    });
}
