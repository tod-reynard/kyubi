// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the desktop notifications of invitations (D1248): whose
//! notify, what they name, that several make one, and where they lead. The
//! rules are the core's, proved there.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::inbox::Tab;
use kyubi_core::notify::{ContentLevel, NotifySettings};
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::invited::Invitation;
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::AccountInfo;
use kyubi_settings::write::{Edit, Target};

use super::super::Workspace;
use super::super::quiet::{NO_HOURS, TestClock};
use super::super::walk_tests::settings_of_its_own;
use super::workspace_of;
use crate::notify::actions::Open;
use crate::settings::SettingsGlobal;
use crate::views::ViewKind;

struct Quiet(AcctId);

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.0
    }

    fn command(&self, _: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// An invitation of somebody the account has a direct chat with.
fn from_known(room: u64) -> Invitation {
    Invitation {
        room: RoomKey(room),
        sender_name: "Ada".to_owned(),
        sender_named: true,
        room_name: "Chess".to_owned(),
        known: true,
        own: false,
        settings: NotifySettings {
            enabled: true,
            content: ContentLevel::Generic,
            images: false,
            show_account: false,
            from_own_accounts: false,
            encrypted_text: false,
            show_room: true,
            do_not_disturb: false,
        },
        hours: NO_HOURS,
    }
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Window<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        cx.update(|cx| {
            crate::notify::init(cx, crate::notify::Delivery::Withheld);
            cx.set_global(SettingsGlobal(settings_of_its_own()));
            let origin = cx.background_executor().now();
            cx.set_global(TestClock {
                wall: 1_000_000_000_000,
                origin,
                zone: jiff::tz::TimeZone::UTC,
            });
        });
        let acct = AcctId::new_random();
        cx.update(|cx| {
            let info = AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            };
            let store = &mut cx.global_mut::<SettingsGlobal>().0;
            store.set_account(&acct.to_string(), info);
        });
        let handle: Arc<dyn AccountHandle> = Arc::new(Quiet(acct));
        let (workspace, cx) = workspace_of(cx, vec![handle]);
        Self { workspace, cx }
    }

    fn told(&mut self, event: AccountEvent) {
        self.workspace
            .update(self.cx, |ws, cx| ws.account_event(0, event, cx));
        self.cx.run_until_parked();
    }

    /// The title of the notification that `invitation` brings, if it brings
    /// one.
    fn posts(&mut self, invitation: Invitation) -> Option<String> {
        let count = |w: &mut Self| {
            let (_, posted, withheld) = w.cx.update(|_, cx| crate::notify::counts(cx));
            posted + withheld
        };
        let before = count(self);
        self.told(AccountEvent::Invited(Box::new(invitation)));
        let text = self
            .workspace
            .update(self.cx, |ws, _| ws.notifier.latest_text());
        (count(self) > before).then(|| text.expect("it is kept").0)
    }

    /// A while later, when nothing is in a row with what was before.
    fn later(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(61));
    }

    fn set(&mut self, key: &str, value: serde_json::Value) {
        let acct = self
            .workspace
            .update(self.cx, |ws, _| ws.accounts[0].acct.to_string());
        self.cx.update(|_, cx| {
            let store = &mut cx.global_mut::<SettingsGlobal>().0;
            let edit = Edit {
                target: Target::Account(acct),
                condition: None,
                key: key.to_owned(),
                op: EditOp::Set(value),
            };
            store.write(&edit).expect("the setting is written");
        });
    }
}

const ONE: &str = "You were invited to a room";

/// By default only people one has a direct chat with are heard of; the user
/// can choose everybody, or nobody.
#[gpui::test]
fn the_user_says_whose_invitations_notify(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let stranger = || Invitation {
        known: false,
        ..from_known(2)
    };
    assert_eq!(w.posts(stranger()), None);
    assert_eq!(w.posts(from_known(3)).as_deref(), Some(ONE));
    w.later();
    w.set("notifications.messages.invites", "all".into());
    assert_eq!(w.posts(stranger()).as_deref(), Some(ONE));
    w.later();
    w.set("notifications.messages.invites", "none".into());
    assert_eq!(w.posts(from_known(4)), None);
}

/// A name is there only where the content level shows who writes, and the
/// room's only where rooms are named.
#[gpui::test]
fn it_names_what_messages_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let at = |content, show_room| {
        let mut invitation = from_known(2);
        invitation.settings.content = content;
        invitation.settings.show_room = show_room;
        invitation
    };
    for (content, show_room, text) in [
        (ContentLevel::Generic, true, ONE),
        (ContentLevel::Sender, false, "Ada invited you to a room"),
        (ContentLevel::Full, true, "Ada invited you to Chess"),
    ] {
        assert_eq!(w.posts(at(content, show_room)).as_deref(), Some(text));
        w.later();
    }
}

/// Several in a row make one notification, which says so once.
#[gpui::test]
fn several_in_a_row_make_one(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    assert!(w.posts(from_known(2)).is_some());
    let several = Some("You were invited to several rooms".to_owned());
    assert_eq!(w.posts(from_known(3)), several);
    assert_eq!(w.posts(from_known(4)), None);
    let id = w.workspace.update(w.cx, |ws, _| ws.notifier.latest_id());
    w.later();
    assert_eq!(w.posts(from_known(5)).as_deref(), Some(ONE));
    let next = w.workspace.update(w.cx, |ws, _| ws.notifier.latest_id());
    assert_eq!(id, next, "it takes the place of the last");
}

/// A muted account, one of the user's own accounts and notifications that are
/// off bring none.
#[gpui::test]
fn what_keeps_messages_silent_keeps_it_silent(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let mut own = from_known(2);
    own.own = true;
    assert_eq!(w.posts(own.clone()), None);
    let mut off = from_known(2);
    off.settings.enabled = false;
    assert_eq!(w.posts(off), None);
    let mutes = |account| {
        AccountEvent::Mutes(Mutes {
            account,
            rooms: Vec::new(),
        })
    };
    w.told(mutes(Some(Mute::Always)));
    assert_eq!(w.posts(from_known(2)), None);
    w.told(mutes(None));
    w.told(AccountEvent::AccountMuted(true));
    assert_eq!(w.posts(from_known(2)), None);
    w.told(AccountEvent::AccountMuted(false));
    own.settings.from_own_accounts = true;
    assert_eq!(w.posts(own).as_deref(), Some(ONE));
}

/// Using it shows the invitations.
#[gpui::test]
fn it_opens_the_invitations(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    assert!(w.posts(from_known(2)).is_some());
    w.cx.dispatch_action(Open { id: None });
    w.cx.run_until_parked();
    let (tab, focused, inbox) = w.workspace.update(w.cx, |ws, _| {
        let inbox = ws.layout.find(ViewKind::Notifications.key());
        (ws.inbox.tab(), ws.layout.focused_panel(), inbox)
    });
    assert_eq!(tab, Tab::Invites);
    assert_eq!(Some(focused), inbox);
}

/// Who has no name is called by their user ID on the desktop, and a snapshot
/// holds none (D25).
#[gpui::test]
fn a_user_id_stays_out_of_the_snapshot(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let mut nameless = from_known(3);
    nameless.settings.content = ContentLevel::Full;
    nameless.sender_name = "@nobody:hs.test".to_owned();
    nameless.sender_named = false;
    let said = w.posts(nameless);
    assert_eq!(said.as_deref(), Some("You were invited to a room"));
}
