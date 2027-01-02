// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of a room's own settings (`room_settings.rs`, D146): the menu
//! of a room opens an editor of what that room can hold, a change made there
//! is the room's alone, and a reset asks first. The fake account keeps what
//! it is asked, and [`serve`] answers it as the actor and `kyubi` do, over
//! the window's own settings store.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::{BorrowAppContext as _, Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph, System};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, Tab};
use kyubi_matrix::account::room_settings::RoomSettingsError;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target, WriteError};

use super::context_menu_tests::{click, drawn, pick, right_click};
use super::drag_tests::{press, rooms, run, status};
use super::open_by_mouse_tests::{BACK, side_button};
use super::room_settings::actions::{OpenSettings, ResetSettings};
use super::text_edits_tests::{saved, settle, stand_in};
use super::{PanelKind, SettingsOf, Workspace};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::{DiscardText, FinishText, OpenFile, Select, Set};
use crate::snapshot::{ModelSnap, SettingRowSnap};
use crate::text_edit::Whose;
use crate::text_editor::Opened;

const AUTOLOAD: &str = "privacy.media.autoload";
const TYPING: &str = "privacy.activity.typing_notices";
const QUALITY: &str = "writing.images.jpeg_quality";

pub(super) type Inbox = Arc<Mutex<Vec<Command>>>;

/// An account that keeps the commands on its rooms' settings.
struct Keeping {
    acct: AcctId,
    inbox: Inbox,
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let kept = matches!(
            command,
            Command::ReportRoomSettings { .. }
                | Command::ChangeRoomSettings { .. }
                | Command::ResetRoomSettings { .. }
                | Command::TypeRoomSettings { .. }
                | Command::ReloadRoomSettings
                | Command::Moderation(_)
        );
        if kept && let Ok(mut inbox) = self.inbox.lock() {
            inbox.push(command);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) struct Window<'a> {
    pub(super) workspace: Entity<Workspace>,
    acct: String,
    pub(super) inbox: Inbox,
    config: PathBuf,
    pub(super) cx: &'a mut VisualTestContext,
}

/// The room ID of a key, which only the account knows.
pub(super) fn room_id(room: RoomKey) -> String {
    format!("!room-{}:example.org", room.0)
}

/// Whether the fake account has `room` as a space.
fn is_space(room: RoomKey) -> bool {
    room.0 >= 70
}

/// A window with rooms in the navigator, whose first account answers through
/// [`serve`].
pub(super) fn window(cx: &mut TestAppContext) -> Window<'_> {
    window_with(cx, None)
}

/// [`window`], where the account's settings file holds `plain`.
pub(super) fn window_with<'a>(cx: &'a mut TestAppContext, plain: Option<&str>) -> Window<'a> {
    let name = std::thread::current().name().map(str::to_owned);
    let name = name.unwrap_or_default().replace(':', "-");
    let config = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&config);
    let acct = AcctId::new_random();
    let own = config.join("accounts").join(acct.to_string());
    std::fs::create_dir_all(&own).expect("the config directory");
    if let Some(plain) = plain {
        std::fs::write(own.join("settings.jsonc"), plain).expect("the account's file");
    }
    let mut settings = Settings::load(Options {
        config: config.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    let info = AccountInfo {
        profile: "default".to_owned(),
        network: NetworkPolicy::Direct,
    };
    settings.set_account(&acct.to_string(), info);
    settings
        .set_rooms(&acct.to_string(), RoomsText::Missing)
        .expect("taken");
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (workspace, cx) = rooms(cx);
    let inbox = Inbox::default();
    workspace.update(cx, |ws, _| {
        ws.accounts[0].acct = acct;
        ws.accounts[0].handle = Arc::new(Keeping {
            acct,
            inbox: Arc::clone(&inbox),
        });
    });
    Window {
        workspace,
        acct: acct.to_string(),
        inbox,
        config,
        cx,
    }
}

impl Window<'_> {
    /// Answers what the account was asked, until it is asked nothing more.
    pub(super) fn serve(&mut self) {
        loop {
            let asked = std::mem::take(&mut *self.inbox.lock().expect("the inbox"));
            if asked.is_empty() {
                return;
            }
            for command in asked {
                self.answer(command);
            }
            self.cx.run_until_parked();
        }
    }

    pub(super) fn answer(&mut self, command: Command) {
        let acct = self.acct.clone();
        self.cx.update(|_, cx| match command {
            Command::ReportRoomSettings { room, done } => {
                let facts = Facts {
                    os: System::Linux,
                    direct: false,
                    encrypted: true,
                    join_rule: JoinRule::Invite,
                    membership: Membership::Join,
                    low_priority: false,
                    favourite: false,
                    thread: false,
                };
                let graph = SpaceGraph { rooms: Vec::new() };
                let id = room_id(room);
                let (id, graph) = (id.as_str(), &graph);
                let place = if is_space(room) {
                    Place::Space { id, facts, graph }
                } else {
                    Place::Room { id, facts, graph }
                };
                let settings = &cx.global::<SettingsGlobal>().0;
                let report = settings.report_room(&acct, place).expect("a report");
                cx.default_global::<RoomReports>().put(&acct, room, report);
                let _gone = done.send(Ok(()));
            }
            Command::ChangeRoomSettings {
                room,
                changes,
                done,
            } => {
                let edits: Vec<Edit> = changes
                    .into_iter()
                    .map(|change| Edit {
                        target: target(&acct, room),
                        condition: None,
                        key: change.key,
                        op: change.value.map_or(EditOp::Remove, EditOp::Set),
                    })
                    .collect();
                let text = cx.global::<SettingsGlobal>().0.edit_rooms(&acct, &edits);
                let text = text.expect("the store allows it");
                cx.update_global::<SettingsGlobal, _>(|settings, _| {
                    settings.0.set_rooms(&acct, RoomsText::Text(text))
                })
                .expect("taken");
                let _gone = done.send(Ok(()));
            }
            Command::TypeRoomSettings { room, typed, done } => {
                let (settings, target) = (&cx.global::<SettingsGlobal>().0, target(&acct, room));
                let text = settings.accept_room_text(
                    &acct,
                    &target,
                    &typed.typed,
                    typed.base.as_ref().map(|b| b.as_str()),
                );
                let answer = text
                    .map_err(|e| match e {
                        WriteError::Conflict => RoomSettingsError::Changed,
                        e => RoomSettingsError::Refused(e.to_string()),
                    })
                    .map(|text| {
                        cx.update_global::<SettingsGlobal, _>(|settings, _| {
                            settings.0.set_rooms(&acct, RoomsText::Text(text))
                        })
                        .expect("taken");
                    });
                let _gone = done.send(answer);
            }
            Command::ResetRoomSettings { room, done } => {
                cx.update_global::<SettingsGlobal, _>(|settings, _| {
                    let text = settings
                        .0
                        .clear_room(&acct, &target(&acct, room))
                        .expect("cleared");
                    settings.0.set_rooms(&acct, RoomsText::Text(text))
                })
                .expect("taken");
                let _gone = done.send(Ok(()));
            }
            _ => {}
        });
    }

    /// The focused editor: its rows, its last message and whether it asks.
    fn shown(&mut self) -> (Vec<SettingRowSnap>, Option<(String, bool)>, bool) {
        self.cx.update(|_, cx| {
            let ws = self.workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Settings {
                    rows,
                    message,
                    resetting,
                    ..
                }) => (rows, message, resetting),
                _ => panic!("the focused panel is no settings editor"),
            }
        })
    }

    /// The row of `key`: its value, where that comes from, and the value the
    /// room itself holds.
    fn row(&mut self, key: &str) -> (String, String, Option<String>) {
        let (rows, ..) = self.shown();
        let row = rows.into_iter().find(|r| r.key == key).expect("a row");
        (row.value, row.origin, row.here)
    }

    fn said(&mut self) -> String {
        self.shown().1.map_or_default(|(text, _)| text)
    }

    pub(super) fn kind(&mut self) -> PanelKind {
        self.cx.update(|_, cx| {
            let ws = self.workspace.read(cx);
            ws.panel_kind(ws.layout.focused_panel())
        })
    }

    /// Opens entry `id` of the menu of room `room` in the navigator.
    pub(super) fn menu_entry(&mut self, room: u64, id: &str) {
        let entry = self
            .workspace
            .update(self.cx, |ws, _| ws.timeline_context(0, RoomKey(room)).raw());
        let at = drawn(
            self.cx,
            "kyubi.panel.navigator.",
            &format!(".entry.{entry}"),
        );
        right_click(self.cx, at);
        pick(self.cx, id);
    }
}

fn target(acct: &str, room: RoomKey) -> Target {
    let (account, id) = (acct.to_owned(), room_id(room));
    if is_space(room) {
        Target::Space { account, space: id }
    } else {
        Target::Room { account, room: id }
    }
}

/// The value of `key` as text, for [`Window::row`].
fn is(value: &str, origin: &str, here: Option<&str>) -> (String, String, Option<String>) {
    (value.to_owned(), origin.to_owned(), here.map(str::to_owned))
}

/// A room's menu opens its settings, which list what a room can hold; a
/// change there is that room's alone, a reset of one setting takes it back,
/// and no file under the configuration directory names the room.
#[gpui::test]
fn a_rooms_settings_are_changed_from_its_menu(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.menu_entry(2, "settings");
    assert_eq!(
        w.kind(),
        PanelKind::Settings(SettingsOf::Room(0, RoomKey(2)))
    );
    assert_eq!(w.shown().0.len(), 0, "the account has not answered");
    w.serve();
    let keys: Vec<&str> = w.shown().0.iter().map(|r| r.key).collect();
    assert!(keys.contains(&AUTOLOAD) && keys.contains(&TYPING));
    assert!(!keys.contains(&"network.tor.required"), "{keys:?}");
    assert_eq!(w.row(TYPING), is("false", "default", None));

    // By the keyboard: a checkbox turns over once the account has done it,
    // and a second change waits for the first.
    let key = TYPING.to_owned();
    run(w.cx, Select { key });
    press(w.cx, "enter");
    assert_eq!(w.row(TYPING).0, "false");
    press(w.cx, "enter");
    assert!(w.said().contains("still being saved"));
    w.serve();
    assert_eq!(w.row(TYPING), is("true", "this-room", Some("true")));
    assert!(w.said().ends_with("for this room"), "{}", w.said());

    // Another room has its own.
    run(w.cx, crate::actions::OpenNavigator);
    w.menu_entry(3, "settings");
    w.serve();
    assert_eq!(w.row(TYPING), is("false", "default", None));
    let (key, value) = (AUTOLOAD.to_owned(), "never".to_owned());
    run(w.cx, Set { key, value });
    w.serve();
    assert_eq!(w.row(AUTOLOAD).0, "\"never\"");

    run(w.cx, crate::actions::OpenNavigator);
    w.menu_entry(2, "settings");
    w.serve();
    assert_eq!(w.row(AUTOLOAD).1, "default");
    let key = TYPING.to_owned();
    run(w.cx, Select { key });
    press(w.cx, "x");
    w.serve();
    assert_eq!(w.row(TYPING), is("false", "default", None));

    let mut dirs = vec![w.config.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).expect("listed").flatten() {
            if entry.path().is_dir() {
                dirs.push(entry.path());
            } else {
                let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
                assert!(!text.contains("!room-"), "{:?}", entry.path());
            }
        }
    }
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// Resetting a room asks first, by the menu and by a key; no answer but the
/// yes changes anything.
#[gpui::test]
fn a_room_is_reset_once_that_is_confirmed(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.menu_entry(3, "open");
    run(w.cx, crate::actions::OpenNavigator);
    w.menu_entry(2, "settings");
    w.serve();
    let (key, value) = (AUTOLOAD.to_owned(), "never".to_owned());
    run(w.cx, Set { key, value });
    w.serve();
    let set = w.row(AUTOLOAD);
    assert_eq!(set.1, "this-room");

    press(w.cx, "shift-x");
    assert!(w.shown().2, "it asks");
    side_button(w.cx, BACK);
    assert!(w.shown().2, "the mouse's back button leaves the question");
    press(w.cx, "escape");
    w.serve();
    assert!(!w.shown().2);
    assert_eq!(w.row(AUTOLOAD), set);

    run(w.cx, crate::actions::OpenNavigator);
    w.menu_entry(2, "reset_settings");
    w.serve();
    assert!(w.shown().2, "it asks");
    assert_eq!(w.row(AUTOLOAD), set, "nothing went yet");
    let at = drawn(w.cx, "kyubi.panel.settings.", ".reset.confirm");
    click(w.cx, at);
    w.serve();
    assert!(!w.shown().2);
    assert_eq!(w.row(AUTOLOAD).1, "default");
    assert!(w.said().starts_with("Reset"), "{}", w.said());
    side_button(w.cx, BACK);
    assert_eq!(w.kind(), PanelKind::Timeline(0, RoomKey(3)));
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// A space's editor changes and resets the space, from its tab.
#[gpui::test]
fn a_spaces_settings_are_its_own(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let tab = Tab::Space(RoomKey(77));
    w.workspace.update(w.cx, |ws, _| ws.nav.tab = tab);
    run(w.cx, OpenSettings { space: true });
    w.serve();
    let (key, value) = (AUTOLOAD.to_owned(), "never".to_owned());
    run(w.cx, Set { key, value });
    w.serve();
    assert_eq!(
        w.row(AUTOLOAD),
        is("\"never\"", "this-space", Some("\"never\""))
    );
    assert!(w.said().ends_with("for this space"), "{}", w.said());
    run(w.cx, ResetSettings { space: true });
    w.serve();
    press(w.cx, "y");
    w.serve();
    assert_eq!(w.row(AUTOLOAD).1, "default");
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// What an old plain table sets for the room is not the editor's to remove,
/// which it says, and says again after a reset.
#[gpui::test]
fn a_reset_tells_of_an_old_table(cx: &mut TestAppContext) {
    let id = room_id(RoomKey(2));
    let plain = format!(r#"{{ "rooms": {{ "{id}": {{ "{AUTOLOAD}": "all" }} }} }}"#);
    let mut w = window_with(cx, Some(&plain));
    w.menu_entry(2, "settings");
    w.serve();
    assert_eq!(w.row(AUTOLOAD), is("\"all\"", "this-room", None));
    let key = AUTOLOAD.to_owned();
    run(w.cx, Select { key });
    press(w.cx, "x");
    assert!(w.said().contains("settings file"), "{}", w.said());

    let (key, value) = (AUTOLOAD.to_owned(), "never".to_owned());
    run(w.cx, Set { key, value });
    w.serve();
    assert_eq!(w.row(AUTOLOAD).0, "\"never\"");
    press(w.cx, "shift-x");
    press(w.cx, "y");
    w.serve();
    assert_eq!(w.row(AUTOLOAD).0, "\"all\"");
    assert!(w.said().contains("still sets"), "{}", w.said());
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// A value typed in the field stays there until the change is made: a
/// refusal does not lose it.
#[gpui::test]
fn a_refused_change_keeps_what_was_typed(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.menu_entry(2, "settings");
    w.serve();
    let key = QUALITY.to_owned();
    run(w.cx, Select { key });
    press(w.cx, "enter");
    w.cx.simulate_input("61");
    press(w.cx, "enter");
    for command in std::mem::take(&mut *w.inbox.lock().expect("the inbox")) {
        if let Command::ChangeRoomSettings { done, .. } = command {
            let _gone = done.send(Err(RoomSettingsError::NotSaved));
        }
    }
    w.cx.run_until_parked();
    w.serve();
    assert!(w.said().starts_with("Refused"), "{}", w.said());
    assert_eq!(w.row(QUALITY).2, None);

    // The field is still open with its text, and has the keys.
    press(w.cx, "enter");
    w.serve();
    assert_eq!(w.row(QUALITY).0, "61");
    // Now it is closed, and the rows have them.
    press(w.cx, "x");
    w.serve();
    assert_eq!(w.row(QUALITY).2, None);
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// An answer that comes once its editor is gone says nothing in the editor
/// that has the panel's number since, nor lets a second change of it pass.
#[gpui::test]
fn a_late_answer_reaches_no_other_editor(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.menu_entry(2, "settings");
    w.serve();
    let set = |w: &mut Window<'_>, value: &str| {
        let (key, value) = (AUTOLOAD.to_owned(), value.to_owned());
        run(w.cx, Set { key, value });
    };
    set(&mut w, "never");
    let late = std::mem::take(&mut *w.inbox.lock().expect("the inbox"));
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel().raw();
        assert!(ws.editors.remove(&panel).is_some());
        ws.reconcile_composers(window, cx);
        assert!(ws.editors.contains_key(&panel), "another one");
    });
    let asked = std::mem::take(&mut *w.inbox.lock().expect("the inbox"));
    for command in asked {
        w.answer(command);
    }
    w.cx.run_until_parked();
    set(&mut w, "all");
    let second = std::mem::take(&mut *w.inbox.lock().expect("the inbox"));
    assert_eq!(second.len(), 1);
    for command in late {
        w.answer(command);
    }
    w.cx.run_until_parked();
    w.serve();
    assert_eq!(w.said(), "");
    set(&mut w, "joined");
    assert!(w.said().contains("still being saved"), "{}", w.said());
    for command in second {
        w.answer(command);
    }
    w.cx.run_until_parked();
    w.serve();
    assert_eq!(w.row(AUTOLOAD).0, "\"all\"");
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// A report made while its editor closed is not what the next editor of the
/// room shows first.
#[gpui::test]
fn an_old_report_is_not_shown(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.menu_entry(2, "settings");
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let panel = ws.layout.focused_panel();
        ws.edit(window, cx, |l| l.close(panel));
    });
    w.serve();
    run(w.cx, crate::actions::OpenNavigator);
    w.menu_entry(2, "settings");
    assert_eq!(w.shown().0.len(), 0, "nothing until the account answers");
    w.serve();
    assert_ne!(w.shown().0.len(), 0);
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// Where no room is shown or selected the actions say so, an account that
/// lost the room says that in the editor, and a space's tab stands for the
/// space.
#[gpui::test]
fn settings_of_no_room_are_refused(cx: &mut TestAppContext) {
    let mut w = window(cx);
    run(w.cx, crate::actions::OpenSettings);
    let before = w.kind();
    run(w.cx, OpenSettings::default());
    run(w.cx, ResetSettings::default());
    assert_eq!(w.kind(), before);
    let said = status(&w.workspace, w.cx).unwrap_or_default();
    assert!(said.starts_with("Refused"), "{said}");

    let tab = Tab::Space(RoomKey(77));
    w.workspace.update(w.cx, |ws, _| ws.nav.tab = tab);
    run(w.cx, OpenSettings { space: true });
    assert_eq!(
        w.kind(),
        PanelKind::Settings(SettingsOf::Room(0, RoomKey(77)))
    );
    for command in std::mem::take(&mut *w.inbox.lock().expect("the inbox")) {
        if let Command::ReportRoomSettings { done, .. } = command {
            let _gone = done.send(Err(RoomSettingsError::UnknownRoom));
        }
    }
    w.cx.run_until_parked();
    assert!(w.said().contains("no longer has the room"), "{}", w.said());
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// D211: the editor's heading names the room through the emoji module, so
/// an emoji in the name takes the face the setting names.
#[gpui::test]
fn a_rooms_name_is_drawn_with_the_chosen_emoji(cx: &mut TestAppContext) {
    let mut w = window(cx);
    w.workspace.update(w.cx, |ws, cx| {
        let model = &mut ws.accounts[0];
        let at = (0..model.rooms.len())
            .find(|at| model.rooms.get(*at).is_some_and(|e| e.room == RoomKey(2)))
            .expect("the room");
        let mut entry = model.rooms.get(at).cloned().expect("the room");
        entry.name = "Room \u{1f3e0}".to_owned();
        model.rooms.set(at, entry);
        cx.notify();
    });
    w.cx.run_until_parked();
    w.menu_entry(2, "settings");
    w.serve();
    let _before = crate::emoji::drawn::take();
    w.cx.update(|window, _| window.refresh());
    w.cx.run_until_parked();
    let drawn = crate::emoji::drawn::take();
    assert!(
        drawn
            .iter()
            .any(|text| text.starts_with("Settings for Room \u{1f3e0}")),
        "{drawn:?}"
    );
    let _clean = std::fs::remove_dir_all(&w.config);
}

/// What the tests below change in a room's text.
const SENDS_TYPING: &str = "privacy.activity.typing_notices";

/// A room's settings are edited as text as an account's are (D622): a save
/// goes through the room's account, a change made in the app reaches the
/// file, and neither the file nor what it holds names the room.
#[gpui::test]
fn a_rooms_settings_are_edited_as_text(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let cache = w.config.join("cache");
    w.cx.update(|_, cx| crate::text_edit::install_unwatched(&cache, cx));
    let files = stand_in(w.cx, Ok(Opened::Editor));
    w.menu_entry(2, "settings");
    w.serve();
    press(w.cx, "o");
    let file = files.borrow().last().cloned().expect("a file");
    let text = std::fs::read_to_string(&file).expect("the text");
    assert!(!text.contains("example.org") && !text.contains(&w.acct));

    let typed = "{ \"privacy.activity.typing_notices\": true /* here */ }";
    std::fs::write(&file, typed).expect("saved");
    saved(w.cx);
    assert_eq!(
        w.row(SENDS_TYPING).0,
        "false",
        "the account has not answered"
    );
    w.serve();
    settle(w.cx);
    w.serve();
    assert_eq!(w.row(SENDS_TYPING), is("true", "this-room", Some("true")));
    let said = |w: &mut Window<'_>| {
        let whose = Whose::Room(w.acct.clone(), RoomKey(2));
        w.cx.update(|_, cx| crate::text_edit::said(&whose, cx).map(|s| s.text.clone()))
    };
    let after = said(&mut w).expect("the bar");
    assert_eq!(after, "Your last save applies.");
    let text = std::fs::read_to_string(&file).expect("the file");
    assert_eq!(text, typed, "a save is not written over");

    let (key, value) = (AUTOLOAD.to_owned(), "never".to_owned());
    run(w.cx, Set { key, value });
    w.serve();
    settle(w.cx);
    let text = std::fs::read_to_string(&file).expect("the file");
    assert!(
        text.contains("/* here */") && text.contains(AUTOLOAD),
        "{text}"
    );

    // Something saved while the account takes the save before it is looked at
    // too, also when the user is done meanwhile.
    std::fs::write(&file, "{ /* third */ }").expect("saved");
    saved(w.cx);
    std::fs::write(&file, "{ /* fourth */ }").expect("saved");
    run(w.cx, FinishText);
    for _ in 0..3 {
        w.serve();
        settle(w.cx);
    }
    assert!(!file.exists());
    let rooms = |w: &mut Window<'_>| {
        w.cx.update(|_, cx| {
            let settings = &cx.global::<SettingsGlobal>().0;
            let file = settings.rooms(&w.acct).expect("the rooms");
            file.text.clone()
        })
    };
    assert!(rooms(&mut w).contains("/* fourth */"));

    // What the account cannot take is not tried again once it is given up.
    run(w.cx, OpenFile);
    w.serve();
    let file = files.borrow().last().cloned().expect("a file");
    std::fs::write(&file, "{ /* fifth */ }").expect("saved");
    saved(w.cx);
    for command in std::mem::take(&mut *w.inbox.lock().expect("the inbox")) {
        if let Command::TypeRoomSettings { done, .. } = command {
            let _gone = done.send(Err(RoomSettingsError::Refused("full".to_owned())));
        }
    }
    settle(w.cx);
    assert!(said(&mut w).expect("the bar").contains("could not be"));
    run(w.cx, DiscardText);
    settle(w.cx);
    w.serve();
    settle(w.cx);
    assert!(!file.exists());
    assert!(rooms(&mut w).contains("/* fourth */"));

    run(w.cx, OpenFile);
    w.serve();
    let file = files.borrow().last().cloned().expect("a file");
    // The settings close with a save that was not looked at yet.
    std::fs::write(&file, "{ /* last */ }").expect("saved");
    run(w.cx, crate::actions::Close);
    settle(w.cx);
    w.serve();
    settle(w.cx);
    assert!(!file.exists());
    assert!(rooms(&mut w).contains("/* last */"));
}

/// An account that paused and connected again, or took another route, has a
/// new handle, which takes what is saved from then on.
#[gpui::test]
fn a_text_goes_to_the_account_as_it_is_now(cx: &mut TestAppContext) {
    let mut w = window(cx);
    let cache = w.config.join("cache");
    w.cx.update(|_, cx| crate::text_edit::install_unwatched(&cache, cx));
    let files = stand_in(w.cx, Ok(Opened::Editor));
    w.menu_entry(2, "settings");
    w.serve();
    press(w.cx, "o");
    w.serve();
    let file = files.borrow().last().cloned().expect("a file");

    let before = std::mem::take(&mut w.inbox);
    let inbox = Arc::clone(&w.inbox);
    w.workspace.update(w.cx, |ws, _| {
        let acct = ws.accounts[0].acct;
        ws.accounts[0].handle = Arc::new(Keeping { acct, inbox });
    });
    let typed = "{ \"privacy.activity.typing_notices\": true }";
    std::fs::write(&file, typed).expect("saved");
    saved(w.cx);
    assert!(
        before.lock().expect("the inbox").is_empty(),
        "it has stopped"
    );
    w.serve();
    settle(w.cx);
    w.serve();
    assert_eq!(w.row(SENDS_TYPING), is("true", "this-room", Some("true")));
    run(w.cx, FinishText);
    settle(w.cx);
    w.serve();
    settle(w.cx);
    assert!(!file.exists());
    let _clean = std::fs::remove_dir_all(&w.config);
}
