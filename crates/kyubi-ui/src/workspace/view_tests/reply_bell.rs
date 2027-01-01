// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the bell on a reply and the cross beside it
//! (`reply_bell.rs`, D695), on the window and the fake account of the
//! drafts' tests: what turns the bell, where it is kept and sent, how a new
//! reply starts, and where there is none. Files are in `attaching.rs`,
//! stickers in `custom_emoji.rs`.

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::TestAppContext;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountState};
use kyubi_matrix::account::drafts::{Answers, Draft, FoundReply, StoredReply};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{QuoteShown, RoomKey, RowKey};
use kyubi_matrix::account::threads::ThreadKey;

use super::super::reply_bell::NOTIFY_ON_REPLY;
use super::super::row_actions::Act;
use super::drafts::{ROOM, Window, push, quote};
use super::message_edit::own;
use super::rich::status;
use super::{click, feed, message_row};
use crate::a11y::Pressables;
use crate::accounts::composer;

use crate::snapshot::ModelSnap;

impl Window<'_> {
    /// What the snapshot of `panel` says of its bell.
    fn bell(&mut self, panel: PanelId) -> Option<&'static str> {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(ModelSnap::Timeline { reply_bell, .. }) => reply_bell,
                other => panic!("no timeline: {other:?}"),
            })
    }

    /// Answers row `row` as *Reply* does, in the panel with the focus.
    pub(super) fn choose(&mut self, row: u64) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let panel = ws.layout.focused_panel().raw();
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(row));
            ws.row_action(Act::Reply, window, cx);
        });
        self.cx.run_until_parked();
    }

    pub(super) fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn send(&mut self) {
        self.cx.dispatch_action(composer::Send::default());
        self.cx.run_until_parked();
    }

    /// The buttons of the reply bars drawn.
    fn buttons(&mut self) -> Vec<String> {
        self.cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let drawn = Pressables::drawn(window, cx).into_iter();
            let ends = drawn.filter_map(|d| Some(d.id.split_once(".reply.")?.1.to_owned()));
            ends.collect()
        })
    }

    /// The account's answer for room 1: how a new reply starts.
    fn setting(&mut self, on: bool) {
        self.workspace.update(self.cx, |ws, cx| {
            let account = ws.accounts.first().expect("the account");
            let handle = Arc::clone(&account.handle);
            let values = || RoomSettingValues(vec![(NOTIFY_ON_REPLY.to_owned(), Some(on.into()))]);
            let event = AccountEvent::RoomSettings {
                room: RoomKey(1),
                values: values(),
                in_thread: values(),
            };
            let syncing = AccountState::Syncing;
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
            cx.notify();
        });
        self.cx.run_until_parked();
    }
}

/// Room 1 with message 5 of Carol's and 6 of the account's own.
fn room(cx: &mut TestAppContext) -> (Window<'_>, PanelId) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    w.answer(Some(Vec::new()));
    let rows = [message_row(5, false), own(6)].map(|value| VectorDiff::PushBack { value });
    feed(&w.workspace, w.cx, rows.into());
    (w, panel)
}

/// The bell is on, and a click or its key turns it: in every panel of the
/// room, in what is stored and in what is sent. The next reply starts anew.
#[gpui::test]
fn the_bell_belongs_to_the_reply(cx: &mut TestAppContext) {
    let (mut w, first) = room(cx);
    let second = w.split();
    assert_eq!(w.bell(second), None, "nothing is answered");
    w.typed("yes");
    w.choose(5);
    assert_eq!(w.bell(second), Some("notifies"));
    click(w.cx, &format!("{}.reply.bell", second.raw()));
    assert_eq!(w.bell(second), Some("silent"));
    assert_eq!(w.bell(first), Some("silent"), "it is one draft");
    w.rest();
    let silent = Draft {
        text: "yes".into(),
        answers: Some(Answers::Row(RowKey(5))),
        notify: false,
    };
    assert_eq!(w.stored(), [(ROOM, Some(silent.clone()))]);
    w.press("alt-i");
    assert_eq!(w.bell(first), Some("notifies"));
    w.rest();
    let notify = Draft {
        notify: true,
        ..silent
    };
    assert_eq!(w.stored(), [(ROOM, Some(notify))]);

    // A send in the same frame has what the bell says.
    w.cx.dispatch_action(composer::ToggleReplyBell);
    w.send();
    assert_eq!(w.asked().notify, [false]);
    assert_eq!((w.bell(first), w.reply_to(first)), (None, None));
    w.typed("and");
    w.choose(5);
    assert_eq!(w.bell(second), Some("notifies"), "it is another reply");
    w.send();
    assert_eq!(w.asked().notify, [false, true]);
}

/// The setting says how a new reply starts, and changes none that is being
/// written. Choosing the same message again keeps its bell, another one
/// starts anew.
#[gpui::test]
fn a_new_reply_starts_as_the_setting_says(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let (mut w, panel) = room(cx);
    feed(&w.workspace, w.cx, push(&[4]));
    w.setting(false);
    w.choose(5);
    assert_eq!(w.bell(panel), Some("silent"));
    w.setting(true);
    assert_eq!(w.bell(panel), Some("silent"));
    w.choose(5);
    assert_eq!(w.bell(panel), Some("silent"));
    w.choose(4);
    assert_eq!(w.bell(panel), Some("notifies"));
}

/// No bell on an answer to one's own message, none in a thread, and none
/// without a reply; the action says why.
#[gpui::test]
fn there_is_no_bell_where_it_would_mean_nothing(cx: &mut TestAppContext) {
    let (mut w, panel) = room(cx);
    w.typed("a");
    w.press("alt-i");
    let refused = |w: &mut Window<'_>| status(&w.workspace, w.cx).expect("a reason");
    assert_eq!(
        refused(&mut w),
        "Refused: you are not replying to a message"
    );
    w.choose(6);
    assert_eq!(w.bell(panel), None);
    assert_eq!(w.buttons(), ["message", "cancel"]);
    w.press("alt-i");
    assert_eq!(
        refused(&mut w),
        "Refused: a reply to your own message notifies nobody"
    );
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_thread(panel, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    w.cx.run_until_parked();
    w.typed("b");
    w.press("alt-i");
    assert_eq!(
        refused(&mut w),
        "Refused: you are not replying to a message"
    );
}

/// A stored reply comes back with its bell. While its message is looked for
/// nobody knows whose it is, so there is no bell; once it is found the bell
/// is as it was, whether a row or a quote stands for the message.
#[gpui::test]
fn a_stored_reply_keeps_its_bell(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: false,
    };
    w.answer(Some(vec![(ROOM, stored.clone())]));
    feed(&w.workspace, w.cx, push(&[3]));
    assert_eq!(w.bell(panel), None);
    w.typed("!");
    w.press("alt-i");
    assert_eq!(
        status(&w.workspace, w.cx).as_deref(),
        Some("Refused: whose message you are replying to is not known")
    );

    w.asked().found = Some(quote(QuoteShown::Own, None));
    feed(&w.workspace, w.cx, push(&[2]));
    assert_eq!(w.bell(panel), Some("silent"));
    assert_eq!(w.buttons(), ["message", "bell", "cancel"]);
    w.rest();
    let mut changed = Draft {
        text: "yes!".into(),
        ..stored
    };
    assert_eq!(w.stored(), [(ROOM, Some(changed.clone()))]);
    w.press("alt-i");
    assert_eq!(w.bell(panel), Some("notifies"));
    w.rest();
    changed.notify = true;
    assert_eq!(w.stored(), [(ROOM, Some(changed))]);
    w.press("alt-i");

    // Its timeline loads the message.
    w.asked().found = Some(FoundReply::Row(RowKey(1)));
    feed(&w.workspace, w.cx, push(&[1]));
    assert_eq!(w.reply_to(panel), Some(RowKey(1)));
    assert_eq!(w.bell(panel), Some("silent"));
    w.send();
    assert_eq!(w.asked().notify, [false]);
}

/// What was handed over goes as it was then, so while a question about the
/// send waits, and while it is on its way, the bell isn't turned and the
/// reply isn't cancelled, by its cross or by `escape` (B1067).
#[gpui::test]
fn a_reply_on_its_way_keeps_its_bell(cx: &mut TestAppContext) {
    let (mut w, panel) = room(cx);
    w.typed("yes");
    w.choose(5);
    w.asked().asks = true;
    w.send();
    let refused = Some("Refused: this reply is already being sent");
    w.cx.dispatch_action(composer::ToggleReplyBell);
    w.cx.run_until_parked();
    assert_eq!(status(&w.workspace, w.cx).as_deref(), refused);
    assert_eq!(w.bell(panel), Some("notifies"));
    let cancel = |w: &mut Window<'_>| {
        w.cx.dispatch_action(composer::CancelReply);
        w.cx.run_until_parked();
        assert_eq!(status(&w.workspace, w.cx).as_deref(), refused);
        w.typed("");
        w.press("escape");
        assert_eq!(w.reply_to(panel), Some(RowKey(5)));
    };
    cancel(&mut w);
    w.asked().asks = false;
    w.asked().owed = Some(Vec::new());
    w.cx.dispatch_action(crate::accounts::send_as::Confirm);
    w.cx.run_until_parked();
    assert_eq!(w.asked().notify, [true]);
    cancel(&mut w);
    w.typed("");
    w.press("alt-i");
    assert_eq!(status(&w.workspace, w.cx).as_deref(), refused);
    assert_eq!(w.bell(panel), Some("notifies"));
}

/// While a message is edited the draft and its reply are held aside: there is
/// no bar over the edit, and nothing there cancels the reply. A reply whose
/// message the timeline has not loaded comes back with its bell.
#[gpui::test]
fn an_edit_leaves_the_reply_held_aside(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let panel = w.open(OpenKind::Target);
    w.asked().found = Some(quote(QuoteShown::Own, None));
    let stored = Draft {
        text: "yes".into(),
        answers: StoredReply::of("$earlier:example.org").map(Answers::Stored),
        notify: false,
    };
    w.answer(Some(vec![(ROOM, stored)]));
    feed(
        &w.workspace,
        w.cx,
        vec![VectorDiff::PushBack { value: own(6) }],
    );
    assert_eq!(w.bell(panel), Some("silent"));
    let edited = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| workspace.read(cx).is_editing(panel.raw()))
    };
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.timeline_ui.entry(panel.raw()).or_default().selected = Some(RowKey(6));
        ws.edit_selected(window, cx);
    });
    w.cx.run_until_parked();
    assert!(edited(&mut w));
    assert_eq!((w.bell(panel), w.buttons().len()), (None, 0));
    w.cx.dispatch_action(composer::CancelReply);
    w.cx.run_until_parked();
    w.press("escape");
    assert!(!edited(&mut w));
    assert_eq!(w.text(panel), "yes");
    assert_eq!(w.bell(panel), Some("silent"));
}

/// The palette leaves out what the composer's reply can't do now.
#[gpui::test]
fn the_palette_offers_what_the_reply_can_do(cx: &mut TestAppContext) {
    let (mut w, _) = room(cx);
    let offered = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        let idle = w.cx.update(|_, cx| workspace.read(cx).idle(cx));
        ["composer::ToggleReplyBell", "composer::CancelReply"].map(|name| !idle.contains(&name))
    };
    assert_eq!(offered(&mut w), [false, false], "nothing is answered");
    w.choose(5);
    assert_eq!(offered(&mut w), [true, true]);
    w.choose(6);
    assert_eq!(offered(&mut w), [false, true], "an own message");
}

/// The cross ends the reply and leaves the text, with the keys in the
/// composer.
#[gpui::test]
fn the_cross_ends_the_reply(cx: &mut TestAppContext) {
    let (mut w, panel) = room(cx);
    w.typed("yes");
    w.choose(5);
    assert_eq!(w.buttons(), ["message", "bell", "cancel"]);
    click(w.cx, &format!("{}.reply.cancel", panel.raw()));
    assert_eq!((w.reply_to(panel), w.bell(panel)), (None, None));
    assert_eq!(w.buttons(), [""; 0]);
    w.cx.simulate_input("!");
    w.cx.run_until_parked();
    assert_eq!(w.text(panel), "yes!");
    w.send();
    assert_eq!(w.asked().notify, [false; 0], "it is no reply");
}
