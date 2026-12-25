// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the question about a long message (`long_message.rs`,
//! D670) and of `/paste`, with a fake account that finds every message
//! long until it is told how it goes: the answers by key and by mouse, what
//! the box writes and where, what a cancel leaves alone, and the
//! clipboard's text behind the command. When a message is long, and what
//! the file holds, is `kyubi-matrix`'s to test.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use gpui::{
    BorrowAppContext as _, ClipboardItem, Entity, Focusable as _, Modifiers, TestAppContext,
    VisualTestContext,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_core::long_message::Choice;
use kyubi_core::settings::{Facts, JoinRule, Membership, SpaceGraph};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::long_messages::{AsFile, Goes, LongMessage, Loses, SEND_AS_FILE};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target as SendTarget};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadError, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::read::Section;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, FileId, Options, Place, Settings};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};

use super::super::Workspace;
use super::{draft, type_and_send, workspace};
use crate::accounts::{composer, long_message};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::snapshot::{LongMessageSnap, ModelSnap};

/// The room of every test, as its settings name it.
const ROOM: &str = "!room:example.org";

/// A message that is long, and still fits.
const LONG: LongMessage = LongMessage {
    characters: 5000,
    lines: 120,
    message: true,
    loses: None,
};

/// What the fake account was asked.
struct Asked {
    /// What it says of a message that nobody has decided on.
    long: LongMessage,
    /// What was sent: the text, how it goes, and what it answers.
    sent: Vec<(DraftText, Option<RowKey>)>,
    /// The commands on the room's settings, which [`Home::serve`] answers.
    settings: Vec<Command>,
    /// Whether every send is confirmed first (`composer.confirm_send`).
    confirms: bool,
    /// Whether the message that is answered is one that another account's
    /// keys decrypted, so that answering it is confirmed first.
    pooled: bool,
    /// What each send came with, whether or not it went: the account it was
    /// confirmed for, and whether answering was confirmed.
    came: Vec<(Option<AcctId>, bool)>,
}

struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

/// What the account was asked. Its panic is the test's.
fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl Asked {
    /// Asks in the actor's order: about answering, about the length, and
    /// about the account.
    fn send(
        &mut self,
        send_as: SendAs,
        answering: bool,
        body: DraftText,
        row: Option<RowKey>,
    ) -> Result<(), SendError> {
        self.came.push((send_as.confirmed_for, answering));
        if self.pooled && !answering {
            return Err(SendError::NeedsConfirmation);
        }
        if body.goes == Goes::Setting {
            return Err(SendError::Long(self.long));
        }
        if self.confirms && send_as.confirmed_for.is_none() {
            return Err(SendError::ConfirmSend);
        }
        self.sent.push((body, row));
        Ok(())
    }
}

impl AccountHandle for Account {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match command {
            Command::SendText {
                send_as,
                body,
                done,
                ..
            } => {
                let _answered = done.send(asked.send(send_as, false, body, None));
            }
            Command::SendReply {
                send_as,
                body,
                row,
                confirmed,
                done,
                ..
            } => {
                let _answered = done.send(asked.send(send_as, confirmed, body, Some(row)));
            }
            Command::Threads(ThreadCommand::Send {
                send_as,
                body,
                confirmed,
                done,
                ..
            }) => {
                let answer = asked.send(send_as, confirmed, body, None);
                let _answered = done.send(answer.map_err(|refused| match refused {
                    SendError::NeedsConfirmation => ThreadError::NeedsConfirmation,
                    refused => ThreadError::SendAs(refused),
                }));
            }
            Command::ReportRoomSettings { .. } | Command::ChangeRoomSettings { .. } => {
                asked.settings.push(command);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window on an account in room 1, whose timeline has the keys.
struct Home<'a> {
    workspace: Entity<Workspace>,
    asked: Arc<Mutex<Asked>>,
    acct: AcctId,
    config: PathBuf,
    panel: PanelId,
    cx: &'a mut VisualTestContext,
}

impl Drop for Home<'_> {
    fn drop(&mut self) {
        let _gone = std::fs::remove_dir_all(&self.config);
    }
}

impl<'a> Home<'a> {
    /// The account finds messages `long`; its own settings file holds
    /// `file`, if anything.
    fn new(cx: &'a mut TestAppContext, long: LongMessage, file: Option<&str>) -> Self {
        let name = std::thread::current().name().map(str::to_owned);
        let name = name.unwrap_or_default().replace(':', "-");
        let config = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&config);
        let acct = AcctId::new_random();
        let own = config.join("accounts").join(acct.to_string());
        std::fs::create_dir_all(&own).expect("the config directory");
        if let Some(file) = file {
            std::fs::write(own.join("settings.jsonc"), file).expect("the account's file");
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
        .expect("the settings load");
        let info = AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        };
        settings.set_account(&acct.to_string(), info);
        let mut settings = settings.with_memory_accounts();
        settings
            .set_rooms(&acct.to_string(), RoomsText::Missing)
            .expect("taken");
        cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
        let asked = Arc::new(Mutex::new(Asked {
            long,
            sent: Vec::new(),
            settings: Vec::new(),
            confirms: false,
            pooled: false,
            came: Vec::new(),
        }));
        let handle = Account {
            acct,
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel());
        Self {
            workspace,
            asked,
            acct,
            config,
            panel,
            cx,
        }
    }

    /// Goes to a thread of the room, in a panel of its own.
    fn thread(&mut self) {
        let from = self.panel;
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
        });
        self.cx.run_until_parked();
        let workspace = &self.workspace;
        self.panel = self
            .cx
            .update(|_, cx| workspace.read(cx).layout.focused_panel());
        assert_ne!(self.panel, from);
    }

    fn in_thread(&mut self) -> bool {
        self.workspace
            .read_with(self.cx, |ws, _| ws.thread_composer(self.panel).is_some())
    }

    /// Types `text` and sends it, up to the question.
    fn send(&mut self, text: &str) {
        let thread = self.in_thread();
        type_and_send(&self.workspace, self.cx, self.panel, thread, text);
        self.serve();
    }

    /// Answers what the account was asked about the room's settings, as the
    /// actor and the store do.
    fn serve(&mut self) {
        let commands = std::mem::take(&mut lock(&self.asked).settings);
        for command in commands {
            self.answer(command);
            self.cx.run_until_parked();
        }
    }

    fn answer(&mut self, command: Command) {
        let acct = self.acct.to_string();
        self.cx.update(|_, cx| match command {
            Command::ReportRoomSettings { room, done } => {
                let facts = Facts {
                    direct: false,
                    encrypted: true,
                    join_rule: JoinRule::Invite,
                    membership: Membership::Join,
                    low_priority: false,
                    favourite: false,
                    thread: false,
                };
                let graph = &SpaceGraph { rooms: Vec::new() };
                let place = Place::Room {
                    id: ROOM,
                    facts,
                    graph,
                };
                let settings = &cx.global::<SettingsGlobal>().0;
                let report = settings.report_room(&acct, place).expect("a report");
                cx.default_global::<RoomReports>().put(&acct, room, report);
                let _gone = done.send(Ok(()));
            }
            Command::ChangeRoomSettings { changes, done, .. } => {
                for change in changes {
                    let op = change.value.map_or(EditOp::Remove, EditOp::Set);
                    set_room(cx, &acct, &change.key, op);
                }
                let _gone = done.send(Ok(()));
            }
            _ => {}
        });
    }

    /// Writes the setting for the room alone.
    fn room_has(&mut self, value: &str) {
        let acct = self.acct.to_string();
        let op = EditOp::Set(Value::from(value));
        self.cx
            .update(|_, cx| set_room(cx, &acct, SEND_AS_FILE, op));
    }

    /// The question of the panel.
    fn question(&mut self) -> Option<LongMessageSnap> {
        let (workspace, panel) = (&self.workspace, self.panel);
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(
                    ModelSnap::Timeline {
                        long_message,
                        send_as,
                        ..
                    }
                    | ModelSnap::Thread {
                        long_message,
                        send_as,
                        ..
                    },
                ) => {
                    assert!(long_message.is_none() || send_as.is_none(), "one question");
                    long_message
                }
                _ => panic!("no messages in this panel"),
            })
    }

    /// Whose settings can remember the answer, and whether they will.
    fn remembers(&mut self) -> (Option<&'static str>, bool) {
        let asked = self.question().expect("it asks");
        (asked.remember_in, asked.remember)
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
        self.serve();
    }

    /// Presses `part` of the question.
    fn click(&mut self, part: &str) {
        let at = self.bounds(part).expect("it is drawn").center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
        self.serve();
    }

    fn bounds(&mut self, part: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        let view = if self.in_thread() {
            "thread"
        } else {
            "timeline"
        };
        let id = format!(
            "kyubi.panel.{view}.{}.send_confirm.{part}",
            self.panel.raw()
        );
        self.cx.debug_bounds(id.leak())
    }

    /// How each message went.
    fn sent(&self) -> Vec<(String, Goes)> {
        let sent = &lock(&self.asked).sent;
        let each = sent.iter();
        each.map(|(body, _)| (body.text.clone(), body.goes.clone()))
            .collect()
    }

    /// Whether the panel's composer has the keys.
    fn writing(&mut self) -> bool {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(self.panel).expect("messages");
            let composer = ws.composer_at(at).expect("a composer");
            composer.read(cx).focus_handle(cx).is_focused(window)
        })
    }

    fn draft(&mut self) -> String {
        let thread = self.in_thread();
        draft(&self.workspace, self.cx, self.panel, thread)
    }

    fn status(&mut self) -> String {
        let said = |ws: &Workspace| ws.status.as_deref().map(str::to_owned);
        self.workspace
            .read_with(self.cx, |ws, _| said(ws))
            .unwrap_or_default()
    }

    /// Whose own settings hold the setting, and what they say.
    fn written(&mut self) -> Vec<(&'static str, Value)> {
        let files = [
            ("application", FileId::Application),
            ("profile", FileId::Profile("default".to_owned())),
            ("account", FileId::Account(self.acct.to_string())),
        ];
        self.cx.update(|_, cx| {
            let settings = &cx.global::<SettingsGlobal>().0;
            let value = |file: &FileId| {
                let sections = &settings.file(file)?.read.sections;
                sections.get(&Section::top())?.get(SEND_AS_FILE).cloned()
            };
            let each = files.iter();
            each.filter_map(|(name, file)| Some((*name, value(file)?)))
                .collect()
        })
    }

    /// What the room itself has.
    fn of_the_room(&mut self) -> Option<Value> {
        let acct = self.acct.to_string();
        let report = |done| Command::ReportRoomSettings {
            room: RoomKey(1),
            done,
        };
        self.answer(report(tokio::sync::oneshot::channel().0));
        self.cx.update(|_, cx| {
            let report = cx.global::<RoomReports>().get(&acct, RoomKey(1));
            let report = report.expect("a report");
            report.settings.get(SEND_AS_FILE)?.own.clone()
        })
    }
}

fn set_room(cx: &mut gpui::App, acct: &str, key: &str, op: EditOp) {
    let edit = Edit {
        target: Target::Room {
            account: acct.to_owned(),
            room: ROOM.to_owned(),
        },
        condition: None,
        key: key.to_owned(),
        op,
    };
    cx.update_global::<SettingsGlobal, _>(|settings, _| {
        let text = settings.0.edit_rooms(acct, &[edit]).expect("allowed");
        settings.0.set_rooms(acct, RoomsText::Text(text))
    })
    .expect("taken");
}

fn file() -> Goes {
    Goes::File(Box::default())
}

/// An account's settings file that sets `value`.
fn own(value: &str) -> String {
    json!({ (SEND_AS_FILE): value }).to_string()
}

/// A long message waits behind the question with its text still in the
/// composer. `enter` sends it as a file, and nothing is written, since the
/// box was not ticked.
#[gpui::test]
fn a_long_message_asks_and_goes_as_a_file(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.send("a long story");
    let asked = home.question().expect("it asks");
    assert_eq!(
        asked.text,
        "This message is long: 5000 characters in 120 lines. Send it as a file?"
    );
    assert!(!asked.text.contains("story"));
    assert_eq!(
        (asked.note, asked.message, asked.remember_in, asked.remember),
        (None, true, Some("profile"), false)
    );
    assert_eq!(home.draft(), "a long story");
    assert_eq!(home.sent(), []);
    home.keys("enter");
    assert_eq!(home.question(), None);
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
    assert_eq!(home.draft(), "", "it is queued");
    assert!(home.writing(), "the next message");
    assert_eq!(home.written(), []);
}

/// "Yes" with the box ticked writes `automatic` to the profile, which is
/// where nothing has set anything yet.
#[gpui::test]
fn a_remembered_yes_is_automatic_for_the_profile(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.send("a long story");
    home.keys("alt-r");
    assert_eq!(home.remembers(), (Some("profile"), true));
    home.keys("alt-r");
    assert_eq!(home.remembers(), (Some("profile"), false), "taken away");
    home.keys("alt-r enter");
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
    assert_eq!(home.written(), [("profile", json!("automatic"))]);
    assert_eq!(
        home.status(),
        "Long messages now go as files, by the settings of this profile"
    );
}

/// "No" with the box ticked writes `off`, to the account where its own
/// settings are what asked. By the mouse alone, and the message goes out as
/// one.
#[gpui::test]
fn a_remembered_no_is_off_where_the_setting_was(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, Some(&own("ask")));
    home.send("a long story");
    assert_eq!(home.remembers(), (Some("account"), false));
    home.click("remember");
    assert_eq!(home.remembers(), (Some("account"), true));
    home.click("message");
    assert_eq!(home.question(), None);
    assert_eq!(home.sent(), [("a long story".to_owned(), Goes::Message)]);
    assert_eq!(home.draft(), "");
    assert_eq!(home.written(), [("account", json!("off"))]);
    assert_eq!(
        home.status(),
        "Long messages are no longer sent as files, by the settings of this account"
    );
}

/// Where the room's own settings ask, the answer is remembered for that
/// room alone, and no file names it.
#[gpui::test]
fn an_answer_is_remembered_for_the_room_that_asked(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.room_has("ask");
    home.send("a long story");
    assert_eq!(home.remembers(), (Some("room"), false));
    home.keys("alt-r alt-m");
    assert_eq!(home.sent(), [("a long story".to_owned(), Goes::Message)]);
    assert_eq!(home.of_the_room(), Some(json!("off")));
    assert_eq!(home.written(), []);
    assert_eq!(
        home.status(),
        "Long messages are no longer sent as files, by the settings of this room"
    );
}

/// `escape` and the button go back to the text. Nothing is sent, and
/// nothing is remembered, whatever the box says.
#[gpui::test]
fn a_cancelled_question_remembers_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    for by_mouse in [false, true] {
        home.send("a long story");
        home.keys("alt-r");
        assert_eq!(home.remembers(), (Some("profile"), true));
        if by_mouse {
            home.click("cancel");
        } else {
            home.keys("escape");
        }
        assert_eq!(home.question(), None);
        assert_eq!(home.sent(), []);
        assert_eq!(home.draft(), "a long story");
        assert_eq!(home.written(), []);
        assert!(home.writing(), "back in the text");
    }
    home.send("a long story");
    assert_eq!(home.remembers(), (Some("profile"), false), "a new question");
}

/// What does not fit into one message has no answer that sends it as one:
/// not on the screen, by its key or by its name. A file is still an answer
/// to remember.
#[gpui::test]
fn past_the_limit_only_a_file_goes(cx: &mut TestAppContext) {
    let past = LongMessage {
        characters: 70_000,
        lines: 1,
        message: false,
        ..LONG
    };
    let mut home = Home::new(cx, past, None);
    home.send("a long story");
    let asked = home.question().expect("it asks");
    assert_eq!(
        asked.text,
        "This text is too long for one message: 70000 characters. Send it as a file?"
    );
    assert!(home.bounds("file").is_some() && home.bounds("message").is_none());
    home.keys("alt-m");
    home.cx.dispatch_action(long_message::SendAsMessage);
    home.cx.run_until_parked();
    assert!(home.question().is_some(), "it still asks");
    assert_eq!(home.sent(), []);
    home.keys("alt-r enter");
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
    assert_eq!(home.written(), [("profile", json!("automatic"))]);
}

/// A message that a file would change says what is lost, and has no box: it
/// asks under `automatic` too, so its answer is no rule for the others.
#[gpui::test]
fn a_message_that_a_file_would_change_says_so(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    for loses in [Loses::Hidden, Loses::Emote, Loses::Notice] {
        lock(&home.asked).long.loses = Some(loses);
        home.send("a long story");
        let asked = home.question().expect("it asks");
        assert!(asked.note.is_some());
        assert_eq!(asked.remember_in, None);
        assert!(home.bounds("remember").is_none());
        home.keys("alt-r");
        assert_eq!(home.remembers(), (None, false));
        home.keys("enter");
        assert_eq!(home.written(), []);
    }
    assert_eq!(home.sent().len(), 3);
}

/// The line that says how a command is written makes room for the question,
/// whose answers it would cover, and is back after it.
#[gpui::test]
fn a_question_is_not_covered_by_the_commands_line(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    let line: &'static str = format!("command-hint-{}", home.panel.raw()).leak();
    home.send("/me tells a long story");
    assert!(home.question().is_some());
    assert_eq!(home.cx.debug_bounds(line), None);
    home.keys("escape");
    assert!(home.cx.debug_bounds(line).is_some());
}

/// A reply keeps what it answers through the question, and a cancelled one
/// still answers it.
#[gpui::test]
fn a_reply_stays_one_through_the_question(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    let target = SendTarget {
        acct: home.acct,
        room: RoomKey(1),
    };
    let panel = home.panel.raw();
    home.workspace.update(home.cx, |ws, _| {
        let ui = ws.timeline_ui.entry(panel).or_default();
        ui.reply_to = Some((RowKey(5), false, target));
    });
    home.send("a long story");
    home.keys("escape");
    let answers = home.workspace.read_with(home.cx, |ws, _| {
        let ui = ws.timeline_ui.get(&panel);
        ui.and_then(|ui| ui.reply_to).map(|(row, ..)| row)
    });
    assert_eq!(answers, Some(RowKey(5)));
    home.send("a long story");
    home.keys("enter");
    let sent = lock(&home.asked).sent.pop().expect("it is sent");
    assert_eq!((sent.0.goes, sent.1), (file(), Some(RowKey(5))));
}

/// A thread's panel asks in the same way, by key and by mouse.
#[gpui::test]
fn a_thread_asks_too(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.thread();
    home.send("a long story");
    assert_eq!(home.remembers(), (Some("profile"), false));
    assert!(!home.writing(), "the keys answer the question");
    home.keys("alt-r escape");
    assert_eq!(home.question(), None);
    assert!(home.writing());
    assert_eq!((home.sent(), home.written()), (vec![], vec![]));
    assert_eq!(home.draft(), "a long story");

    home.send("a long story");
    home.keys("alt-m");
    assert_eq!(home.sent(), [("a long story".to_owned(), Goes::Message)]);
    assert_eq!(home.draft(), "");

    home.send("another");
    home.click("remember");
    home.click("file");
    assert_eq!(home.sent()[1], ("another".to_owned(), file()));
    assert_eq!(home.written(), [("profile", json!("automatic"))]);
}

/// Where a block for threads sets it, what the box would write would not
/// hold in the thread, so there is no box.
#[gpui::test]
fn a_block_for_threads_takes_the_box_away(cx: &mut TestAppContext) {
    let block = json!({ "[thread]": { (SEND_AS_FILE): "ask" } }).to_string();
    let mut home = Home::new(cx, LONG, Some(&block));
    home.send("a long story");
    assert_eq!(home.remembers(), (Some("profile"), false), "in the room");
    home.keys("escape");
    home.thread();
    home.send("a long story");
    assert_eq!(home.remembers(), (None, false));
    home.keys("enter");
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
}

/// `/paste` sends what stands behind it as a file without a question, with
/// the type and the caption it was given; a type that is none is refused
/// and stays in the composer.
#[gpui::test]
fn a_paste_command_sends_a_file(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.send("/paste --as txt -c 'The log' one line");
    let goes = Goes::File(Box::new(AsFile {
        extension: Some("txt".to_owned()),
        caption: Some("The log".to_owned()),
    }));
    assert_eq!(home.sent(), [("one line".to_owned(), goes)]);
    assert_eq!(home.question(), None);
    assert_eq!(home.draft(), "");

    home.send("/paste --as ../x one line");
    assert_eq!(home.sent().len(), 1);
    assert!(
        home.status().starts_with("Refused: /paste: --as takes"),
        "{}",
        home.status()
    );
    assert_eq!(home.draft(), "/paste --as ../x one line");
}

/// With nothing behind it, `/paste` puts the clipboard's text there, to be
/// seen before it is sent; one that starts with a dash is no flag. Without
/// any it says so. In a thread too.
#[gpui::test]
fn a_paste_command_takes_the_clipboard(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    for thread in [false, true] {
        if thread {
            home.thread();
        }
        let before = home.sent().len();
        home.cx
            .write_to_clipboard(ClipboardItem::new_string(" \n".to_owned()));
        home.send("/paste --as txt");
        assert!(
            home.status().contains("none on the clipboard"),
            "{}",
            home.status()
        );
        assert_eq!(home.draft(), "/paste --as txt");

        let log = "    first\n  second".to_owned();
        home.cx.write_to_clipboard(ClipboardItem::new_string(log));
        home.send("/paste --as txt");
        assert_eq!(home.draft(), "/paste --as txt\n    first\n  second");
        assert_eq!(home.sent().len(), before, "it is shown first");
        home.keys("enter");
        assert_eq!(home.sent()[before].0, "    first\n  second");
        assert_eq!(home.status(), "", "it is no longer in the field");
        assert_eq!(home.draft(), "");

        let flags = "--as rs".to_owned();
        home.cx.write_to_clipboard(ClipboardItem::new_string(flags));
        home.send("/paste");
        home.keys("enter");
        assert_eq!(home.sent()[before + 1], ("--as rs".to_owned(), file()));
    }
}

/// The answer to the question is not the confirmation that
/// `composer.confirm_send` asks for: that question follows, and what goes out
/// after it still goes as the first answer said.
#[gpui::test]
fn the_account_is_confirmed_after_the_length(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    let acct = home.acct;
    lock(&home.asked).confirms = true;
    home.send("a long story");
    home.keys("enter");
    assert_eq!(home.question(), None);
    assert_eq!(home.sent(), [], "the account is not confirmed");
    assert_eq!(home.draft(), "a long story");
    home.keys("enter");
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
    assert_eq!(home.draft(), "");
    let came = std::mem::take(&mut lock(&home.asked).came);
    assert_eq!(came, [(None, false), (None, false), (Some(acct), false)]);

    home.send("another");
    home.keys("alt-m escape");
    assert_eq!(home.sent().len(), 1, "a no to the account sends nothing");
    assert_eq!(home.draft(), "another");
}

/// A thread whose first message another account's keys decrypted asks about
/// that, about the length and about the account, and each answer is kept
/// for the next.
#[gpui::test]
fn a_reply_keeps_every_answer(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    let acct = home.acct;
    home.thread();
    {
        let mut asked = lock(&home.asked);
        (asked.confirms, asked.pooled) = (true, true);
    }
    home.send("a long story");
    assert_eq!(home.question(), None, "whether to answer comes first");
    home.keys("enter");
    assert!(home.question().is_some());
    home.keys("enter");
    assert_eq!(home.question(), None);
    assert_eq!(home.sent(), []);
    home.keys("enter");
    assert_eq!(home.sent(), [("a long story".to_owned(), file())]);
    assert_eq!(home.draft(), "");
    assert_eq!(
        lock(&home.asked).came,
        [
            (None, false),
            (None, true),
            (None, true),
            (Some(acct), true)
        ]
    );
}

/// The same draft in a second panel of the room is not sent while the first
/// asks about it: answered in both, it would go out twice.
#[gpui::test]
fn one_panel_asks_about_a_draft(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    home.send("a long story");
    let first = home.panel;
    // The new tab's first entry is the room.
    home.cx.dispatch_action(crate::actions::SplitRight);
    home.cx.run_until_parked();
    home.keys("enter");
    let workspace = &home.workspace;
    home.panel = home
        .cx
        .update(|_, cx| workspace.read(cx).layout.focused_panel());
    assert_ne!(home.panel, first);
    assert_eq!(home.draft(), "a long story");
    home.send("a long story");
    assert_eq!(home.question(), None);
    assert!(home.status().contains("already asks"), "{}", home.status());
    assert_eq!(lock(&home.asked).came.len(), 1);
}

/// The settings of an account that is being removed are not written again
/// for an answer that would be remembered in them.
#[gpui::test]
fn a_removed_account_remembers_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, Some(&own("ask")));
    home.send("a long story");
    home.keys("alt-r");
    assert_eq!(home.remembers(), (Some("account"), true));
    home.workspace.update_in(home.cx, |ws, window, cx| {
        ws.accounts[0].removed = true;
        ws.long_answer(Choice::File, window, cx);
    });
    home.cx.run_until_parked();
    assert_eq!(home.written(), [("account", json!("ask"))]);
}

/// `/paste` run by its action, as a key or `kyubi-ctl` does, writes over no
/// draft and into no edit. In an empty composer it does what it does when it
/// is typed.
#[gpui::test]
fn a_paste_command_writes_over_nothing(cx: &mut TestAppContext) {
    let mut home = Home::new(cx, LONG, None);
    let log = "first\nsecond".to_owned();
    home.cx.write_to_clipboard(ClipboardItem::new_string(log));
    let run = |home: &mut Home<'_>, held: &str| {
        let panel = home.panel;
        home.workspace.update_in(home.cx, |ws, window, cx| {
            let composer = ws.composers[&panel.raw()].clone();
            composer.update(cx, |state, cx| state.set_value(held, window, cx));
        });
        home.cx.dispatch_action(composer::RunCommand {
            line: "/paste --as txt".to_owned(),
        });
        home.cx.run_until_parked();
    };
    run(&mut home, "half a thought");
    assert_eq!(home.draft(), "half a thought");
    assert!(home.status().contains("holds a draft"), "{}", home.status());

    run(&mut home, "");
    assert_eq!(home.draft(), "/paste --as txt\nfirst\nsecond");
    assert_eq!(home.sent(), []);
    home.keys("enter");
    assert_eq!(home.sent()[0].0, "first\nsecond");
}
