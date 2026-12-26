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
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_core::notify::{ContentLevel, NotifySettings, SharedEvent};
use kyubi_core::quiet::{Mute, PushRule, QuietHours, RoomPush};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::quiet::{MessageNotifies, Mutes, QuietCommand, RoomNotifies, Shown};
use kyubi_matrix::account::rows::{RoomKey, RowKey, SpaceTab};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::{Keymap, KeymapPreset};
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
                    assert_eq!(change.key, "notifications.level");
                    told.levels.push((room, change.value));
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
    let (workspace, cx) = workspace_in(cx, handles, Keymap::vim(KeymapPreset::Standard));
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
    cx.update(|_, cx| workspace.read(cx).badge())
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
    let facts = NotifyFacts {
        room: GENERAL,
        event: named(event),
        at: 0,
        root: None,
        sender: 500,
        encrypted: false,
        push_notify: true,
        push_highlight: false,
        thread: None,
        sender_name: "a sender".to_owned(),
        sender_named: true,
        room_name: String::new(),
        body: "a message".to_owned(),
        html: None,
        settings: settings(),
        own: vec![900],
        hours,
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(account, AccountEvent::Notification(facts.into()), cx);
    });
    cx.update(|_, cx| crate::notify::counts(cx).2)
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

/// While a room is muted its highlights are out of the window title's total,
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
    let title = |cx: &mut VisualTestContext| cx.update(|_, cx| workspace.read(cx).title.clone());
    assert_eq!((badge(&workspace, cx), marked(cx)), (3, (0, false)));
    tell(&workspace, room_muted(Mute::Until(monday(8))), cx);
    assert_eq!((badge(&workspace, cx), marked(cx)), (0, (1, true)));
    assert_eq!(arrives(&workspace, 1, NO_HOURS, cx), 0);
    assert_eq!(title(cx).as_deref(), Some("Kyubi"));

    cx.executor().advance_clock(Duration::from_mins(59));
    assert_eq!((badge(&workspace, cx), marked(cx)), (0, (1, true)));
    cx.executor().advance_clock(Duration::from_secs(61));
    assert_eq!((badge(&workspace, cx), marked(cx)), (3, (0, false)));
    assert_eq!(title(cx).as_deref(), Some("(3) Kyubi"));
    assert_eq!(arrives(&workspace, 2, NO_HOURS, cx), 1);

    // An ended mute stays ended when the clock is set back an hour.
    cx.update(|_, cx| cx.global_mut::<TestClock>().wall -= 60 * 60 * 1000);
    assert_eq!((badge(&workspace, cx), marked(cx)), (3, (0, false)));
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
        Some("notifications.quiet_hours")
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
    assert_eq!(selected, Some("notifications.enabled"));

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
            themed: false,
            value: json!(value),
            locked: false,
            default: json!("mentions"),
            layers: layers.iter().enumerate().map(layer).collect(),
        },
        layer: own.and(last),
        own: own.map(|own| json!(own)),
    };
    let report = RoomReport {
        space,
        settings: [("notifications.level", setting)].into(),
    };
    cx.update(|_, cx| {
        let acct = workspace.read(cx).accounts[0].acct.to_string();
        cx.default_global::<RoomReports>().put(&acct, room, report);
    });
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
    let all = ["default", "all", "mentions", "quiet", "mute", "settings"];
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
        Some("notifications.level")
    );
    assert_eq!(levels_told(&told), []);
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
    workspace.update(cx, |ws, _| ws.inbox_is_stale());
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

/// The window title counts the mentions that rooms show: none of a room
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
