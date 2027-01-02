// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of what the taskbar's icon counts and when it flashes (D830, D831,
//! `crate::taskbar`), over a window with two profiles: one room that two
//! accounts are in, the settings, a mute, notifications while the window is
//! active and while it is not, and what an automation session keeps to
//! itself. Every name is synthetic.

use std::sync::Arc;
use std::time::Duration;

use eyeball_im::Vector;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::account_state::AccountState;
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::notify::{NotifyFacts, ReadPart};
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::Workspace;
use super::quiet::{NO_HOURS, TestClock};
use super::stage_tests::{Config, connect, show, staged};
use crate::notify::{Delivery, set_delivery};
use crate::settings::SettingsGlobal;
use crate::stage::Stage;
use crate::taskbar::{IconSnap, snap};

/// The room every account here is in, as each of them numbers it.
const ROOM: RoomKey = RoomKey(1);

/// An account whose room [`ROOM`] is its profile's room 40.
struct Member(AcctId);

impl AccountHandle for Member {
    fn acct(&self) -> AcctId {
        self.0
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Stop { done } = command {
            let _gone = done.send(());
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }

    fn shared_room(&self, room: RoomKey) -> Option<u64> {
        (room == ROOM).then_some(40)
    }
}

/// The window's stage with the profile `default` of two accounts and `work`
/// of one, which is shown.
struct Two<'a> {
    stage: Entity<Stage>,
    default: Entity<Workspace>,
    work: Entity<Workspace>,
    config: Config,
    cx: &'a mut VisualTestContext,
}

impl<'a> Two<'a> {
    fn new(delivery: Delivery, cx: &'a mut TestAppContext) -> Self {
        let config = Config::new(&[("work", "{}")]);
        cx.update(|cx| set_delivery(delivery, cx));
        let (stage, cx) = staged(cx, &config, None);
        let member = || -> Arc<dyn AccountHandle> { Arc::new(Member(AcctId::new_random())) };
        let (default, _) = connect(&stage, cx, "default", vec![member(), member()]);
        let (work, _) = connect(&stage, cx, "work", vec![member()]);
        Self {
            stage,
            default,
            work,
            config,
            cx,
        }
    }

    /// Hands account `account` of `workspace` its rooms: each a change of the
    /// one it has.
    fn rooms(&mut self, of: &Entity<Workspace>, account: usize, rooms: &[fn(&mut RoomEntry)]) {
        of.update(self.cx, |ws, cx| {
            let first = ws.accounts[account].rooms[0].clone();
            let all: Vector<RoomEntry> = rooms
                .iter()
                .map(|change| {
                    let mut entry = RoomEntry {
                        room: ROOM,
                        messages: 0,
                        highlights: 0,
                        everyone: 0,
                        silent: 0,
                        ..first.clone()
                    };
                    change(&mut entry);
                    entry
                })
                .collect();
            ws.accounts[account].rooms = all;
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    fn event(&mut self, of: &Entity<Workspace>, account: usize, event: AccountEvent) {
        of.update(self.cx, |ws, cx| ws.account_event(account, event, cx));
        self.cx.run_until_parked();
    }

    /// Message `event` of [`ROOM`] arrives and notifies.
    fn arrives(&mut self, of: &Entity<Workspace>, account: usize, event: u64) {
        let facts = NotifyFacts {
            room: ROOM,
            event: SharedEvent {
                room: 40,
                id: event,
            },
            at: 0,
            root: None,
            in_thread: None,
            sender: 500,
            encrypted: false,
            push_notify: true,
            push_highlight: false,
            everyone: false,
            loud: true,
            read: false,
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
            own: Vec::new(),
            hours: NO_HOURS,
        };
        self.event(of, account, AccountEvent::Notification(facts.into()));
    }

    fn settings(&mut self, text: &str) {
        self.config.write("settings.jsonc", text);
        let settings = self.config.load();
        self.cx
            .update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        self.cx.run_until_parked();
    }

    fn icon(&mut self) -> IconSnap {
        self.cx.update(|_, cx| snap(cx))
    }

    /// The icon's total, which the title shows too.
    fn total(&mut self) -> u64 {
        let icon = self.icon();
        let title = self.cx.window_title();
        let expected = match icon.total {
            0 => "Kyubi".to_owned(),
            n => format!("({n}) Kyubi"),
        };
        assert_eq!(title.as_deref(), Some(expected.as_str()));
        icon.total
    }

    /// Whether the icon flashes, and how many times it has started to.
    fn flash(&mut self) -> (bool, u64) {
        let icon = self.icon();
        (icon.flashing, icon.flashes)
    }

    fn activate(&mut self) {
        self.cx.update(|window, _| window.activate_window());
        self.cx.run_until_parked();
    }
}

fn five(entry: &mut RoomEntry) {
    entry.messages = 5;
    entry.highlights = 1;
}

fn three(entry: &mut RoomEntry) {
    entry.messages = 3;
    entry.highlights = 2;
}

fn everything() -> AccountEvent {
    AccountEvent::Levels(vec![(
        ROOM,
        RoomLevel {
            level: Level::All,
            from: LevelFrom::Room,
        },
    )])
}

/// The total is what notifies at each room's level, over every connected
/// profile; a room two accounts of a profile are in counts once, and
/// invitations and spaces count for nothing.
#[gpui::test]
fn the_icon_counts_what_notifies_over_accounts_and_profiles(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let (default, work) = (two.default.clone(), two.work.clone());
    assert_eq!(two.total(), 0);
    assert_eq!(two.icon().badge, "none");
    // Mentions alone until the levels say more.
    two.rooms(&default, 0, &[five]);
    assert_eq!(two.total(), 1);
    two.rooms(&default, 1, &[three]);
    assert_eq!(two.total(), 2, "one room of two accounts is one");
    two.event(&default, 0, everything());
    assert_eq!(two.total(), 5);
    // Another profile's room is another, in the background or not.
    two.rooms(&work, 0, &[three]);
    assert_eq!(two.total(), 7);
    two.rooms(
        &default,
        1,
        &[
            |entry| {
                five(entry);
                entry.membership = Membership::Invited;
            },
            |entry| {
                five(entry);
                entry.space = true;
            },
            // Rooms the profile has no number for count each by itself.
            |entry| {
                three(entry);
                entry.room = RoomKey(8);
            },
            |entry| {
                three(entry);
                entry.room = RoomKey(9);
            },
        ],
    );
    assert_eq!(two.total(), 11);
    assert_eq!(two.icon().badge, "number");
}

/// An account that was signed out counts no more: nothing that is read
/// elsewhere would ever take its messages off.
#[gpui::test]
fn a_signed_out_account_counts_nothing(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let default = two.default.clone();
    two.rooms(&default, 0, &[three]);
    assert_eq!(two.total(), 2);
    for (state, total) in [
        (AccountState::SoftLoggedOut, 0),
        (AccountState::Starting, 2),
        (AccountState::Offline, 2),
        (AccountState::Stopped, 0),
        (AccountState::Syncing, 2),
        (AccountState::SignedOut, 0),
    ] {
        two.event(&default, 0, AccountEvent::State(state));
        assert_eq!(two.total(), total);
    }
}

/// A window that is gone leaves nothing on the icon, and what still arrives
/// while the profiles stop does not flash it.
#[gpui::test]
fn the_icon_is_bare_once_the_window_is_gone(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let default = two.default.clone();
    two.cx.deactivate_window();
    two.rooms(&default, 0, &[three]);
    two.arrives(&default, 0, 1);
    assert_eq!((two.total(), two.flash()), (3, (true, 1)));
    two.cx.update(|window, _| window.remove_window());
    two.cx.run_until_parked();
    let bare = |icon: IconSnap| (icon.badge, icon.total, icon.flashing, icon.flashes);
    assert_eq!(bare(two.cx.cx.update(|cx| snap(cx))), ("none", 0, false, 1));
    default.update(&mut two.cx.cx, |_, cx| crate::taskbar::notified(true, cx));
    assert_eq!(bare(two.cx.cx.update(|cx| snap(cx))), ("none", 0, false, 1));
}

/// The settings decide what the icon shows and which profiles count; the
/// title has the total whatever the icon shows.
#[gpui::test]
fn the_settings_choose_the_badge_and_the_profiles(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let (default, work) = (two.default.clone(), two.work.clone());
    two.rooms(&default, 0, &[five]);
    two.rooms(&work, 0, &[three]);
    assert_eq!(two.total(), 3);
    for (style, badge) in [("dot", "dot"), ("off", "none"), ("number", "number")] {
        two.settings(&format!(
            r#"{{ "notifications.taskbar.badge": "{style}" }}"#
        ));
        assert_eq!(two.icon().badge, badge);
        assert_eq!(two.total(), 3);
    }
    two.settings(r#"{ "notifications.taskbar.badge_profiles": "shown" }"#);
    assert_eq!(two.total(), 2);
    show(&two.stage, two.cx, "default");
    assert_eq!(two.total(), 1);
    // A profile that is disconnected counts no more.
    two.settings("{}");
    assert_eq!(two.total(), 3);
    two.stage.update_in(two.cx, |stage, window, cx| {
        stage.unload("work", window, cx);
    });
    two.cx.run_until_parked();
    assert_eq!(two.total(), 1);
}

/// With `notifications.taskbar.badge_unread` a room with unread messages of which none
/// notifies puts a dot on an icon without a number, and nothing in the title;
/// a number wins over it, and a muted room has neither (D1243).
#[gpui::test]
fn other_unread_messages_have_a_dot_where_asked_for(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let (default, work) = (two.default.clone(), two.work.clone());
    let plain = |entry: &mut RoomEntry| entry.messages = 4;
    two.rooms(&default, 0, &[plain]);
    assert_eq!((two.total(), two.icon().badge), (0, "none"));
    two.settings(r#"{ "notifications.taskbar.badge_unread": true }"#);
    assert_eq!((two.total(), two.icon().badge), (0, "dot"));
    two.rooms(&work, 0, &[three]);
    assert_eq!((two.total(), two.icon().badge), (2, "number"));
    two.rooms(&work, 0, &[|_| {}]);
    assert_eq!(two.icon().badge, "dot");
    let muted = Mutes {
        account: None,
        rooms: vec![(ROOM, Mute::Always)],
    };
    two.event(&default, 0, AccountEvent::Mutes(muted));
    assert_eq!((two.total(), two.icon().badge), (0, "none"));
}

/// A room muted for a time counts nothing for the account that muted it.
#[gpui::test]
fn a_timed_mute_takes_a_room_off_the_icon(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let default = two.default.clone();
    two.rooms(&default, 0, &[five]);
    two.rooms(&default, 1, &[three]);
    let muted = |mute| {
        AccountEvent::Mutes(Mutes {
            account: None,
            rooms: vec![(ROOM, mute)],
        })
    };
    two.event(&default, 1, muted(Mute::Always));
    assert_eq!(two.total(), 1);
    two.event(
        &default,
        0,
        AccountEvent::Mutes(Mutes {
            account: Some(Mute::Always),
            rooms: Vec::new(),
        }),
    );
    assert_eq!(two.total(), 0);
    two.event(&default, 1, AccountEvent::Mutes(Mutes::default()));
    assert_eq!(two.total(), 2);

    // One that ends by itself brings the room back with nobody there.
    two.cx.update(|_, cx| {
        let origin = cx.background_executor().now();
        cx.set_global(TestClock {
            wall: 1_000_000,
            origin,
            zone: jiff::tz::TimeZone::UTC,
        });
    });
    two.event(&default, 1, muted(Mute::Until(1_060_000)));
    assert_eq!(two.total(), 0);
    two.cx.executor().advance_clock(Duration::from_secs(61));
    two.cx.run_until_parked();
    assert_eq!(two.total(), 2);
}

/// A notification flashes the icon once for each message while the window is
/// not active, from any profile; opening the window ends it, and so does
/// reading everything elsewhere.
#[gpui::test]
fn the_icon_flashes_for_a_notification_until_kyubi_is_opened(cx: &mut TestAppContext) {
    let mut two = Two::new(Delivery::Withheld, cx);
    let (default, work) = (two.default.clone(), two.work.clone());
    two.activate();
    two.arrives(&work, 0, 1);
    assert_eq!(two.flash(), (false, 0), "the window is active");
    two.cx.deactivate_window();
    two.arrives(&default, 0, 2);
    assert_eq!(two.flash(), (true, 1));
    two.arrives(&default, 1, 2);
    assert_eq!(two.flash(), (true, 1), "the same message");
    two.arrives(&default, 1, 3);
    assert_eq!(two.flash(), (true, 2));
    two.activate();
    assert_eq!(two.flash(), (false, 2));

    two.cx.deactivate_window();
    two.arrives(&work, 0, 4);
    two.rooms(&work, 0, &[three]);
    assert_eq!(two.flash(), (true, 3));
    two.rooms(&work, 0, &[|_| {}]);
    let read = || AccountEvent::ReadUpTo {
        room: ROOM,
        part: ReadPart::Main,
        at: 1,
    };
    two.event(&work, 0, read());
    assert_eq!(two.flash(), (true, 3), "the other profile's still wait");
    for account in [0, 1] {
        two.event(&default, account, read());
    }
    assert_eq!(two.flash(), (false, 3), "read on another device");

    two.settings(r#"{ "notifications.taskbar.flash": "off" }"#);
    two.arrives(&work, 0, 5);
    assert_eq!(two.flash(), (false, 3));
    two.settings(r#"{ "notifications.taskbar.flash": "until-opened" }"#);
    two.arrives(&work, 0, 6);
    assert_eq!(two.flash(), (true, 4));
}

/// A Linux desktop is told each change once, a badge that is off as none,
/// and nothing by an automation session.
#[cfg(not(any(windows, target_os = "macos")))]
#[gpui::test]
fn the_desktop_is_told_unless_the_session_withholds_it(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::taskbar::{Launcher, LauncherGlobal};

    let mut two = Two::new(Delivery::System, cx);
    let told: Rc<RefCell<Vec<(u64, bool)>>> = Rc::default();
    let hears = Rc::clone(&told);
    two.cx.update(|_, cx| {
        cx.set_global(LauncherGlobal(Rc::new(move |entry: Launcher| {
            hears.borrow_mut().push((entry.count, entry.urgent));
        })));
        cx.set_app_identity(crate::notify::APP_ID, crate::notify::APP_NAME);
    });
    let work = two.work.clone();
    two.rooms(&work, 0, &[three]);
    two.rooms(&work, 0, &[three]);
    assert_eq!(told.take(), [(2, false)]);
    two.arrives(&work, 0, 1);
    assert_eq!(told.take(), [(3, true)]);
    two.settings(r#"{ "notifications.taskbar.badge": "dot" }"#);
    assert_eq!(told.take(), [(3, true)]);
    two.settings(r#"{ "notifications.taskbar.badge": "off" }"#);
    assert_eq!(told.take(), [(0, true)]);
    two.activate();
    assert_eq!(told.take(), [(0, false)]);

    two.cx.update(|_, cx| set_delivery(Delivery::Withheld, cx));
    two.cx.deactivate_window();
    two.settings("{}");
    two.arrives(&work, 0, 2);
    assert_eq!(two.icon().badge, "number");
    assert_eq!(two.flash(), (true, 2));
    assert_eq!(told.take(), []);
}
