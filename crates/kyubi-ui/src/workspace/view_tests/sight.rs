// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of messages that are on screen when they come (D508): that the
//! window tells the core what it shows, and posts nothing of a message the
//! user can see. What counts as seen is the core's, proved there.

use std::sync::Arc;
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::{Outcome, Reason};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::AccountInfo;
use kyubi_settings::write::{Edit, Target};

use super::super::Workspace;
use super::super::quiet::NO_HOURS;
use super::super::walk_tests::settings_of_its_own;
use super::{feed, message_row, workspace_of};
use crate::settings::SettingsGlobal;

/// An account that has read everything. Its rooms have the profile's numbers
/// from 100 on, and its threads' roots from 1,000 on.
struct Reader(AcctId);

impl AccountHandle for Reader {
    fn acct(&self) -> AcctId {
        self.0
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Unread(UnreadCommand::Receipt { done, .. }) = command {
            let _answered = done.send(ReceiptAnswer {
                at: ReceiptAt::Never,
                newest: None,
            });
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }

    fn shared_room(&self, room: RoomKey) -> Option<u64> {
        Some(100 + room.0)
    }

    fn shared_root(&self, thread: ThreadKey) -> Option<u64> {
        Some(1_000 + thread.0)
    }
}

/// A window just touched, with room 1 of the first of `accounts` accounts
/// open at its newest message.
struct Seen<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    events: u64,
}

impl<'a> Seen<'a> {
    fn new(accounts: usize, cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            crate::notify::init(cx, crate::notify::Delivery::Withheld);
            cx.set_global(SettingsGlobal(settings_of_its_own()));
        });
        let handle = || -> Arc<dyn AccountHandle> { Arc::new(Reader(AcctId::new_random())) };
        let handles = std::iter::repeat_with(handle).take(accounts).collect();
        let (workspace, cx) = workspace_of(cx, handles);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        let mut this = Self {
            workspace,
            cx,
            events: 0,
        };
        this.touched(Duration::ZERO);
        this.open(1, OpenKind::Target);
        let values = (1..=60).map(|key| message_row(key, false)).collect();
        feed(&this.workspace, this.cx, vec![VectorDiff::Reset { values }]);
        this
    }

    /// The window was last touched `ago`.
    fn touched(&mut self, ago: Duration) {
        self.workspace.update(self.cx, |ws, _| ws.touched.was(ago));
    }

    fn open(&mut self, room: u64, kind: OpenKind) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(room), kind, window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Whether a new message of `room`, in the thread of root `thread` if it
    /// is a reply, notifies when account `account` is told of it.
    fn notifies_for(&mut self, account: usize, room: u64, thread: Option<u64>) -> bool {
        self.events += 1;
        let named = |id| SharedEvent {
            room: 100 + room,
            id,
        };
        let event = named(self.events);
        let facts = NotifyFacts {
            room: RoomKey(room),
            event,
            at: 0,
            root: thread.map(|t| named(1_000 + t)),
            in_thread: thread.map(|t| named(1_000 + t)),
            read: false,
            sender: 500,
            encrypted: false,
            push_notify: true,
            loud: false,
            push_highlight: false,
            everyone: false,
            thread: None,
            sender_name: "a sender".to_owned(),
            sender_named: true,
            room_name: String::new(),
            body: "a message".to_owned(),
            html: None,
            settings: NotifySettings {
                enabled: true,
                content: ContentLevel::Generic,
                images: false,
                show_account: true,
                from_own_accounts: false,
                encrypted_text: false,
                show_room: false,
                do_not_disturb: false,
            },
            own: vec![900],
            hours: NO_HOURS,
        };
        let shown = |cx: &mut VisualTestContext| cx.update(|_, cx| crate::notify::counts(cx).2);
        let before = shown(self.cx);
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(account, AccountEvent::Notification(facts.into()), cx);
        });
        let notified = shown(self.cx) > before;
        let decided = self
            .workspace
            .update(self.cx, |ws, _| ws.outcome(account, event));
        let expected = if notified {
            Outcome::Shown
        } else {
            Outcome::Silent(Reason::OnScreen)
        };
        assert!(decided == Some(expected), "the reason is kept");
        notified
    }

    fn notifies(&mut self, room: u64) -> bool {
        self.notifies_for(0, room, None)
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }
}

/// The room that is open and at its newest message does not notify, while the
/// user is there. Everything the user would not see does.
#[gpui::test]
fn a_message_on_screen_does_not_notify(cx: &mut TestAppContext) {
    let mut seen = Seen::new(1, cx);
    assert!(!seen.notifies(1), "the open room");
    assert!(seen.notifies(2), "a room that is not open");

    seen.touched(Duration::from_secs(299));
    assert!(!seen.notifies(1), "used a moment ago");
    seen.touched(Duration::from_secs(300));
    assert!(seen.notifies(1), "nobody there for five minutes");
    seen.touched(Duration::ZERO);

    seen.cx.deactivate_window();
    assert!(seen.notifies(1), "another program is in front");
    seen.cx.update(|window, _| window.activate_window());
    seen.cx.run_until_parked();
    assert!(!seen.notifies(1), "back in the window");

    seen.cx.dispatch_action(crate::actions::palette::Open);
    seen.cx.run_until_parked();
    assert!(seen.notifies(1), "the palette lies over it");
    seen.keys("escape");
    assert!(!seen.notifies(1), "the palette is closed");

    let panel = seen
        .workspace
        .update(seen.cx, |ws, _| ws.layout.focused_panel().raw());
    seen.workspace.update(seen.cx, |ws, cx| {
        let list = ws.lists.list(panel).expect("a list");
        list.scroll_to(gpui::ListOffset {
            item_ix: 5,
            offset_in_item: gpui::px(0.),
        });
        cx.notify();
    });
    seen.cx.run_until_parked();
    assert!(seen.notifies(1), "scrolled up");
}

/// A room in a split is seen without the focus, and one behind another tab is
/// not.
#[gpui::test]
fn a_split_is_seen_and_a_tab_behind_is_not(cx: &mut TestAppContext) {
    let mut seen = Seen::new(1, cx);
    seen.open(2, OpenKind::Beside(Axis::Horizontal, Side::After));
    assert!(!seen.notifies(1), "beside the focused room");
    seen.open(3, OpenKind::Target);
    assert!(seen.notifies(1), "behind another tab");
}

/// A reply is seen in its thread's panel and not in the room's timeline, but
/// for an account that does not keep threads apart.
#[gpui::test]
fn a_reply_is_seen_where_it_is_shown(cx: &mut TestAppContext) {
    let mut seen = Seen::new(1, cx);
    assert!(
        seen.notifies_for(0, 1, Some(7)),
        "the room shows no replies"
    );
    seen.workspace.update(seen.cx, |ws, _| {
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            Vec::new(),
        );
    });
    assert!(
        !seen.notifies_for(0, 1, Some(7)),
        "without the threads module"
    );
    seen.workspace.update_in(seen.cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(7),
                diffs: vec![VectorDiff::Reset {
                    values: (1..=3).map(|key| message_row(key, false)).collect(),
                }],
            },
        );
        ws.data_revision += 1;
        cx.notify();
    });
    seen.cx.run_until_parked();
    assert!(!seen.notifies_for(0, 1, Some(7)), "the thread is open");
    assert!(seen.notifies_for(0, 2, Some(7)), "a thread of another room");
}

/// Two accounts in one room: the message is on screen for both, whichever
/// shows it. The setting is the receiving account's.
#[gpui::test]
fn one_account_shows_it_for_all(cx: &mut TestAppContext) {
    let mut seen = Seen::new(2, cx);
    assert!(!seen.notifies_for(1, 1, None));
    assert!(seen.notifies_for(1, 2, None));
    let acct = seen
        .workspace
        .update(seen.cx, |ws, _| ws.accounts[1].acct.to_string());
    seen.cx.update(|_, cx| {
        let edit = Edit {
            target: Target::Account(acct.clone()),
            condition: None,
            key: "notifications.messages.when_on_screen".to_owned(),
            op: EditOp::Set(true.into()),
        };
        let store = &mut cx.global_mut::<SettingsGlobal>().0;
        store.set_account(
            &acct,
            AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            },
        );
        store.write(&edit).expect("the setting is written");
    });
    assert!(seen.notifies_for(1, 1, None), "wanted all the same");
    assert!(!seen.notifies_for(0, 1, None), "the other account's stays");
}
