// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of timed mutes, of levels (D500) and of "Does this notify?"
//! (D340 to D342): by
//! keys alone and by the mouse alone, against an actor that keeps what it is
//! told. The rules are the core's, proved there; these check that the window
//! asks with the right facts and carries out what it is told.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use jiff::civil::date;
use jiff::tz::TimeZone;
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{Level, LevelFacts, LevelFrom, RoomLevel};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::{Mute, PushRule, QuietHours, RoomMode, RoomPush};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::quiet::{MessageNotifies, Mutes, QuietCommand, RoomNotifies, Shown};
use kyubi_matrix::account::rows::{RoomKey, RowKey, SpaceTab};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::rooms::{RoomReport, RoomSetting};
use kyubi_settings::store::{AccountInfo, Inspection, LayerReport, Origin, Role};
use serde_json::json;
use tokio::sync::oneshot;

use super::actions::{self, For};
use super::{NO_HOURS, TestClock, next_morning};
use crate::a11y::Pressables;
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor;
use crate::snapshot::{ModelSnap, QuietDialogSnap};
use crate::workspace::context_menu::actions::{Open, Subject};
use crate::workspace::drag_tests::{press, run, status};
use crate::workspace::threads::actions::SelectRow;
use crate::workspace::view_tests::{feed, message_row, workspace_in};
use crate::workspace::walk_tests::settings_of_its_own;
use crate::workspace::{OpenKind, PanelKind, SettingsOf, Workspace};

const GENERAL: RoomKey = RoomKey(1);

/// The default level, which no scope sets.
const MENTIONS: RoomLevel = RoomLevel {
    level: Level::Mentions,
    from: LevelFrom::Outer,
};

/// Monday, 2026-01-05, at `hour`, in milliseconds since the epoch, UTC.
fn monday(hour: i8) -> u64 {
    let at = date(2026, 1, 5).at(hour, 0, 0, 0);
    let at = TimeZone::UTC.to_timestamp(at).expect("a time");
    u64::try_from(at.as_millisecond()).expect("after 1970")
}

/// What the actor was told to keep: the room, or none for the account, and
/// its mute.
type Kept = Vec<(Option<RoomKey>, Option<Mute>)>;

/// An actor that takes every mute, unless told to refuse, and answers what
/// it is given.
#[derive(Default)]
struct Told {
    kept: Kept,
    refuses: bool,
    message: Option<MessageNotifies>,
    room: Option<RoomNotifies>,
    /// The message asked about last.
    asked: Option<(Shown, RowKey)>,
    /// The levels it was told to keep, by the room's or space's key.
    levels: Vec<(RoomKey, Option<serde_json::Value>)>,
    /// Whether it was told to follow another app's level, likewise.
    follows: Vec<(RoomKey, Option<serde_json::Value>)>,
    /// What decides the level of a room, as it answers.
    decides: Option<LevelFacts>,
    /// What it was told `@room` counts as, likewise.
    everyone: Vec<(RoomKey, Option<serde_json::Value>)>,
    /// Whether a question about a room waits in `waiting` for its answer.
    slow: bool,
    waiting: Vec<oneshot::Sender<Option<RoomNotifies>>>,
}

struct Keeper {
    acct: AcctId,
    told: Arc<Mutex<Told>>,
}

impl AccountHandle for Keeper {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut told = self.told.lock().map_err(|_poisoned| ActorGone)?;
        let command = match command {
            Command::Quiet(command) => command,
            Command::ReportRoomSettings { done, .. } => {
                let _answered = done.send(Ok(()));
                return Ok(());
            }
            Command::ChangeRoomSettings {
                room,
                changes,
                done,
            } => {
                for change in changes {
                    match change.key.as_str() {
                        "notifications.messages.level" => told.levels.push((room, change.value)),
                        "notifications.messages.follow_other_apps" => {
                            told.follows.push((room, change.value));
                        }
                        "notifications.messages.room_mentions" => {
                            told.everyone.push((room, change.value));
                        }
                        other => panic!("told to change {other}"),
                    }
                }
                let _answered = done.send(Ok(()));
                return Ok(());
            }
            _ => return Ok(()),
        };
        match command {
            QuietCommand::Mute { room, mute, done } => {
                if !told.refuses {
                    told.kept.push((room, mute));
                }
                let _answered = done.send(!told.refuses);
            }
            QuietCommand::Message {
                shown, row, done, ..
            } => {
                told.asked = Some((shown, row));
                let _answered = done.send(told.message);
            }
            QuietCommand::Level { done, .. } => {
                let _answered = done.send(told.decides);
            }
            QuietCommand::Room { done, .. } if told.slow => told.waiting.push(done),
            QuietCommand::Room { done, .. } => {
                let _answered = done.send(told.room);
            }
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

type Shared = Arc<Mutex<Told>>;

/// A window with one account in room `general`, whose highlight counts are
/// 3, at 07:00 on a Monday, and its actor's record.
fn window(cx: &mut TestAppContext) -> (Entity<Workspace>, Shared, &mut VisualTestContext) {
    window_of(1, cx)
}

/// The same with `accounts` accounts, which all tell one record.
fn window_of(
    accounts: usize,
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Shared, &mut VisualTestContext) {
    let told = Shared::default();
    let mut store = settings_of_its_own();
    let handle = || -> Arc<dyn AccountHandle> {
        let acct = AcctId::new_random();
        let info = AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        };
        store.set_account(&acct.to_string(), info);
        Arc::new(Keeper {
            acct,
            told: Arc::clone(&told),
        })
    };
    let handles: Vec<_> = std::iter::repeat_with(handle).take(accounts).collect();
    cx.update(|cx| {
        crate::notify::init(cx, crate::notify::Delivery::Withheld);
        let origin = cx.background_executor().now();
        cx.set_global(TestClock {
            wall: monday(7),
            origin,
            zone: TimeZone::UTC,
        });
        cx.set_global(SettingsGlobal(store));
    });
    let (workspace, cx) = workspace_in(cx, handles, KeymapPreset::Vim);
    workspace.update(cx, |ws, cx| {
        for model in &mut ws.accounts {
            let mut entry = model.rooms[0].clone();
            entry.highlights = 3;
            model.rooms.set(0, entry.clone());
            model.tab_rooms.push_back(entry);
            model.tab_rooms_for = Some(Tab::Outside);
        }
        cx.notify();
    });
    cx.run_until_parked();
    run(cx, crate::actions::OpenNavigator);
    (workspace, told, cx)
}

/// Hands the window what the actor would: its mutes.
fn tell(workspace: &Entity<Workspace>, mutes: Mutes, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, AccountEvent::Mutes(mutes), cx);
    });
}

fn room_muted(mute: Mute) -> Mutes {
    Mutes {
        account: None,
        rooms: vec![(GENERAL, mute)],
    }
}

fn dialog(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<QuietDialogSnap> {
    cx.update(|_, cx| workspace.read(cx).quiet_snap(cx).dialog)
}

/// The open dialog's text.
fn says(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    dialog(workspace, cx).expect("a dialog").text
}

fn badge(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| workspace.read(cx).unread_total())
}

/// The key of the setting selected in the focused settings editor.
fn setting_selected(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<&'static str> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Settings { rows, .. }) => {
                rows.iter().find(|r| r.selected).map(|r| r.key)
            }
            _ => None,
        }
    })
}

fn kept(told: &Shared) -> Kept {
    std::mem::take(&mut told.lock().expect("the lock").kept)
}

/// Clicks the control whose ID ends with `end`.
fn click(cx: &mut VisualTestContext, end: &str) {
    let at = cx.update(|window, cx| {
        let all = Pressables::drawn(window, cx);
        let found = all.iter().find(|d| d.id.ends_with(end));
        found.map(|d| d.bounds.center())
    });
    let at = at.unwrap_or_else(|| panic!("no {end}"));
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
}

fn settings() -> NotifySettings {
    NotifySettings {
        enabled: true,
        content: ContentLevel::Generic,
        images: false,
        show_account: true,
        from_own_accounts: false,
        encrypted_text: false,
        show_room: false,
        do_not_disturb: false,
    }
}

/// The profile's name for event `id` of `general`.
const fn named(id: u64) -> SharedEvent {
    SharedEvent { room: 40, id }
}

/// Event `event` of `general`, which the push rules notify for.
fn arrives(
    workspace: &Entity<Workspace>,
    event: u64,
    hours: QuietHours,
    cx: &mut VisualTestContext,
) -> u64 {
    arrives_for(0, workspace, event, hours, cx)
}

/// The same through account `account`.
fn arrives_for(
    account: usize,
    workspace: &Entity<Workspace>,
    event: u64,
    hours: QuietHours,
    cx: &mut VisualTestContext,
) -> u64 {
    let facts = facts(event, hours);
    workspace.update(cx, |ws, cx| {
        ws.account_event(account, AccountEvent::Notification(facts.into()), cx);
    });
    cx.update(|_, cx| crate::notify::counts(cx).2)
}

/// What the account says of event `event` of `general`.
fn facts(event: u64, hours: QuietHours) -> NotifyFacts {
    NotifyFacts {
        room: GENERAL,
        event: named(event),
        at: 0,
        root: None,
        in_thread: None,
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
        settings: settings(),
        own: vec![900],
        hours,
    }
}

/// Opens `general` with message 5 selected.
fn read_message(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    press(cx, "shift-enter");
    let rows = [message_row(5, false)].into_iter().collect();
    feed(workspace, cx, vec![VectorDiff::Reset { values: rows }]);
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel();
        assert!(matches!(ws.panel_kind(panel), PanelKind::Timeline(..)));
        ws.timeline_ui.entry(panel.raw()).or_default().selected = Some(RowKey(5));
        cx.notify();
    });
    cx.run_until_parked();
}

/// Selects message 6 in the focused panel of `thread` of `general`.
fn select_reply(
    workspace: &Entity<Workspace>,
    account: usize,
    thread: ThreadKey,
    cx: &mut VisualTestContext,
) {
    workspace.update(cx, |ws, cx| {
        let diffs = vec![VectorDiff::Reset {
            values: [message_row(6, false)].into_iter().collect(),
        }];
        let room = GENERAL;
        let event = ThreadEvent::Timeline {
            room,
            thread,
            diffs,
        };
        ws.threads.apply(account, event);
        cx.notify();
    });
    cx.run_until_parked();
    run(cx, SelectRow { row: 6 });
}

/// By keys alone: the dialog offers the lengths, the arrows go along them
/// and wrap, `enter` mutes for the one selected, and `escape` changes
/// nothing. The navigator has the keys again after each.
#[gpui::test]
fn a_room_is_muted_by_keys(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    press(cx, "space q m");
    let open = dialog(&workspace, cx).expect("it asks how long");
    assert_eq!(open.title, "Mute general");
    let lengths = ["hour", "three_hours", "eight_hours", "morning", "always"];
    assert_eq!(open.choices, lengths);
    press(cx, "up");
    assert_eq!(dialog(&workspace, cx).map(|d| d.selected), Some(4));
    press(cx, "escape");
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(kept(&told), []);

    press(cx, "space q m j enter");
    assert_eq!(dialog(&workspace, cx), None);
    let three = Mute::Until(monday(10));
    assert_eq!(kept(&told), [(Some(GENERAL), Some(three))]);
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    assert_eq!(notice.as_deref(), Some("Room muted until 10:00"));

    // Muted, the dialog says so and offers its end first.
    tell(&workspace, room_muted(three), cx);
    press(cx, "space q m");
    let open = dialog(&workspace, cx).expect("a dialog");
    assert!(open.text.starts_with("It is muted until 10:00."));
    assert_eq!(open.choices[0], "unmute");
    press(cx, "enter");
    assert_eq!(kept(&told), [(Some(GENERAL), None)]);
    press(cx, "space q u");
    assert_eq!(kept(&told), [(Some(GENERAL), None)]);
    assert_eq!(status(&workspace, cx), None);
}

/// By the mouse alone: a right click's menu mutes the room for a while and
/// ends it, and so does the account's.
#[gpui::test]
fn a_room_and_an_account_are_muted_by_mouse(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let entry = workspace.update(cx, |ws, _| ws.timeline_context(0, GENERAL).raw());
    let menu = |on: Subject, cx: &mut VisualTestContext| {
        run(
            cx,
            Open {
                on: Some(on),
                at: None,
            },
        );
    };
    let room = Subject::Room { entry, under: None };
    menu(room.clone(), cx);
    click(cx, ".mute");
    click(cx, "kyubi.quiet.choice.morning");
    let eight = Mute::Until(monday(8));
    assert_eq!(kept(&told), [(Some(GENERAL), Some(eight))]);
    tell(&workspace, room_muted(eight), cx);
    menu(room, cx);
    click(cx, ".unmute");
    assert_eq!(kept(&told), [(Some(GENERAL), None)]);

    let account = Subject::Account { account: 1 };
    menu(account.clone(), cx);
    click(cx, ".mute");
    let title = dialog(&workspace, cx).map(|d| d.title);
    assert_eq!(title.as_deref(), Some("Mute Account 1"));
    click(cx, "kyubi.quiet.choice.always");
    assert_eq!(kept(&told), [(None, Some(Mute::Always))]);
    let muted = Mutes {
        account: Some(Mute::Always),
        rooms: Vec::new(),
    };
    tell(&workspace, muted, cx);
    menu(account, cx);
    click(cx, ".unmute");
    assert_eq!(kept(&told), [(None, None)]);
}

/// While a room is muted its messages are out of the profile's totals,
/// its entry says so, and nothing is shown for it. Once the mute has ended,
/// with nobody touching the window, all of that is over.
#[gpui::test]
fn a_mute_ends_by_itself(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let marked = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let snap = workspace.read(cx).quiet_snap(cx);
            (snap.rooms, workspace.read(cx).room_is_muted(0, GENERAL))
        })
    };
    let unread = |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).unread_total());
    assert_eq!((badge(&workspace, cx), marked(cx)), (3, (0, false)));
    tell(&workspace, room_muted(Mute::Until(monday(8))), cx);
    assert_eq!((badge(&workspace, cx), marked(cx)), (0, (1, true)));
    assert_eq!(arrives(&workspace, 1, NO_HOURS, cx), 0);
    assert_eq!(unread(cx), 0);

    cx.executor().advance_clock(Duration::from_mins(59));
    assert_eq!((badge(&workspace, cx), marked(cx)), (0, (1, true)));
    cx.executor().advance_clock(Duration::from_secs(61));
    // The three mentions, and the message that came while it was muted.
    assert_eq!((badge(&workspace, cx), marked(cx)), (4, (0, false)));
    assert_eq!(unread(cx), 4);
    assert_eq!(arrives(&workspace, 2, NO_HOURS, cx), 1);

    // An ended mute stays ended when the clock is set back an hour.
    cx.update(|_, cx| cx.global_mut::<TestClock>().wall -= 60 * 60 * 1000);
    assert_eq!((badge(&workspace, cx), marked(cx)), (5, (0, false)));
    assert_eq!(arrives(&workspace, 3, NO_HOURS, cx), 2);
}

/// Quiet hours read this machine's clock and day, and an unknown time zone
/// holds none of them (D341).
#[gpui::test]
fn quiet_hours_read_the_local_clock(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let night = QuietHours {
        on: true,
        from: 22 * 60,
        to: 8 * 60,
        days: [true; 7],
        whole_days: [false; 7],
    };
    assert_eq!(arrives(&workspace, 1, night, cx), 0, "07:00");
    let ahead = TimeZone::fixed(jiff::tz::offset(2));
    cx.update(|_, cx| cx.global_mut::<TestClock>().zone = ahead);
    assert_eq!(arrives(&workspace, 2, night, cx), 1, "09:00 there");
    cx.update(|_, cx| cx.global_mut::<TestClock>().zone = TimeZone::unknown());
    assert_eq!(arrives(&workspace, 3, night, cx), 2, "no local time");
}

/// "Does this notify?" on a message gives what was decided when it came,
/// though the mute is over, with the button that ends the mute only while
/// it holds.
#[gpui::test]
fn a_message_says_why_it_was_silent(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let notifies = |event, own, rule| MessageNotifies {
        event,
        own,
        rule,
        level: Some(MENTIONS),
        everyone: None,
    };
    let answer = |facts| told.lock().expect("the lock").message = facts;
    tell(&workspace, room_muted(Mute::Until(monday(8))), cx);
    arrives(&workspace, 1, NO_HOURS, cx);
    read_message(&workspace, cx);
    answer(Some(notifies(Some(named(1)), false, PushRule::Notifies)));
    press(cx, "space q w");
    let open = dialog(&workspace, cx).expect("an answer");
    assert_eq!(open.text, "No. The room was muted until 08:00.");
    assert_eq!(open.choices, ["unmute", "close"]);
    press(cx, "enter");
    assert_eq!(kept(&told), [(Some(GENERAL), None)]);

    tell(&workspace, Mutes::default(), cx);
    arrives(&workspace, 1, NO_HOURS, cx);
    arrives(&workspace, 2, NO_HOURS, cx);
    press(cx, "space q w");
    let open = dialog(&workspace, cx).expect("an answer");
    assert_eq!(open.choices, ["close"], "nothing left to undo");
    press(cx, "escape");

    for (facts, said) in [
        (notifies(Some(named(2)), false, PushRule::Notifies), "Yes."),
        (
            notifies(Some(named(9)), true, PushRule::Notifies),
            "No. This account",
        ),
        (
            notifies(Some(named(9)), false, PushRule::Notifies),
            "No. Kyubi did not",
        ),
        (
            notifies(None, false, PushRule::Reaction),
            "No. It is a reaction",
        ),
        (
            notifies(None, false, PushRule::RoomMentionsOnly),
            "No. This room has no level of its own, and what it follows is set to: Mentions \
             and keywords. The message has no mention or keyword.",
        ),
        (
            notifies(None, false, PushRule::Unknown),
            "Kyubi cannot tell.",
        ),
    ] {
        answer(Some(facts));
        run(cx, actions::Why::default());
        let text = says(&workspace, cx);
        assert!(text.starts_with(said), "{text}");
        press(cx, "escape");
    }
    answer(None);
    run(cx, actions::Why::default());
    assert_eq!(dialog(&workspace, cx), None);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");
}

/// Asked about the room, it says what a new message would do now.
#[gpui::test]
fn a_room_says_whether_it_notifies(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let read = Some((settings(), NO_HOURS));
    let always = QuietHours {
        on: true,
        whole_days: [true; 7],
        ..NO_HOURS
    };
    for (push, settings, said) in [
        (RoomPush::Every, read, "Yes."),
        (RoomPush::Mentions, read, "Only mentions"),
        (
            RoomPush::Nothing,
            read,
            "No. This room has no level of its own",
        ),
        (
            RoomPush::AllOff,
            read,
            "No. The account's notification rules turn",
        ),
        (RoomPush::Unknown, read, "Kyubi cannot tell."),
        (RoomPush::Every, None, "Kyubi cannot tell."),
        (
            RoomPush::Every,
            Some((settings(), always)),
            "No. Your quiet hours hold now.",
        ),
    ] {
        told.lock().expect("the lock").room = Some(RoomNotifies {
            push,
            level: Some(MENTIONS),
            settings,
        });
        press(cx, "space q r");
        let text = says(&workspace, cx);
        assert!(text.starts_with(said), "{text}");
        press(cx, "escape");
        assert_eq!(dialog(&workspace, cx), None);
    }
    // The button leads to the setting that decided.
    press(cx, "space q r");
    press(cx, "enter");
    assert_eq!(
        settings_tab(&workspace, cx),
        Some(settings_editor::Tab::Account(0))
    );
    assert_eq!(
        setting_selected(&workspace, cx),
        Some("notifications.quiet.hours")
    );
    run(cx, crate::actions::OpenNavigator);
    tell(&workspace, room_muted(Mute::Always), cx);
    press(cx, "space q r");
    let open = dialog(&workspace, cx).expect("an answer");
    assert_eq!(open.text, "No. The room is muted until you take it off.");
    assert_eq!(open.choices, ["unmute", "close"]);
}

/// A message is asked about in the timeline that shows it: the room's, a
/// thread's or the one an event panel holds. Where none is selected, the
/// question is about the room.
#[gpui::test]
fn a_message_is_asked_about_where_it_is_shown(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let asked = |cx: &mut VisualTestContext| {
        run(cx, actions::Why::default());
        press(cx, "escape");
        told.lock().expect("the lock").asked.take()
    };
    read_message(&workspace, cx);
    assert_eq!(asked(cx), Some((Shown::Room, RowKey(5))));

    let thread = ThreadKey(9);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, GENERAL, thread, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(asked(cx), None, "no reply is selected");
    select_reply(&workspace, 0, thread, cx);
    assert_eq!(asked(cx), Some((Shown::Thread(thread), RowKey(6))));

    workspace.update_in(cx, |ws, window, cx| {
        let target = FocusTarget::Thread(thread);
        let from = ws.layout.focused_panel();
        ws.open_focused(from, 0, GENERAL, target, window, cx);
        let PanelKind::Event(_, _, focus) = ws.panel_kind(ws.layout.focused_panel()) else {
            panic!("no event panel");
        };
        ws.show_focused_rows(focus, 0, [message_row(7, false)].into(), Some(RowKey(7)));
    });
    cx.run_until_parked();
    let shown = asked(cx).expect("the event is selected");
    assert!(matches!(shown, (Shown::Event(_), RowKey(7))), "{shown:?}");
}

/// An answer that comes when the keys have gone elsewhere does not take
/// them: the status line says it.
#[gpui::test]
fn a_late_answer_leaves_the_keys(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    told.lock().expect("the lock").slow = true;
    let answer = |cx: &mut VisualTestContext| {
        let waiting = told.lock().expect("the lock").waiting.pop();
        let facts = RoomNotifies {
            push: RoomPush::Nothing,
            level: Some(MENTIONS),
            settings: Some((settings(), NO_HOURS)),
        };
        let done = waiting.expect("a question");
        done.send(Some(facts)).expect("somebody waits");
        cx.run_until_parked();
    };
    press(cx, "space q r");
    press(cx, "enter");
    let focused =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
    let room = focused(cx);
    answer(cx);
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(focused(cx), room);
    let said = cx.update(|_, cx| workspace.read(cx).notice.clone());
    let said = said.map_or_default(|said| said.to_string());
    assert!(said.starts_with("No. This room has"), "{said}");

    press(cx, "space q r");
    answer(cx);
    assert!(dialog(&workspace, cx).is_some(), "the keys stayed");
}

/// The tab of the window's settings, if the focused panel shows them.
fn settings_tab(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<settings_editor::Tab> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let panel = ws.layout.focused_panel();
        let settings = ws.panel_kind(panel) == PanelKind::Settings(SettingsOf::Window);
        let editor = ws.editors.get(&panel.raw()).filter(|_| settings);
        editor.map(|editor| editor.tab)
    })
}

/// Two accounts number their rooms alike. A mute of one leaves the other's
/// notifications, total and marks alone, and an answer leads to the settings
/// of the account it is about, from a panel of any kind. A removed account
/// leaves no mute behind.
#[gpui::test]
fn accounts_are_quiet_apart(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window_of(2, cx);
    assert_eq!(badge(&workspace, cx), 6);
    tell(&workspace, room_muted(Mute::Always), cx);
    assert_eq!(badge(&workspace, cx), 3);
    let marks = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.room_is_muted(0, GENERAL), ws.room_is_muted(1, GENERAL))
    });
    assert_eq!(marks, (true, false));
    assert_eq!(arrives_for(0, &workspace, 1, NO_HOURS, cx), 0);
    assert_eq!(arrives_for(1, &workspace, 1, NO_HOURS, cx), 1);

    // The other account's thread panel asks: the decision is its own, and
    // so are the settings the button opens.
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(1, GENERAL, OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 1, GENERAL, ThreadKey(9), window, cx);
    });
    cx.run_until_parked();
    select_reply(&workspace, 1, ThreadKey(9), cx);
    told.lock().expect("the lock").message = Some(MessageNotifies {
        event: Some(named(1)),
        own: false,
        rule: PushRule::Notifies,
        level: Some(MENTIONS),
        everyone: None,
    });
    run(cx, actions::Why::default());
    assert!(says(&workspace, cx).starts_with("Yes."));
    press(cx, "escape");
    let off = NotifySettings {
        enabled: false,
        ..settings()
    };
    told.lock().expect("the lock").room = Some(RoomNotifies {
        push: RoomPush::Every,
        level: Some(MENTIONS),
        settings: Some((off, NO_HOURS)),
    });
    run(cx, actions::Why { room: true });
    press(cx, "enter");
    assert_eq!(
        settings_tab(&workspace, cx),
        Some(settings_editor::Tab::Account(1))
    );
    let selected = setting_selected(&workspace, cx);
    assert_eq!(selected, Some("notifications.messages.enabled"));

    let length = None;
    let account = Some(1);
    run(cx, actions::Mute { account, length });
    let open = dialog(&workspace, cx).expect("the dialog");
    assert!(open.choices.contains(&"level"));
    workspace.update_in(cx, |ws, window, cx| {
        ws.close_quiet_of(1, window, cx);
        assert!(ws.quiet.dialog.is_some(), "it is about the other");
        ws.close_quiet_of(0, window, cx);
        ws.account_removed(0, cx);
    });
    cx.run_until_parked();
    let snap = cx.update(|_, cx| workspace.read(cx).quiet_snap(cx));
    assert_eq!((snap.rooms, snap.dialog), (0, None));
}

/// The palette takes the dialog's place, and closed gives the keys back to
/// the navigator. A press outside closes the dialog.
#[gpui::test]
fn the_dialog_gives_way(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    press(cx, "space q m");
    run(cx, crate::actions::palette::Open);
    assert_eq!(dialog(&workspace, cx), None);
    press(cx, "escape");
    press(cx, "space q m");
    assert!(
        dialog(&workspace, cx).is_some(),
        "the navigator has the keys"
    );
    // A menu and the dialog take each other's place, and the last to close
    // gives the keys back to the navigator, not to the one before it (B280).
    press(cx, "shift-f10");
    assert_eq!(dialog(&workspace, cx), None);
    run(cx, actions::Mute::default());
    press(cx, "escape");
    press(cx, "space q m");
    assert!(dialog(&workspace, cx).is_some(), "after a menu");
    run(cx, crate::actions::palette::Open);
    run(cx, actions::Mute::default());
    press(cx, "escape");
    press(cx, "space q m");
    assert!(dialog(&workspace, cx).is_some(), "after the palette");
    cx.simulate_click(
        gpui::point(gpui::px(3.), gpui::px(3.)),
        Modifiers::default(),
    );
    cx.run_until_parked();
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(kept(&told), []);
}

/// What cannot be done says why, and changes nothing.
#[gpui::test]
fn what_cannot_be_muted_is_refused(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let refused = |cx: &mut VisualTestContext| {
        let said = status(&workspace, cx).unwrap_or_default();
        assert!(said.starts_with("Refused"), "{said}");
        assert_eq!(dialog(&workspace, cx), None);
        assert_eq!(kept(&told), []);
    };
    let mute = |account, length| actions::Mute { account, length };
    run(cx, actions::Unmute::default());
    refused(cx);
    run(cx, mute(Some(9), None));
    refused(cx);
    run(cx, mute(Some(0), None));
    refused(cx);
    run(cx, mute(None, Some(For::Minutes(0))));
    refused(cx);
    // No 08:00 where the time zone is not known.
    cx.update(|_, cx| cx.global_mut::<TestClock>().zone = TimeZone::unknown());
    run(cx, mute(None, Some(For::Morning)));
    refused(cx);
    press(cx, "space q m");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert!(!open.choices.contains(&"morning"), "{:?}", open.choices);
    press(cx, "escape");
    told.lock().expect("the lock").refuses = true;
    run(cx, mute(None, Some(For::Always)));
    refused(cx);
    // A space has no messages of its own.
    workspace.update(cx, |ws, cx| {
        let model = &mut ws.accounts[0];
        let mut entry = model.rooms[0].clone();
        entry.space = true;
        model.rooms.set(0, entry.clone());
        model.tab_rooms.set(0, entry);
        cx.notify();
    });
    told.lock().expect("the lock").refuses = false;
    run(cx, mute(None, Some(For::Always)));
    refused(cx);
}

/// Has the actor answer that the room's report is one where each `(origin,
/// value)` sets the level, from the outermost in, and the room or space
/// itself does with `own`.
fn reports(
    workspace: &Entity<Workspace>,
    room: RoomKey,
    space: bool,
    layers: &[(Origin, &str)],
    own: Option<&str>,
    cx: &mut VisualTestContext,
) {
    let last = layers.len().checked_sub(1);
    let layer = |(at, (origin, value)): (usize, &(Origin, &str))| LayerReport {
        origin: origin.clone(),
        conditions: Vec::new(),
        trusted: true,
        role: if Some(at) == last {
            Role::Winner
        } else {
            Role::Overridden
        },
        value: Some(json!(value)),
        unread: false,
    };
    let value = layers.last().map_or("mentions", |(_, value)| value);
    let setting = RoomSetting {
        inspection: Inspection {
            value: json!(value),
            locked: false,
            default: json!("mentions"),
            layers: layers.iter().enumerate().map(layer).collect(),
        },
        layer: own.and(last),
        own: own.map(|own| json!(own)),
    };
    let report = RoomReport {
        draft: None,
        space,
        settings: [
            ("notifications.messages.level", setting),
            (
                "notifications.messages.room_mentions",
                everyone_setting(None, None),
            ),
        ]
        .into(),
    };
    put_report(workspace, room, report, cx);
}

fn put_report(
    workspace: &Entity<Workspace>,
    room: RoomKey,
    report: RoomReport,
    cx: &mut VisualTestContext,
) {
    cx.update(|_, cx| {
        let acct = workspace.read(cx).accounts[0].acct.to_string();
        cx.default_global::<RoomReports>().put(&acct, room, report);
    });
}

/// What `@room` counts as by the account's setting, where it has one, and by
/// the room's or space's own.
fn everyone_setting(account: Option<&str>, own: Option<&str>) -> RoomSetting {
    let layer = |origin, value: &str, role| LayerReport {
        origin,
        conditions: Vec::new(),
        trusted: true,
        role,
        value: Some(json!(value)),
        unread: false,
    };
    let above = if own.is_some() {
        Role::Overridden
    } else {
        Role::Winner
    };
    let outer = account.map(|value| layer(Origin::Profile("work".to_owned()), value, above));
    let inner = own.map(|value| layer(Origin::Room(String::new()), value, Role::Winner));
    RoomSetting {
        inspection: Inspection {
            value: json!(own.or(account).unwrap_or("mention")),
            locked: false,
            default: json!("mention"),
            layers: outer.into_iter().chain(inner).collect(),
        },
        layer: own.map(|_| usize::from(account.is_some())),
        own: own.map(|own| json!(own)),
    }
}

/// Has the room's report say what `@room` counts as there, and the account
/// too.
fn everyone_is(
    workspace: &Entity<Workspace>,
    account: Option<&str>,
    own: Option<&str>,
    cx: &mut VisualTestContext,
) {
    reports(workspace, GENERAL, false, &[], None, cx);
    let mut report = cx.update(|_, cx| {
        let acct = workspace.read(cx).accounts[0].acct.to_string();
        let held = cx.global::<RoomReports>().get(&acct, GENERAL);
        RoomReport::clone(&held.expect("the report"))
    });
    let setting = everyone_setting(account, own);
    let counts = setting.inspection.value.clone();
    report
        .settings
        .insert("notifications.messages.room_mentions", setting);
    put_report(workspace, GENERAL, report, cx);
    let ordinary = counts == json!("message");
    workspace.update(cx, |ws, cx| {
        let rooms = ordinary.then_some(GENERAL).into_iter().collect();
        ws.account_event(0, AccountEvent::RoomMentions(rooms), cx);
    });
    cx.run_until_parked();
}

fn everyone_told(told: &Shared) -> Vec<(RoomKey, Option<serde_json::Value>)> {
    std::mem::take(&mut told.lock().expect("the lock").everyone)
}

fn levels_told(told: &Shared) -> Vec<(RoomKey, Option<serde_json::Value>)> {
    std::mem::take(&mut told.lock().expect("the lock").levels)
}

/// The account says what level `general` has.
fn level_is(
    workspace: &Entity<Workspace>,
    level: Level,
    from: LevelFrom,
    cx: &mut VisualTestContext,
) {
    workspace.update(cx, |ws, cx| {
        let levels = vec![(GENERAL, RoomLevel { level, from })];
        ws.account_event(0, AccountEvent::Levels(levels), cx);
    });
}

/// D500 by keys alone: the dialog marks the level that is set, says where it
/// comes from, and sets the one that is chosen.
#[gpui::test]
fn a_level_is_chosen_by_keys(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let all = [
        "default",
        "all",
        "mentions",
        "quiet",
        "mute",
        "room_mentions",
        "settings",
    ];
    let of_space = Origin::Space(String::new());
    reports(&workspace, GENERAL, false, &[(of_space, "all")], None, cx);
    level_is(&workspace, Level::All, LevelFrom::Outer, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(open.title, "Notifications in general");
    assert_eq!(open.choices, all);
    assert_eq!((open.current, open.selected), (Some("default"), 0));
    let follows = "Nothing is set here, so the level of a space applies.";
    assert_eq!(open.text, follows);
    press(cx, "j j j enter");
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("quiet")))]);
    let said = cx.update(|_, cx| workspace.read(cx).notice.clone());
    let said = said.map_or_default(|said| said.to_string());
    assert_eq!(said, "Room set to: Mentions and keywords, no unread dot");

    let own = [(Origin::Room(String::new()), "quiet")];
    reports(&workspace, GENERAL, false, &own, Some("quiet"), cx);
    level_is(&workspace, Level::Quiet, LevelFrom::Room, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!((open.current, open.selected), (Some("quiet"), 3));
    assert_eq!(open.text, "This room has a level of its own.");
    press(cx, "k k k enter");
    assert_eq!(levels_told(&told), [(GENERAL, None)], "the default again");
}

/// D1444: a level that another app set is ticked as what it is, and the
/// default is named as what it is. Choosing the default leaves the other app's
/// level behind, and the menu then offers the way back. What the account is
/// told is only its own: Kyubi sends no change of a push rule.
#[gpui::test]
fn another_apps_level_is_not_the_default(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let follows = |told: &Shared| std::mem::take(&mut told.lock().expect("the lock").follows);
    let decides = |told: &Shared, follows, rule| {
        told.lock().expect("the lock").decides = Some(LevelFacts {
            own: None,
            rule,
            follows,
            direct: false,
            direct_level: Some(Level::All),
            outer: Level::Mentions,
            account_muted: false,
            pinned: false,
        });
    };
    let choice = |cx: &mut VisualTestContext, id: &str| {
        let of = |ws: &Workspace, cx: &gpui::App| {
            let dialog = ws.quiet.dialog.as_ref()?.read(cx);
            dialog.choice(id).map(|says| says.map(ToOwned::to_owned))
        };
        cx.update(|_, cx| of(workspace.read(cx), cx))
    };
    reports(&workspace, GENERAL, false, &[], None, cx);
    decides(&told, true, Some(RoomMode::Every));
    level_is(&workspace, Level::All, LevelFrom::Homeserver, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!((open.current, open.selected), (Some("all"), 1));
    assert!(
        open.text
            .starts_with("Another app set this room to: All messages.")
    );
    assert!(!open.choices.contains(&"other_app"), "it applies already");
    let says = choice(cx, "all").flatten().expect("what it means");
    assert!(
        says.starts_with("Set for this room in another app. Every"),
        "{says}"
    );
    let default = choice(cx, "default").flatten().expect("which it is");
    assert!(
        default.starts_with("Mentions and keywords. Kyubi then"),
        "{default}"
    );

    press(cx, "k enter");
    assert_eq!(levels_told(&told), [(GENERAL, None)]);
    assert_eq!(follows(&told), [(GENERAL, Some(json!(false)))]);

    // Left behind, the default applies, and the way back is at the end.
    decides(&told, false, Some(RoomMode::Every));
    level_is(&workspace, Level::Mentions, LevelFrom::Outer, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(open.current, Some("default"));
    assert!(
        open.text.ends_with("Here the default applies instead."),
        "{}",
        open.text
    );
    assert_eq!(
        choice(cx, "other_app").flatten().as_deref(),
        Some("All messages")
    );
    click(cx, ".other_app");
    assert_eq!(levels_told(&told), [(GENERAL, None)]);
    assert_eq!(follows(&told), [(GENERAL, Some(json!(true)))]);

    // A level of the room's own leaves that choice as it is.
    press(cx, "space q n");
    click(cx, ".quiet");
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("quiet")))]);
    assert_eq!(follows(&told), []);

    // Where no other app set anything, there is nothing to leave or follow.
    decides(&told, true, None);
    let level = actions::LevelArg::Default;
    run(
        cx,
        actions::SetLevel {
            level,
            space: false,
        },
    );
    assert_eq!(levels_told(&told), [(GENERAL, None)]);
    assert_eq!(follows(&told), [(GENERAL, None)]);
    let level = actions::LevelArg::OtherApp;
    run(
        cx,
        actions::SetLevel {
            level,
            space: false,
        },
    );
    assert_eq!(levels_told(&told), []);
    let said = status(&workspace, cx);
    assert!(said.is_some_and(|said| said.starts_with("Refused: no other app")));
}

/// Where the room has a level of its own, the default is the one under it, and
/// for a direct chat the one of direct chats.
#[gpui::test]
fn the_default_is_named_under_a_level_of_its_own(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let layers = [
        (Origin::Profile("work".to_owned()), "quiet"),
        (Origin::Room(String::new()), "all"),
    ];
    reports(&workspace, GENERAL, false, &layers, Some("all"), cx);
    level_is(&workspace, Level::All, LevelFrom::Room, cx);
    for (direct, says) in [
        (false, "Mentions and keywords, no unread dot"),
        (true, "Mute"),
    ] {
        told.lock().expect("the lock").decides = Some(LevelFacts {
            own: Some(Level::All),
            rule: None,
            follows: true,
            direct,
            direct_level: Some(Level::Mute),
            outer: Level::All,
            account_muted: false,
            pinned: false,
        });
        run(cx, actions::Levels::default());
        let said = cx.update(|_, cx| {
            let dialog = workspace.read(cx).quiet.dialog.as_ref()?.read(cx);
            dialog.choice("default")?.map(ToOwned::to_owned)
        });
        assert_eq!(said.as_deref(), Some(says));
        press(cx, "escape");
    }
}

/// What the dialog says where nothing is set for the room.
#[gpui::test]
fn the_dialog_says_what_a_room_follows(cx: &mut TestAppContext) {
    type Layers<'a> = &'a [(Origin, &'a str)];
    let (workspace, told, cx) = window(cx);
    let profile = [(Origin::Profile("work".to_owned()), "mentions")];
    let cases: [(LevelFrom, Layers<'_>, &str); 4] = [
        (LevelFrom::Outer, &[], "so the default applies"),
        (LevelFrom::Outer, &profile, "the level of the profile work"),
        (LevelFrom::Direct, &[], "your level for direct messages"),
        (LevelFrom::Homeserver, &[], "Another app set this room to"),
    ];
    for (from, layers, said) in cases {
        reports(&workspace, GENERAL, false, layers, None, cx);
        level_is(&workspace, Level::Mentions, from, cx);
        run(cx, actions::Levels::default());
        let text = says(&workspace, cx);
        assert!(text.contains(said), "{text}");
        press(cx, "escape");
    }
    // A direct room of a muted account, in a space that is louder.
    let space = [(Origin::Space(String::new()), "all")];
    reports(&workspace, GENERAL, false, &space, None, cx);
    level_is(&workspace, Level::Mute, LevelFrom::Outer, cx);
    run(cx, actions::Levels::default());
    let text = says(&workspace, cx);
    assert!(text.starts_with("This account is muted"), "{text}");
    press(cx, "escape");
    reports(&workspace, GENERAL, false, &[], None, cx);
    level_is(&workspace, Level::Mentions, LevelFrom::Outer, cx);
    // The last choice leads to the setting that decided.
    run(cx, actions::Levels::default());
    press(cx, "up enter");
    assert_eq!(
        settings_tab(&workspace, cx),
        Some(settings_editor::Tab::Account(0))
    );
    assert_eq!(
        setting_selected(&workspace, cx),
        Some("notifications.messages.level")
    );
    assert_eq!(levels_told(&told), []);
}

/// D507: the room list shows the level that is set for the room, by the user
/// or another client, and silence whatever it comes from; a room that follows
/// shows nothing. The label says it, and the tooltip where it comes from.
#[gpui::test]
fn a_row_shows_the_level_its_room_sets(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let sign = |cx: &mut VisualTestContext| {
        let drawn = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let all = Pressables::drawn(window, cx);
            all.iter().any(|d| d.id.contains(".level."))
        });
        let sign = cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Navigator { entries, .. }) => entries[0].sign,
                _ => panic!("no navigator"),
            }
        });
        assert_eq!(drawn, sign.is_some());
        sign
    };
    assert_eq!(sign(cx), None, "not known yet");
    let cases = [
        (Level::All, LevelFrom::Room, Some("all")),
        (Level::Mentions, LevelFrom::Room, Some("mentions")),
        (Level::Quiet, LevelFrom::Room, Some("quiet")),
        (Level::Mute, LevelFrom::Room, Some("silent")),
        (Level::All, LevelFrom::Homeserver, Some("all")),
        (Level::All, LevelFrom::Direct, None),
        (Level::All, LevelFrom::Outer, None),
        (Level::Quiet, LevelFrom::Outer, None),
        (Level::Mute, LevelFrom::Outer, Some("silent")),
    ];
    for (level, from, shown) in cases {
        level_is(&workspace, level, from, cx);
        assert_eq!(sign(cx), shown, "{level:?} from {from:?}");
    }
    level_is(&workspace, Level::All, LevelFrom::Room, cx);
    tell(&workspace, room_muted(Mute::Always), cx);
    assert_eq!(sign(cx), Some("silent"), "a mute of the room comes first");
}

/// D507 by the mouse: a press on the icon opens the levels of its room, and
/// not the room.
#[gpui::test]
fn a_press_on_the_icon_asks_for_the_level(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    let own = [(Origin::Room(String::new()), "all")];
    reports(&workspace, GENERAL, false, &own, Some("all"), cx);
    level_is(&workspace, Level::All, LevelFrom::Room, cx);
    let panels =
        |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).layout.panels().len());
    let before = panels(cx);
    let key = workspace.update(cx, |ws, _| ws.timeline_context(0, GENERAL).raw());
    click(cx, &format!(".level.{key}"));
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(open.title, "Notifications in general");
    assert_eq!(open.current, Some("all"));
    assert_eq!(panels(cx), before, "the room stays closed");
    click(cx, ".quiet");
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("quiet")))]);
}

/// D500 by the mouse alone: from the room's menu to a level.
#[gpui::test]
fn a_level_is_chosen_by_the_mouse(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    reports(&workspace, GENERAL, false, &[], None, cx);
    let entry = workspace.update(cx, |ws, _| ws.timeline_context(0, GENERAL).raw());
    let subject = Subject::Room { entry, under: None };
    run(
        cx,
        Open {
            on: Some(subject),
            at: None,
        },
    );
    click(cx, ".levels");
    click(cx, ".mute");
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("mute")))]);
}

/// `SetLevel` needs no dialog, and is for a space too where the navigator
/// shows its tab.
#[gpui::test]
fn a_level_is_set_at_once(cx: &mut TestAppContext) {
    const SPACE: RoomKey = RoomKey(10);
    let (workspace, told, cx) = window(cx);
    let level = actions::LevelArg::All;
    run(
        cx,
        actions::SetLevel {
            level,
            space: false,
        },
    );
    run(cx, actions::SetLevel { level, space: true });
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "no space is shown: {said}");
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("all")))]);
    workspace.update(cx, |ws, cx| {
        ws.accounts[0].strip.push_back(SpaceTab {
            space: SPACE,
            name: "gardening".to_owned(),
            face: Face::default(),
        });
        ws.nav.tab = Tab::Space(SPACE);
        cx.notify();
    });
    run(cx, actions::SetLevel { level, space: true });
    assert_eq!(levels_told(&told), [(SPACE, Some(json!("all")))]);
    // The room selected in the inbox, whose menu offers the same.
    arrives(&workspace, 40, NO_HOURS, cx);
    run(cx, crate::notify::actions::OpenInbox);
    let level = actions::LevelArg::Quiet;
    let space = false;
    run(cx, actions::SetLevel { level, space });
    assert_eq!(levels_told(&told), [(GENERAL, Some(json!("quiet")))]);
    reports(&workspace, SPACE, true, &[], None, cx);
    run(cx, actions::Levels { space: true });
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(open.title, "Notifications in gardening");
    assert!(
        open.text.contains("names this space as its main one"),
        "{}",
        open.text
    );
}

/// D506 by keys alone: the checkbox under the levels says what `@room` counts
/// as, and changes it while the dialog stays open.
#[gpui::test]
fn what_everyone_counts_as_is_chosen_by_keys(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    everyone_is(&workspace, None, None, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(open.ticked, ["room_mentions"]);
    press(cx, "up up enter");
    assert_eq!(everyone_told(&told), [(GENERAL, Some(json!("message")))]);
    let open = dialog(&workspace, cx).expect("it stays open");
    assert_eq!((open.ticked.len(), open.selected), (0, 5));
    let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
    let said = notice.map_or_default(|said| said.to_string());
    assert_eq!(said, "@room counts as an ordinary message in this room");

    // Back to what the room follows: it keeps nothing of its own.
    everyone_is(&workspace, None, Some("message"), cx);
    press(cx, "enter");
    assert_eq!(everyone_told(&told), [(GENERAL, None)]);
    let open = dialog(&workspace, cx).expect("it stays open");
    assert_eq!(open.ticked, ["room_mentions"]);
    press(cx, "escape");
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(levels_told(&told), [], "no level was touched");

    // Against an account where `@room` is an ordinary message.
    everyone_is(&workspace, Some("message"), None, cx);
    press(cx, "space q n");
    let open = dialog(&workspace, cx).expect("the dialog");
    assert!(open.ticked.is_empty(), "{:?}", open.ticked);
    press(cx, "escape space q e");
    assert_eq!(everyone_told(&told), [(GENERAL, Some(json!("mention")))]);
}

/// D506 by the mouse alone: the checkbox, and the menu of a message that was
/// to everyone, which no other message's has.
#[gpui::test]
fn what_everyone_counts_as_is_chosen_by_the_mouse(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    everyone_is(&workspace, None, None, cx);
    let entry = workspace.update(cx, |ws, _| ws.timeline_context(0, GENERAL).raw());
    let menu = |on: Subject, cx: &mut VisualTestContext| {
        let open = Open {
            on: Some(on),
            at: None,
        };
        run(cx, open);
    };
    menu(Subject::Room { entry, under: None }, cx);
    click(cx, ".levels");
    click(cx, ".choice.room_mentions");
    assert_eq!(everyone_told(&told), [(GENERAL, Some(json!("message")))]);
    assert!(dialog(&workspace, cx).is_some_and(|open| open.ticked.is_empty()));
    press(cx, "escape");

    press(cx, "shift-enter");
    let mut to_all = message_row(6, false);
    (to_all.mention, to_all.everyone) = (true, true);
    let values = [message_row(5, false), to_all].into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let panel = workspace.update(cx, |ws, _| ws.layout.focused_panel().raw());
    let offers = |cx: &mut VisualTestContext| {
        let all = cx.update(|window, cx| Pressables::drawn(window, cx));
        all.iter().any(|d| d.id.ends_with(".room_mentions"))
    };
    menu(Subject::Row { panel, row: 5 }, cx);
    assert!(!offers(cx), "message 5 was to nobody");
    press(cx, "escape");
    menu(Subject::Row { panel, row: 6 }, cx);
    click(cx, ".room_mentions");
    assert_eq!(everyone_told(&told), [(GENERAL, Some(json!("message")))]);
}

/// `SetRoomMentions` says which it is to be, and takes the room's own away.
#[gpui::test]
fn what_everyone_counts_as_is_set_at_once(cx: &mut TestAppContext) {
    use actions::{CountsArg, SetRoomMentions};
    let (workspace, told, cx) = window(cx);
    everyone_is(&workspace, Some("message"), Some("mention"), cx);
    for (counts, kept, said) in [
        (CountsArg::Mention, Some(json!("mention")), "a mention"),
        (
            CountsArg::Message,
            Some(json!("message")),
            "an ordinary message",
        ),
        (CountsArg::Default, None, "an ordinary message"),
    ] {
        let counts = Some(counts);
        run(
            cx,
            SetRoomMentions {
                counts,
                space: false,
            },
        );
        assert_eq!(everyone_told(&told), [(GENERAL, kept)]);
        let notice = cx.update(|_, cx| workspace.read(cx).notice.clone());
        let notice = notice.map_or_default(|said| said.to_string());
        assert_eq!(notice, format!("@room counts as {said} in this room"));
    }
    let space = SetRoomMentions {
        counts: None,
        space: true,
    };
    run(cx, space);
    let said = status(&workspace, cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "no space is shown: {said}");
}

/// "Did this notify?" says that a message was to everyone, and leads to the
/// checkbox.
#[gpui::test]
fn an_answer_says_that_a_message_was_to_everyone(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    everyone_is(&workspace, None, None, cx);
    arrives(&workspace, 1, NO_HOURS, cx);
    read_message(&workspace, cx);
    for (rule, everyone, start, end) in [
        (
            PushRule::Notifies,
            RoomMentions::Mention,
            "Yes.",
            "counts as a mention here. You can change that beside the level.",
        ),
        (
            PushRule::RoomMentionsOnly,
            RoomMentions::Ordinary,
            "No.",
            "(@room), which counts as an ordinary message here.",
        ),
    ] {
        told.lock().expect("the lock").message = Some(MessageNotifies {
            event: (rule == PushRule::Notifies).then(|| named(1)),
            own: false,
            rule,
            level: Some(MENTIONS),
            everyone: Some(everyone),
        });
        run(cx, actions::Why::default());
        let open = dialog(&workspace, cx).expect("an answer");
        assert!(open.text.starts_with(start), "{}", open.text);
        assert!(open.text.ends_with(end), "{}", open.text);
        assert_eq!(open.choices, ["levels", "close"]);
        press(cx, "escape");
    }
}

/// A notification says that a mention was of everyone, but not where such a
/// message is an ordinary one, nor where it names no sender.
#[gpui::test]
fn a_notification_says_who_was_mentioned(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    let text = "a sender: a message";
    let to_all = "a sender to everyone: a message";
    for (event, everyone, highlight, content, body) in [
        (1, false, true, ContentLevel::Full, text),
        (2, true, true, ContentLevel::Full, to_all),
        (3, true, false, ContentLevel::Full, text),
        (4, true, true, ContentLevel::Generic, "New message"),
    ] {
        let mut facts = facts(event, NO_HOURS);
        (facts.everyone, facts.push_highlight) = (everyone, highlight);
        facts.settings.content = content;
        workspace.update(cx, |ws, cx| {
            ws.account_event(0, AccountEvent::Notification(facts.into()), cx);
        });
        let shown = workspace.read_with(cx, |ws, _| ws.notifier.latest_text());
        assert_eq!(shown.map(|(_, body)| body).as_deref(), Some(body));
    }
}

/// A message to everyone is drawn as a mention, and taken for one by the
/// jumps, only where it counts as one.
#[gpui::test]
fn a_row_to_everyone_is_marked_as_the_setting_says(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    press(cx, "shift-enter");
    let row = |key, everyone| {
        let mut row = message_row(key, false);
        (row.mention, row.everyone) = (true, everyone);
        row
    };
    let values = [row(5, false), row(6, true)].into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let marked = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let rows = ws.read_rows(0, GENERAL, cx);
            rows.iter().map(|row| row.mention).collect::<Vec<_>>()
        })
    };
    assert_eq!(marked(cx), [true, true]);
    everyone_is(&workspace, None, Some("message"), cx);
    assert_eq!(marked(cx), [true, false]);
}

/// Pings of everyone leave the profile's total where they are ordinary
/// messages (NL-11).
#[gpui::test]
fn the_total_leaves_out_pings_of_everyone(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    workspace.update(cx, |ws, cx| {
        let model = &mut ws.accounts[0];
        let mut entry = model.rooms[0].clone();
        entry.everyone = 2;
        model.rooms.set(0, entry);
        cx.notify();
    });
    assert_eq!(badge(&workspace, cx), 3);
    everyone_is(&workspace, Some("message"), None, cx);
    assert_eq!(badge(&workspace, cx), 1);
}

/// "Does this notify?" names the level and leads to its dialog (D502).
#[gpui::test]
fn an_answer_by_the_level_leads_to_it(cx: &mut TestAppContext) {
    let (workspace, told, cx) = window(cx);
    reports(&workspace, GENERAL, false, &[], None, cx);
    told.lock().expect("the lock").room = Some(RoomNotifies {
        push: RoomPush::Nothing,
        level: Some(RoomLevel {
            level: Level::Mute,
            from: LevelFrom::Homeserver,
        }),
        settings: Some((settings(), NO_HOURS)),
    });
    press(cx, "space q r");
    let open = dialog(&workspace, cx).expect("an answer");
    assert_eq!(open.text, "No. Another app set this room to: Mute.");
    assert_eq!(open.choices, ["levels", "close"]);
    press(cx, "enter");
    let open = dialog(&workspace, cx).expect("the levels");
    assert_eq!(open.title, "Notifications in general");
}

/// A profile's total of mentions counts what its rooms show: none of a room
/// that its level mutes (D501).
#[gpui::test]
fn the_total_leaves_out_a_room_muted_by_its_level(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window(cx);
    assert_eq!(badge(&workspace, cx), 3);
    level_is(&workspace, Level::Quiet, LevelFrom::Room, cx);
    assert_eq!(badge(&workspace, cx), 3);
    level_is(&workspace, Level::Mute, LevelFrom::Room, cx);
    assert_eq!(badge(&workspace, cx), 0);
}

/// "Until 08:00" is today's before it and tomorrow's from it on, by the
/// clock on the wall across a change to summer time too.
#[test]
fn morning_is_the_next_eight() {
    let utc = TimeZone::UTC;
    assert_eq!(next_morning(monday(7), &utc), Some(monday(8)));
    let day = 24 * 60 * 60 * 1000;
    assert_eq!(next_morning(monday(8), &utc), Some(monday(8) + day));
    assert_eq!(next_morning(monday(23), &utc), Some(monday(8) + day));
    assert_eq!(next_morning(u64::MAX, &utc), None);

    // Clocks go from 02:00 to 03:00 on Sunday 2026-03-08.
    let zone = TimeZone::posix("AAA5BBB,M3.2.0,M11.1.0").expect("a zone");
    let at = |day, hour| {
        let at = zone.to_timestamp(date(2026, 3, day).at(hour, 0, 0, 0));
        u64::try_from(at.expect("a time").as_millisecond()).expect("after 1970")
    };
    assert_eq!(next_morning(at(7, 22), &zone), Some(at(8, 8)));
    assert_eq!(at(8, 8) - at(7, 22), 9 * 60 * 60 * 1000);
}
