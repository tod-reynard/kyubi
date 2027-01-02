// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the commands of bots (`bot_commands.rs`, `to_bot.rs`,
//! D920), typed into a composer as a person does, with a fake account whose
//! room has four bots: what the menu offers and writes, what the line over
//! the composer says, what the bot is sent and in which thread, and what
//! keeps the draft.

use std::sync::{Arc, Mutex, MutexGuard};

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::host::Broadcast;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::bots::{
    Argument, BotCommand, Kind, Listing, Named, Parameter, RoomCommands, Schema,
};
use kyubi_matrix::account::members::{Candidate, MembersCommand, Mentionable};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{RoomKey, UserKey};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::super::drafts::ReplyTo;
use super::super::read_only::REFUSED;
use super::super::{CommandSnap, Workspace};
use super::rich::draw;
use super::{draft, feed, message_row, thread_waiting, waiting, workspace};
use crate::accounts::{Reader, composer};
use crate::snapshot::ModelSnap;

const ROOM: RoomKey = RoomKey(1);
pub(super) const GATE: UserKey = UserKey(11);

/// A command as the account got it.
#[derive(Clone, Debug, PartialEq)]
struct Got {
    bot: UserKey,
    name: String,
    arguments: Vec<(String, Argument)>,
    body: String,
    thread: Option<ThreadKey>,
    hidden: bool,
    send_confirmed: bool,
    root_confirmed: bool,
}

/// What the fake account was asked, and what it answers.
#[derive(Default)]
struct Asked {
    /// How often it was asked for the bots' commands.
    loads: usize,
    sent: Vec<Got>,
    /// What was sent as a message.
    messages: usize,
    /// What the next commands are answered with; then they are queued.
    refusals: Vec<SendError>,
}

struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl AccountHandle for Account {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match command {
            Command::LoadBotCommands { room } => {
                assert_eq!(room, ROOM);
                asked.loads += 1;
            }
            Command::Members(MembersCommand::Mentionable { done, .. }) => {
                let _answered = done.send(Some(Mentionable {
                    people: vec![Candidate {
                        user: UserKey(1),
                        display_name: Some("Carol".to_owned()),
                        user_id: "@carol:example.org".to_owned(),
                        face: Face::default(),
                    }],
                    everyone: true,
                    banned: Vec::new(),
                    whole: true,
                }));
            }
            Command::SendText { done, .. } => {
                asked.messages += 1;
                let _answered = done.send(Ok(()));
            }
            Command::SendToBot(send) => {
                let target = Target {
                    acct: self.acct,
                    room: ROOM,
                };
                assert_eq!((send.send_as.acct, send.target), (self.acct, target));
                asked.sent.push(Got {
                    bot: send.bot,
                    name: send.name.to_string(),
                    arguments: send
                        .arguments
                        .into_iter()
                        .map(|(key, value)| (key.to_string(), value))
                        .collect(),
                    body: send.body,
                    thread: send.thread,
                    hidden: send.hidden,
                    send_confirmed: send.send_as.confirmed_for == Some(self.acct),
                    root_confirmed: send.confirmed,
                });
                let refusal = (!asked.refusals.is_empty()).then(|| asked.refusals.remove(0));
                let _answered = send.done.send(refusal.map_or(Ok(()), Err));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn parameter(key: &str, optional: bool, schema: Schema) -> Parameter {
    Parameter {
        key: key.into(),
        typed: key.replace('_', "-").into(),
        description: Some(format!("the {key} of it").into()),
        optional,
        schema,
        default: None,
    }
}

fn command(bot: (UserKey, &str, &str), name: &str, parameters: Vec<Parameter>) -> BotCommand {
    BotCommand {
        bot: bot.0,
        bot_id: bot.1.into(),
        bot_name: bot.2.into(),
        name: name.into(),
        typed: name.replace(' ', "-").into(),
        description: Some(format!("does {name}").into()),
        parameters: parameters.into(),
        hidden: name == "wipe",
    }
}

fn literal(word: &str, label: &str) -> Kind {
    Kind::Literal {
        value: Argument::Text(word.into()),
        label: label.into(),
    }
}

/// Four bots, two of them with one localpart, and all but one with `/help`.
pub(super) fn commands() -> Vec<BotCommand> {
    let gate = (GATE, "@gate:example.org", "Gatekeeper");
    let one = (UserKey(12), "@helper:one.example", "Helper");
    let two = (UserKey(13), "@helper:two.example", "@helper:two.example");
    let paint = (UserKey(14), "@paint:example.org", "Painter");
    let colors = [
        literal("red", "Red, as a fox"),
        literal("sea green", "sea green"),
    ];
    vec![
        command(
            gate,
            "ban",
            vec![parameter("who", false, Schema::One(Kind::User))],
        ),
        command(gate, "help", vec![]),
        command(gate, "wipe", vec![]),
        command(one, "help", vec![]),
        command(two, "help", vec![]),
        command(
            paint,
            "paint it",
            vec![
                parameter("max_days", true, Schema::One(Kind::Integer)),
                parameter("quiet", true, Schema::One(Kind::Boolean)),
                parameter("color", false, Schema::AnyOf(Arc::new(colors))),
                parameter("what", false, Schema::One(Kind::Text)),
            ],
        ),
    ]
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
}

impl<'a> Window<'a> {
    /// A window on the room, where the switch is on and nothing is known of
    /// the bots.
    fn new(cx: &'a mut TestAppContext) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let handle = Account {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        // A room's settings are read once modules are there (GT-17).
        cx.update(|cx| crate::features::install(Modules::collect(), cx));
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        let mut window = Self {
            workspace,
            cx,
            asked,
        };
        window.workspace.update_in(window.cx, |ws, window, cx| {
            ws.open_room(0, ROOM, OpenKind::Target, window, cx);
        });
        window.cx.run_until_parked();
        window.switch(true);
        window.write();
        window
    }

    /// The same with the bots' commands.
    fn with_bots(cx: &'a mut TestAppContext) -> Self {
        let mut window = Self::new(cx);
        window.come(commands(), Listing::Whole);
        window
    }

    fn switch(&mut self, active: bool) {
        let resolution = Resolution {
            active,
            tier: ServerTier::Unstable,
            reason: if active {
                GateReason::Active(ServerTier::Unstable)
            } else {
                GateReason::Flag
            },
        };
        self.workspace.update(self.cx, |ws, cx| {
            let module = (ModuleId::new("bots"), resolution);
            ws.features.set_room_resolutions(0, ROOM, vec![module]);
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    fn event(&mut self, event: AccountEvent) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn come(&mut self, commands: Vec<BotCommand>, listing: Listing) {
        self.event(AccountEvent::BotCommands {
            room: ROOM,
            commands: Arc::new(RoomCommands::from(commands)),
            listing,
        });
    }

    fn asked(&self) -> MutexGuard<'_, Asked> {
        lock(&self.asked)
    }

    fn focused(&mut self) -> PanelId {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).layout.focused_panel())
    }

    fn write(&mut self) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Types `text` as a person does, a letter at a time.
    fn typed(&mut self, text: &str) {
        for letter in text.chars() {
            self.cx.simulate_input(&letter.to_string());
            self.cx.run_until_parked();
        }
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// Sends what is typed, whatever the menu offers.
    fn send(&mut self) {
        if !self.menu().is_empty() {
            self.keys("escape");
        }
        self.keys("enter");
    }

    /// Runs `line` as the automation and a dialog do.
    fn run(&mut self, line: &str) {
        self.cx.dispatch_action(composer::RunCommand {
            line: line.to_owned(),
        });
        self.cx.run_until_parked();
    }

    /// Empties the composer.
    fn clear(&mut self) {
        self.write();
        self.keys("secondary-a backspace");
        assert_eq!(self.text(), "");
    }

    fn text(&mut self) -> String {
        let panel = self.focused();
        draft(&self.workspace, self.cx, panel, false)
    }

    /// The status line, or else the notice.
    fn said(&mut self) -> Option<String> {
        self.cx.update(|_, cx| {
            let ws = self.workspace.read(cx);
            let status = ws.status.as_deref().map(str::to_owned);
            status.or_else(|| ws.notice.as_ref().map(ToString::to_string))
        })
    }

    fn snaps(&mut self) -> (Vec<String>, Option<CommandSnap>) {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(
                    ModelSnap::Timeline {
                        completion,
                        command,
                        ..
                    }
                    | ModelSnap::Thread {
                        completion,
                        command,
                        ..
                    },
                ) => (
                    completion.map_or_default(|menu| menu.entries),
                    command.map(|c| *c),
                ),
                _ => (Vec::new(), None),
            })
    }

    fn menu(&mut self) -> Vec<String> {
        self.snaps().0
    }

    /// The bots' entries of the menu.
    fn of_bots(&mut self) -> Vec<String> {
        let menu = self.menu().into_iter();
        menu.filter(|entry| entry.contains("from the bot") || entry.contains("from a bot"))
            .collect()
    }

    /// The usage line, the piece at the caret, what it is for and what is
    /// wrong; empty where there is none.
    fn hint(&mut self) -> [String; 4] {
        let hint = self.snaps().1.expect("a command");
        assert!(hint.bot.is_some(), "it is a bot's");
        [Some(hint.usage), hint.here, hint.about, hint.problem].map(Option::unwrap_or_default)
    }

    /// Opens the thread 7 of the room and writes there.
    fn thread(&mut self) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let from = ws.layout.focused_panel();
            ws.open_thread(from, 0, ROOM, ThreadKey(7), window, cx);
        });
        self.cx.run_until_parked();
        self.write();
    }
}

fn got(name: &str, arguments: &[(&str, Argument)], body: &str) -> Got {
    Got {
        bot: GATE,
        name: name.to_owned(),
        arguments: arguments
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
        body: body.to_owned(),
        thread: None,
        hidden: false,
        send_confirmed: false,
        root_confirmed: false,
    }
}

/// The menu asks for the bots' commands with the slash and lists them below
/// Kyubi's, each with whose it is and without a user ID. What it writes tells
/// a command apart from Kyubi's and from another bot's as shortly as can be.
#[gpui::test]
fn the_menu_lists_the_commands_of_bots(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    assert_eq!(w.asked().loads, 0, "nobody typed a slash");
    w.typed("/");
    assert!(w.asked().loads >= 1);
    assert_eq!(w.of_bots(), [""; 0]);
    w.come(commands(), Listing::Whole);
    let menu = w.menu();
    let bots = w.of_bots();
    assert_eq!(
        bots,
        [
            "/ban, does ban, from the bot Gatekeeper",
            "/help, does help, from the bot Gatekeeper",
            "/wipe, does wipe, from the bot Gatekeeper",
            "/help, does help, from the bot Helper",
            "/help, does help, from a bot without a name",
            "/paint-it, does paint it, from the bot Painter",
        ]
    );
    assert!(menu.ends_with(&bots), "Kyubi's come first");
    assert!(menu.iter().all(|entry| !entry.contains("example")));

    // Each is written as it has to be.
    let mut wrote = Vec::new();
    for name in ["wip", "pain", "bann", "hel"] {
        w.clear();
        w.typed(&format!("/{name}"));
        wrote.push(w.of_bots().len());
    }
    assert_eq!(wrote, [1, 1, 0, 3]);
    let mut write = |typed: &str, down: usize| {
        w.clear();
        w.typed(typed);
        for _ in 0..down {
            w.keys("down");
        }
        w.keys("tab");
        w.text()
    };
    assert_eq!(write("/wip", 0), "/wipe ");
    let own = write("/ba", 0);
    assert_eq!(own, "/ban ", "Kyubi's keeps its name");
    let handles: Vec<String> = (0..3).map(|n| write("/hel", n)).collect();
    assert_eq!(
        handles,
        [
            "/help@gate ",
            "/help@helper:one.example ",
            "/help@helper:two.example ",
        ]
    );
    // Behind the `@` the bot is looked for.
    assert_eq!(write("/ban@ga", 0), "/ban@gate ");
    assert_eq!(write("/help@helper:tw", 0), "/help@helper:two.example ");
}

/// An entry is taken with the mouse as with the keys.
#[gpui::test]
fn a_click_takes_a_command(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("/pain");
    draw(w.cx);
    let panel = w.focused().raw();
    let name: &'static str = Box::leak(format!("completion-{panel}-0").into_boxed_str());
    let at = w.cx.debug_bounds(name).expect("an entry").center();
    w.cx.simulate_click(at, Modifiers::none());
    w.cx.run_until_parked();
    assert_eq!(w.text(), "/paint-it ");
}

/// A name of Kyubi's is Kyubi's, whatever a bot calls its command; the bot's
/// is reached with the bot behind it, and gets its values by their kinds.
#[gpui::test]
fn a_bots_ban_is_not_kyubis(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("/ban ");
    let own = w.snaps().1.expect("a command");
    assert_eq!(own.bot, None);
    w.clear();
    w.typed("/ban@gate ");
    let who = ["/ban <who>", "<who>", "who: the who of it", ""];
    assert_eq!(w.hint(), who);
    w.typed("@ca");
    assert_eq!(w.menu(), ["Carol"]);
    w.keys("enter");
    w.keys("enter");
    let carol = ("who", Argument::User(Named::Key(UserKey(1))));
    let mut first = got("ban", &[carol], "");
    first.body.clone_from(&w.asked().sent[0].body);
    assert!(first.body.starts_with("/ban@gate "), "as it was typed");
    assert_eq!(w.asked().sent, [first]);
    assert_eq!((w.text().as_str(), w.asked().messages), ("", 0));

    // By the whole ID the same bot is meant.
    w.typed("/ban@gate:example.org @bob:example.org");
    w.keys("enter");
    let bob = Argument::User(Named::Typed("@bob:example.org".into()));
    assert_eq!(
        w.asked().sent[1],
        got(
            "ban",
            &[("who", bob)],
            "/ban@gate:example.org @bob:example.org"
        )
    );
}

/// The line over the composer follows the caret through flags and values,
/// and the menu offers what may stand there.
#[gpui::test]
fn the_line_and_the_menu_follow_the_parameters(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    let usage = "/paint-it [--max-days <number>] [--quiet] <color> <what>";
    w.typed("/paint-it --m");
    assert_eq!(w.menu(), ["--max-days, the max_days of it"]);
    w.keys("tab");
    let days = "[--max-days <number>]";
    let about = "max-days: the max_days of it";
    assert_eq!(w.hint(), [usage, days, about, ""]);
    w.typed("many red fox");
    let wrong = "--max-days is a whole number";
    assert_eq!(w.hint()[3], wrong);
    w.keys("secondary-a backspace");
    w.typed("/paint-it --max-days 3 r");
    assert_eq!(w.menu(), ["red, Red, as a fox", "sea green"]);
    let color = "color: the color of it";
    assert_eq!(w.hint(), [usage, "<color>", color, ""]);
    w.keys("tab");
    w.typed("two big");
    let what = "what: the what of it";
    assert_eq!(w.hint(), [usage, "<what>", what, ""]);
    w.typed(" boats");
    w.keys("enter");
    let mut sent = got(
        "paint it",
        &[
            ("max_days", Argument::Integer(3)),
            ("color", Argument::Text("red".into())),
            ("what", Argument::Text("two big boats".into())),
        ],
        "/paint-it --max-days 3 red two big boats",
    );
    sent.bot = UserKey(14);
    assert_eq!(w.asked().sent, [sent]);

    // A value of two words is written in quotation marks.
    w.typed("/paint-it sea");
    w.keys("tab");
    assert_eq!(w.text(), "/paint-it \"sea green\" ");
}

/// What is wrong is said without what was typed, and the draft stays; so it
/// does when the account refuses, and nothing goes out as a message.
#[gpui::test]
fn what_is_wrong_keeps_the_draft(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    for (typed, said) in [
        (
            "/ban@gate",
            "Refused: /ban: <who> is missing: a person: a mention from the menu, or a whole user ID",
        ),
        (
            "/ban@gate:example.org carol",
            "Refused: /ban: <who> is a person: a mention from the menu, or a whole user ID",
        ),
        ("/wipe it", "Refused: /wipe: it takes nothing here"),
        (
            "/paint-it blue sky",
            "Refused: /paint-it: <color> is one of red, sea green",
        ),
        (
            "/paint-it red --quiet",
            "Refused: /paint-it: this looks like a flag; put flags first, or -- before the values",
        ),
        (
            "/help",
            "Refused: several bots here have a command of that name. Pick one from the menu, \
             which writes the bot behind it",
        ),
        (
            "/help@helper",
            "Refused: several bots here have a command of that name. Pick one from the menu, \
             which writes the bot behind it",
        ),
    ] {
        w.typed(typed);
        w.send();
        assert_eq!(w.said().as_deref(), Some(said), "{typed}");
        assert_eq!(w.text(), typed);
        w.clear();
    }
    w.typed("/paint-it -- red --quiet");
    w.asked().refusals = vec![SendError::Gone];
    w.keys("enter");
    let said = w.said().expect("why");
    assert!(said.starts_with("Send failed: "), "{said}");
    assert_eq!(w.text(), "/paint-it -- red --quiet");
    assert_eq!(w.asked().sent.len(), 1);
    assert_eq!(w.asked().messages, 0);
}

/// A command that its bot asks to have without a message says so, since
/// nothing appears in the room.
#[gpui::test]
fn a_hidden_command_says_that_it_went(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("/wipe");
    w.keys("enter");
    let mut sent = got("wipe", &[], "/wipe");
    sent.hidden = true;
    assert_eq!(w.asked().sent, [sent]);
    assert_eq!(
        w.said().as_deref(),
        Some("Sent to the bot Gatekeeper. This command leaves no message in the room")
    );
    assert_eq!(w.text(), "");
}

/// `writing.composer.confirm_send` asks before a command as before a message, and in
/// a thread whose root another account's keys decrypted that is asked first.
#[gpui::test]
fn a_command_waits_for_its_confirmations(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("/wipe");
    w.asked().refusals = vec![SendError::ConfirmSend];
    w.keys("enter");
    let (what, text) = waiting(&w.workspace, w.cx).expect("it waits");
    assert_eq!(what, "bot_command");
    assert!(
        text.starts_with("Send as Account 1 to the bot Gatekeeper? "),
        "{text}"
    );
    assert_eq!(w.text(), "/wipe");
    w.keys("enter");
    assert_eq!(
        (waiting(&w.workspace, w.cx), w.text()),
        (None, String::new())
    );
    let confirmed: Vec<bool> = w.asked().sent.iter().map(|s| s.send_confirmed).collect();
    assert_eq!(confirmed, [false, true]);

    w.asked().sent.clear();
    w.thread();
    w.typed("/help@gate");
    w.asked().refusals = vec![SendError::RootNeedsConfirmation, SendError::ConfirmSend];
    w.send();
    let asks = |w: &mut Window<'_>| thread_waiting(&w.workspace, w.cx).map(|(what, _)| what);
    assert_eq!(asks(&mut w).as_deref(), Some("pooled_thread_reply"));
    w.keys("enter");
    assert_eq!(asks(&mut w).as_deref(), Some("bot_command"));
    w.keys("enter");
    assert_eq!(asks(&mut w), None);
    let to = |send_confirmed, root_confirmed| Got {
        thread: Some(ThreadKey(7)),
        send_confirmed,
        root_confirmed,
        ..got("help", &[], "/help@gate")
    };
    assert_eq!(
        w.asked().sent,
        [to(false, false), to(false, true), to(true, true)]
    );
    assert_eq!(w.text(), "");
}

/// A room its account only reads takes no command, and a draft that answers
/// a message is no command to a bot.
#[gpui::test]
fn a_command_goes_where_a_message_may(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    feed(
        &w.workspace,
        w.cx,
        vec![VectorDiff::PushBack {
            value: message_row(5, false),
        }],
    );
    let panel = w.focused().raw();
    w.workspace.update(w.cx, |ws, _| {
        let acct = ws.accounts[0].acct;
        let target = Target { acct, room: ROOM };
        ws.timeline_ui.entry(panel).or_default().reply_to = Some(ReplyTo::of(5, target));
    });
    w.typed("/wipe");
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: a command to a bot answers no message. Cancel the reply first")
    );
    assert_eq!(w.text(), "/wipe");

    let values = || {
        RoomSettingValues(vec![(
            "writing.composer.read_only".to_owned(),
            Some(true.into()),
        )])
    };
    w.event(AccountEvent::RoomSettings {
        room: ROOM,
        values: values(),
        in_thread: values(),
    });
    // The settings evaluated the gate again, which has no such module here.
    w.switch(true);
    w.run("/wipe");
    assert_eq!(w.said().as_deref(), Some(REFUSED));
    assert_eq!(w.asked().sent, []);
}

/// A line that no composer holds is sent the same way, and leaves the draft.
#[gpui::test]
fn a_line_is_sent_without_the_draft(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("later");
    w.run("/help@gate");
    assert_eq!(w.asked().sent, [got("help", &[], "/help@gate")]);
    assert_eq!(w.text(), "later");
}

/// A bot that left, or changed its command, gets nothing: the draft stays, and
/// the commands are asked for again.
#[gpui::test]
fn a_command_that_changed_meanwhile_is_not_sent(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.typed("/wipe");
    w.asked().refusals = vec![SendError::BotChanged];
    let loads = w.asked().loads;
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: the bot has left or changed this command. Your draft is kept")
    );
    assert_eq!((w.text().as_str(), w.asked().messages), ("/wipe", 0));
    assert!(w.asked().loads > loads);
    // A line that no composer holds asks before.
    let loads = w.asked().loads;
    w.run("/wipe");
    assert!(w.asked().loads > loads);
}

/// Whether the broadcast of what the composer holds is refused, and what is
/// said then.
fn broadcast(w: &mut Window<'_>) -> Option<String> {
    let panel = w.focused().raw();
    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.status = None;
        let asked = Broadcast {
            text: None,
            to: None,
        };
        let _opened = ws.open_broadcast(panel, asked, window, cx);
    });
    w.said()
}

/// A command with white space before it is told to no room, whether it is one
/// bot's or several's, and also while nobody knows whether it is one. That
/// asks for the commands, since no menu did.
#[gpui::test]
fn a_command_behind_a_space_is_no_message(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let refused = |w: &mut Window<'_>, typed: &str, said: &str| {
        w.clear();
        w.typed(typed);
        let loads = w.asked().loads;
        w.send();
        assert!(w.asked().loads > loads, "{typed}");
        let begins = format!("Refused: a space stands before {said}");
        let why = w.said().unwrap_or_default();
        assert!(why.starts_with(&begins), "{typed}: {why}");
        assert_eq!((w.text().as_str(), w.asked().messages), (typed, 0));
        let why = broadcast(w).unwrap_or_default();
        assert!(why.starts_with(&begins), "{typed}: {why}");
    };
    let may = |why: &str| {
        format!("/wipe, which may be a command: those of this room's bots {why}. Take it out")
    };
    refused(&mut w, " /wipe all", &may("are still being read"));
    refused(&mut w, "  /wipe@gate", &may("are still being read"));
    w.come(Vec::new(), Listing::Failed);
    refused(&mut w, " /wipe all", &may("could not be read"));
    w.come(commands(), Listing::Whole);
    for (typed, name) in [
        (" /wipe", "/wipe."),
        (" /help", "/help."),
        (" /help@helper", "/help."),
        (" /help@helper:one.example", "/help."),
    ] {
        refused(&mut w, typed, name);
    }
    // What no command is called is a message, once all are known.
    for text in [" /etc now", " /etc/hosts"] {
        w.clear();
        w.asked().messages = 0;
        w.typed(text);
        w.send();
        assert_eq!(w.asked().messages, 1, "{text}");
    }
}

/// A path is no command, whatever is known of the bots.
#[gpui::test]
fn a_path_behind_a_space_is_a_message(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.typed(" /etc/hosts");
    w.send();
    assert_eq!((w.text().as_str(), w.asked().messages), ("", 1));
}

/// A bot's `/Ban` never runs for Kyubi's `/ban` or the other way round: alone
/// it is Kyubi's, and the menu writes the bot's with its bot.
#[gpui::test]
fn a_capital_is_no_way_around_kyubis_names(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let gate = (GATE, "@gate:example.org", "Gatekeeper");
    w.come(vec![command(gate, "Ban", vec![])], Listing::Whole);
    w.typed("/Ban");
    w.send();
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: alone, /Ban is Kyubi's own /ban, which is written in small letters. For \
             the bot's, pick it from the menu, which writes the bot behind it"
        )
    );
    assert_eq!((w.text().as_str(), w.asked().sent.len()), ("/Ban", 0));
    w.clear();
    w.typed("/Ban@");
    w.keys("tab");
    assert_eq!(w.text(), "/Ban@gate ");
    w.send();
    assert_eq!(w.asked().sent, [got("Ban", &[], "/Ban@gate ")]);
}

/// A command of Kyubi's that the settings leave out keeps its name: a bot's of
/// that name is written with its bot, and alone the answer names the setting.
#[gpui::test]
fn a_command_left_out_keeps_its_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let shrug = command((GATE, "@gate:example.org", "Gatekeeper"), "shrug", vec![]);
    w.come(vec![shrug], Listing::Whole);
    for line in ["/shrug", " /shrug"] {
        w.clear();
        w.typed(line);
        w.send();
        let said = w.said().unwrap_or_default();
        assert!(said.starts_with("Refused: /shrug is off."), "{said}");
        assert_eq!((w.text().as_str(), w.asked().sent.len()), (line, 0));
    }
    assert_eq!(w.asked().messages, 0);
    w.clear();
    w.typed("/shru");
    w.keys("tab");
    assert_eq!(w.text(), "/shrug@gate ");
    w.send();
    assert_eq!(w.asked().sent, [got("shrug", &[], "/shrug@gate ")]);
}

/// The line over the composer says whom a command is for. A user ID is drawn
/// where two bots are called the same, and is in no label or snapshot.
#[gpui::test]
fn a_command_says_whom_it_is_for(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let bots = [
        (GATE, "@gate:example.org", "Gatekeeper"),
        (UserKey(12), "@fake:one.example", "gatekeeper"),
        (UserKey(13), "@helper:two.example", "@helper:two.example"),
        (UserKey(14), "@paint:example.org", "Painter"),
    ];
    let all = bots.iter().zip(["shut", "open", "help", "draw"]);
    let all = all.map(|(bot, name)| command(*bot, name, vec![]));
    w.come(all.collect(), Listing::Whole);
    let mut said = Vec::new();
    for name in ["shut", "open", "help", "draw"] {
        w.clear();
        w.typed(&format!("/{name}"));
        draw(w.cx);
        said.push(w.snaps().1.and_then(|hint| hint.bot));
        let drawn = w.workspace.update(w.cx, |ws, _| {
            let entries = ws.bot_entries(0, ROOM);
            let mut entries = entries.iter();
            let entry = entries.find(|entry| entry.handle == name);
            entry.map(|entry| entry.bot.said(Reader::Eye))
        });
        said.push(drawn);
    }
    let said: Vec<&str> = said.iter().flatten().map(String::as_str).collect();
    assert_eq!(
        said,
        [
            "the bot Gatekeeper",
            "the bot Gatekeeper @gate:example.org",
            "the bot gatekeeper",
            "the bot gatekeeper @fake:one.example",
            "a bot without a name",
            "the bot @helper:two.example",
            "the bot Painter",
            "the bot Painter",
        ]
    );
}

/// A bot's text may hold somebody's user ID, which stays out of labels,
/// snapshots and the status line; and of many choices a few are named.
#[gpui::test]
fn what_a_bot_wrote_names_nobody_in_a_label(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let gate = (GATE, "@gate:example.org", "Gatekeeper");
    let whom = ["@carol:example.org", "red", "#fox:example.org"];
    let whom = Schema::AnyOf(whom.iter().map(|word| literal(word, word)).collect());
    let many = (0..20).map(|n| literal(&format!("c{n}"), ""));
    let mut open = parameter("whom", false, whom);
    open.description = Some("like (@carol:example.org), or red".into());
    let mut all = vec![
        command(gate, "open", vec![open]),
        command(
            gate,
            "pick",
            vec![parameter("one", false, Schema::AnyOf(many.collect()))],
        ),
    ];
    all[0].description = Some("asks https://matrix.to/#/@carol:example.org first".into());
    w.come(all, Listing::Whole);
    w.typed("/ope");
    assert_eq!(
        w.of_bots(),
        ["/open, asks an ID first, from the bot Gatekeeper"]
    );
    w.keys("tab");
    assert_eq!(w.hint()[2], "whom: like an ID or red");
    w.typed("e");
    assert_eq!(w.menu(), ["an ID", "an ID", "red"]);
    w.typed("x");
    w.send();
    assert_eq!(
        w.said().as_deref(),
        Some("Refused: /open: <whom> is one of red and 2 more in the menu")
    );
    w.clear();
    w.typed("/pick x");
    w.send();
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: /pick: <one> is one of c0, c1, c2, c3, c4, c5, c6, c7 and 12 more in the menu"
        )
    );
}

/// Until the homeserver was heard a name that nobody has may be a bot's, and
/// the refusal says so and asks for them.
#[gpui::test]
fn commands_that_are_still_read_are_not_unknown(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let reading = "Refused: Kyubi has no such command, and the commands of this room's bots are \
                   still being read. Try again in a moment";
    w.typed("/wipe");
    let loads = w.asked().loads;
    w.keys("enter");
    assert_eq!(w.said().as_deref(), Some(reading));
    assert!(w.asked().loads > loads);
    // What the store has comes first, and may lack some.
    w.come(commands().into_iter().take(1).collect(), Listing::Awaited);
    w.keys("enter");
    assert_eq!(w.said().as_deref(), Some(reading));
    // Nor is the list the whole one where reading it failed, which the line
    // over the composer says while the menu is open.
    w.come(Vec::new(), Listing::Failed);
    w.keys("enter");
    assert_eq!(
        w.said().as_deref(),
        Some(
            "Refused: Kyubi has no such command, and the commands of this room's bots could not \
             be read. Try again in half a minute"
        )
    );
    let line = w.snaps().1.and_then(|hint| hint.about);
    assert_eq!(
        line.as_deref(),
        Some("The commands of this room's bots could not be read")
    );
    w.come(Vec::new(), Listing::Whole);
    assert_eq!(w.snaps().1, None);
    w.keys("enter");
    let said = w.said().expect("why");
    assert!(!said.contains("bots"), "{said}");
    assert_eq!(w.text(), "/wipe");
    w.come(commands(), Listing::Whole);
    w.send();
    assert_eq!(w.asked().sent.len(), 1);
}

/// Switched off, nothing is asked for, offered or sent, whatever was known.
#[gpui::test]
fn switched_off_there_are_none(cx: &mut TestAppContext) {
    let mut w = Window::with_bots(cx);
    w.switch(false);
    let loads = w.asked().loads;
    w.typed("/");
    assert_eq!(w.of_bots(), [""; 0]);
    assert!(!w.menu().is_empty(), "Kyubi's stay");
    w.typed("wipe");
    w.keys("enter");
    let said = w.said().expect("why");
    assert!(
        said.starts_with("Refused: ") && !said.contains("bots"),
        "{said}"
    );
    assert_eq!(w.asked().loads, loads);
    assert_eq!(w.asked().sent, []);
    assert_eq!(w.text(), "/wipe");
}

/// A removed account's bots are forgotten.
#[gpui::test]
fn a_removed_account_keeps_none(cx: &mut TestAppContext) {
    let w = Window::with_bots(cx);
    let known =
        |ws: &mut Workspace, _: &mut gpui::Context<'_, Workspace>| ws.bot_entries(0, ROOM).len();
    assert_eq!(w.workspace.update(w.cx, known), 6);
    w.workspace.update(w.cx, |ws, cx| ws.account_removed(0, cx));
    assert_eq!(w.workspace.update(w.cx, known), 0);
}
