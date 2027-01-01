// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the page that sets several rooms together (`several.rs`,
//! D1020): that it says where the rooms differ, that nothing is changed
//! before the list of changes was agreed to, and that a room which became
//! something else meanwhile is left alone and named. What is compared and
//! counted is the core's (`kyubi_core::several_rooms`, component 175).

use gpui::TestAppContext;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::room_settings::{RoomChange, RoomSettingsError};
use kyubi_matrix::account::rows::RoomKey;

use super::context_menu_tests::{click, drawn};
use super::drag_tests::{press, run, status};
use super::room_settings_tests::{Window, window};
use super::several::actions::{Choose, Discard, OtherSide, Select, TakeOut};
use super::{PanelKind, SettingsOf};
use crate::actions::OpenNavigator;
use crate::settings::RoomReports;
use crate::snapshot::{ModelSnap, SeveralLineSnap, SeveralRowSnap};

const AUTOLOAD: &str = "privacy.media.autoload";
const TYPING: &str = "privacy.activity.typing_notices";
const QUALITY: &str = "writing.images.jpeg_quality";

/// What the focused page shows.
struct Shown {
    side: &'static str,
    rooms: Vec<u64>,
    lines: Vec<SeveralLineSnap>,
    selected: usize,
    settings: usize,
    review: Option<&'static str>,
    changes: Vec<SeveralRowSnap>,
    to_make: usize,
}

impl Shown {
    fn line(&self, key: &str) -> &SeveralLineSnap {
        let line = self.lines.iter().find(|line| line.line == key);
        line.unwrap_or_else(|| panic!("no line {key} in {:?}", self.lines))
    }

    fn place(&self, key: &str) -> usize {
        let place = self.lines.iter().position(|line| line.line == key);
        place.expect("a line")
    }

    /// The changes: each room, whether its change is to be made, and what
    /// became of it.
    fn made(&self) -> Vec<(u64, bool, Option<&'static str>)> {
        self.changes
            .iter()
            .map(|c| (c.room, c.on, c.told))
            .collect()
    }
}

impl Window<'_> {
    fn page(&mut self) -> Shown {
        self.cx.update(|_, cx| {
            let ws = self.workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::SeveralRooms {
                    side,
                    rooms,
                    lines,
                    selected,
                    settings,
                    review,
                    changes,
                    to_make,
                    ..
                }) => Shown {
                    side,
                    rooms,
                    lines,
                    selected,
                    settings,
                    review,
                    changes,
                    to_make,
                },
                _ => panic!("the focused panel is no page for several rooms"),
            }
        })
    }

    /// Gives `room` a value of its own, as its editor would.
    fn give(&mut self, room: u64, key: &str, value: Option<serde_json::Value>) {
        let (done, _answer) = tokio::sync::oneshot::channel();
        self.answer(Command::ChangeRoomSettings {
            room: RoomKey(room),
            changes: vec![RoomChange {
                key: key.to_owned(),
                value,
            }],
            done,
        });
        self.cx.run_until_parked();
    }

    /// What `room` itself holds for `key`.
    fn held(&mut self, room: u64, key: &'static str) -> Option<serde_json::Value> {
        let (done, _answer) = tokio::sync::oneshot::channel();
        let room = RoomKey(room);
        self.answer(Command::ReportRoomSettings { room, done });
        self.cx.update(|_, cx| {
            let acct = self.workspace.read(cx).accounts[0].acct.to_string();
            let report = cx.global::<RoomReports>().get(&acct, room);
            report.and_then(|report| report.settings.get(key)?.own.clone())
        })
    }

    /// Ticks the navigator's first `count` rooms by its keys and opens their
    /// settings from the bar.
    fn open_settings(&mut self, count: usize) {
        run(self.cx, OpenNavigator);
        press(self.cx, "escape g g x");
        for _ in 1..count {
            press(self.cx, "shift-j");
        }
        self.press_at(".ticked.settings");
        self.serve();
    }

    /// Clicks the element whose accessibility ID ends with `end`.
    fn press_at(&mut self, end: &str) {
        let at = drawn(self.cx, "kyubi.panel.", end);
        click(self.cx, at);
    }

    /// The next command the account was asked, without an answer.
    fn next(&mut self) -> Command {
        let mut asked = self.inbox.lock().expect("the inbox");
        assert_eq!(asked.len(), 1, "one command at a time");
        asked.remove(0)
    }
}

/// By the mouse alone: the page says where the rooms differ, a value is
/// chosen for all, the list says what would change, and only then is it
/// changed, in the rooms that have not got it.
#[gpui::test]
fn several_rooms_are_set_by_the_mouse(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.give(2, TYPING, Some(true.into()));
    w.open_settings(3);
    let page = w.page();
    assert_eq!((page.side, page.rooms.as_slice()), ("mine", &[1, 2, 3][..]));
    assert_eq!(page.line(AUTOLOAD).state, "same");
    let line = page.line(TYPING);
    // As they are, on, off, usual.
    assert_eq!((line.state, line.offers), ("different", 4));
    assert_eq!((line.chosen, line.edited), (Some(0), false));

    // Into view, as the wheel would.
    let line = page.place(TYPING);
    run(w.cx, Select { line });
    w.press_at(&format!("{TYPING}.value.1"));
    let page = w.page();
    assert_eq!(page.line(TYPING).chosen, Some(1));
    assert_eq!((page.settings, page.review), (1, None));
    assert_eq!(w.held(1, TYPING), None, "nothing is changed yet");

    w.press_at(".review");
    let page = w.page();
    assert_eq!((page.review, page.to_make), (Some("asking"), 2));
    let asked = [(1, true, None), (3, true, None)];
    assert_eq!(page.made(), asked, "room 2 has it already");
    assert_eq!(w.held(1, TYPING), None, "nothing is changed yet");

    w.press_at(".make");
    w.serve();
    let page = w.page();
    assert_eq!((page.review, page.settings), (None, 0), "back on the page");
    assert_eq!(page.line(TYPING).state, "same");
    for room in 1..=3 {
        assert_eq!(w.held(room, TYPING), Some(true.into()));
    }
}

/// By the keys alone, with "Usual", which takes the rooms' own values away,
/// and a change that is left out.
#[gpui::test]
fn several_rooms_are_set_by_the_keys(cx: &mut TestAppContext) {
    let mut w = window(cx);
    for room in 1..=3 {
        w.give(room, TYPING, Some(true.into()));
    }
    run(w.cx, OpenNavigator);
    press(w.cx, "g g x shift-j shift-j secondary-shift-,");
    w.serve();
    let to = w.page().place(TYPING);
    for _ in 0..to {
        press(w.cx, "j");
    }
    assert_eq!(w.page().selected, to);
    // On, off, usual: all three have the first.
    assert_eq!(w.page().line(TYPING).chosen, Some(0));
    press(w.cx, "l l");
    assert_eq!(w.page().line(TYPING).chosen, Some(2));
    press(w.cx, "u");
    assert_eq!(w.page().line(TYPING).chosen, Some(0), "undone");
    press(w.cx, "l l secondary-s");
    assert_eq!(w.page().review, Some("asking"));
    press(w.cx, "j x");
    let left = [(1, true, None), (2, false, None), (3, true, None)];
    assert_eq!((w.page().made(), w.page().to_make), (left.to_vec(), 2));
    press(w.cx, "b");
    assert_eq!(w.page().made(), left, "one setting for each room");
    press(w.cx, "secondary-enter");
    w.serve();
    let held = [1, 2, 3].map(|room| w.held(room, TYPING).is_some());
    assert_eq!(held, [false, true, false]);
}

/// A room whose value became another after the list was shown is left alone,
/// and the list stays and says so; the rest are changed.
#[gpui::test]
fn a_room_that_changed_meanwhile_is_left_alone(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.open_settings(3);
    let line = w.page().place(AUTOLOAD);
    // Any but the first choice, which is "never".
    run(w.cx, Choose { line, value: 1 });
    press(w.cx, "secondary-s");
    let agreed = w.page().made();
    assert_eq!(agreed.len(), 3);
    w.give(2, AUTOLOAD, Some("never".into()));
    assert_eq!(w.page().made(), agreed, "the list is what it was");
    press(w.cx, "secondary-enter");
    w.serve();
    let page = w.page();
    assert_eq!(page.review, Some("made"));
    let told = [
        (1, true, Some("done")),
        (2, true, Some("not")),
        (3, true, Some("done")),
    ];
    assert_eq!(page.made(), told);
    assert_eq!(w.held(2, AUTOLOAD), Some("never".into()));
    press(w.cx, "escape");
    w.serve();
    let page = w.page();
    assert_eq!(page.review, None);
    assert_eq!(page.line(AUTOLOAD).state, "different");
    assert_eq!(page.settings, 1, "what was chosen is still there");
}

/// Stopping ends after the change under way, a refusal of the account's is
/// told, and no room is asked before the one before it answered.
#[gpui::test]
fn making_the_changes_can_be_stopped(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.open_settings(3);
    let line = w.page().place(TYPING);
    run(w.cx, Choose { line, value: 0 });
    press(w.cx, "secondary-s secondary-enter");
    let report = w.next();
    assert!(matches!(
        report,
        Command::ReportRoomSettings {
            room: RoomKey(1),
            ..
        }
    ));
    w.answer(report);
    w.cx.run_until_parked();
    let Command::ChangeRoomSettings { room, done, .. } = w.next() else {
        panic!("the change follows");
    };
    assert_eq!(room, RoomKey(1));
    press(w.cx, "escape");
    let _gone = done.send(Err(RoomSettingsError::NotSaved));
    w.cx.run_until_parked();
    let page = w.page();
    assert_eq!(page.review, Some("made"));
    let not = Some("not");
    assert_eq!(
        page.made(),
        [(1, true, not), (2, true, not), (3, true, not)]
    );
    assert_eq!(w.held(1, TYPING), None);
}

/// A number is written in a field, which stays open while it holds none.
#[gpui::test]
fn a_value_is_written_for_all(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.give(1, QUALITY, Some(70.into()));
    w.open_settings(2);
    let line = w.page().place(QUALITY);
    run(w.cx, Select { line });
    press(w.cx, "enter");
    w.cx.simulate_input("nine");
    press(w.cx, "enter");
    let said = status(&w.workspace, w.cx).unwrap_or_default();
    assert!(said.starts_with("Refused: "), "{said}");
    assert!(!w.page().line(QUALITY).edited);
    press(w.cx, "secondary-a");
    w.cx.simulate_input("55");
    press(w.cx, "enter");
    let page = w.page();
    assert!(page.line(QUALITY).edited);
    // As they are, 70, 55 and usual.
    assert_eq!(
        (page.line(QUALITY).offers, page.line(QUALITY).chosen),
        (4, Some(2))
    );
    // The keys are the lines' again.
    press(w.cx, "secondary-s secondary-enter");
    w.serve();
    assert_eq!(w.held(1, QUALITY), Some(55.into()));
    assert_eq!(w.held(2, QUALITY), Some(55.into()));
}

/// A room whose settings could not be read is never changed, and the page
/// does not say that all have the same.
#[gpui::test]
fn a_room_that_could_not_be_read_is_not_changed(cx: &mut TestAppContext) {
    let mut w = window(cx);
    run(w.cx, OpenNavigator);
    press(w.cx, "g g x shift-j");
    w.press_at(".ticked.settings");
    let asked = std::mem::take(&mut *w.inbox.lock().expect("the inbox"));
    for command in asked {
        match command {
            Command::ReportRoomSettings {
                room: RoomKey(1),
                done,
            } => {
                let _gone = done.send(Err(RoomSettingsError::NotSaved));
            }
            other => w.answer(other),
        }
    }
    w.cx.run_until_parked();
    let page = w.page();
    assert_eq!(page.line(TYPING).state, "unread");
    let line = page.place(TYPING);
    run(w.cx, Choose { line, value: 1 });
    press(w.cx, "secondary-s");
    assert_eq!(w.page().made(), [(2, true, None)]);
}

/// A room is taken out of the page by its chip, and what was chosen goes on
/// for the rest; the last one stays.
#[gpui::test]
fn a_room_is_taken_out(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.open_settings(3);
    let line = w.page().place(TYPING);
    run(w.cx, Choose { line, value: 0 });
    w.press_at(".room.1.take_out");
    assert_eq!(w.page().rooms, [1, 3]);
    assert_eq!(w.page().settings, 1);
    run(w.cx, TakeOut { room: 0 });
    run(w.cx, TakeOut { room: 0 });
    assert_eq!(w.page().rooms, [3]);
    press(w.cx, "shift-u");
    assert_eq!(w.page().settings, 0);
    run(w.cx, Discard);
}

/// One ticked room opens its own editor, and what is ticked counts, not the
/// row the keys are on.
#[gpui::test]
fn one_ticked_room_opens_its_own_editor(cx: &mut TestAppContext) {
    let mut w = window(cx);
    run(w.cx, OpenNavigator);
    press(w.cx, "g g x j");
    w.press_at(".ticked.settings");
    let one = PanelKind::Settings(SettingsOf::Room(0, RoomKey(1)));
    assert_eq!(w.kind(), one);
}

/// What was chosen outlives a look at another room: the page becomes a tab
/// of its own. Its changes go on when it is closed.
#[gpui::test]
fn the_page_stays_once_something_is_chosen(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.open_settings(2);
    let line = w.page().place(TYPING);
    run(w.cx, Choose { line, value: 0 });
    let kept = w.workspace.read_with(w.cx, |ws, _| {
        !ws.layout.is_preview(ws.layout.focused_panel())
    });
    assert!(kept);
    press(w.cx, "secondary-s secondary-enter");
    run(w.cx, crate::actions::Close);
    w.serve();
    assert_eq!(w.held(1, TYPING), Some(true.into()));
    assert_eq!(w.held(2, TYPING), Some(true.into()));
    run(w.cx, OtherSide);
}
