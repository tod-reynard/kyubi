// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the composers' completion menu (`completion.rs`, D410)
//! and of the emoji picker (`emoji_picker.rs`, D411), with a fake account
//! that says whom it may mention: who is offered and in which order, the
//! keys, the mouse, what goes into the draft and is sent, and that the core
//! and the text field answer an edit around a mention alike (SL-6 to SL-9).

use std::sync::{Arc, Mutex, MutexGuard};

use eyeball_im::VectorDiff;
use gpui::{
    ClipboardItem, Entity, EntityInputHandler as _, Modifiers, TestAppContext, VisualTestContext,
};
use gpui_base::input::{InlineToken, InlineTokenSpan, Redo, TextareaState};
use kyubi_core::composer::{DraftEdit, Mention, edit_mentions};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::members::{Candidate, MembersCommand, Mentionable};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{Keys, RoomKey, RowKey, TimelineRow, UserKey};
use kyubi_matrix::account::spaces::{JoinedRoom, SpaceRef};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::people::UNNAMED_PERSON;
use super::super::status_bar::Lead;
use super::super::{SEND_KEY, Workspace};
use super::{draft, feed, message_row, workspace};
use crate::accounts::{self, composer};
use crate::snapshot::{CompletionSnap, EmojiPickerSnap, ModelSnap};
use crate::workspace::emoji_picker_actions as emoji;

/// What the fake account was asked, and what it answers.
#[derive(Default)]
struct Asked {
    people: Mentionable,
    /// The question asked of the homeserver, unanswered.
    full: Option<oneshot::Sender<Option<Mentionable>>>,
    /// How often the store was asked for the people.
    asked: usize,
    rooms: Vec<JoinedRoom>,
    sent: Vec<DraftText>,
    /// The reactions sent, with the row each is to.
    reactions: Vec<(RowKey, String)>,
}

struct Mentioning {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

/// What the account was asked. Its panic is the test's.
fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl AccountHandle for Mentioning {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match command {
            Command::Members(MembersCommand::Mentionable { full, done, .. }) => {
                if full {
                    asked.full = Some(done);
                } else {
                    asked.asked += 1;
                    let _answered = done.send(Some(asked.people.clone()));
                }
            }
            Command::JoinedRooms { done } => {
                let _answered = done.send(asked.rooms.clone());
            }
            Command::SendText { body, done, .. } => {
                asked.sent.push(body);
                let _answered = done.send(Ok(()));
            }
            Command::React { row, key, .. } => asked.reactions.push((row, key)),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn person(user: u64, name: Option<&str>, id: &str) -> Candidate {
    Candidate {
        user: UserKey(user),
        display_name: name.map(str::to_owned),
        user_id: format!("@{id}:example.org"),
        face: Face::default(),
    }
}

/// Carol, Dave, one without a name, and one named by two words.
fn people() -> Vec<Candidate> {
    vec![
        person(1, Some("Carol"), "carol"),
        person(2, Some("Dave"), "dave"),
        person(3, None, "erin"),
        person(4, Some("Frank Ocarina"), "zed"),
    ]
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
}

impl<'a> Window<'a> {
    /// A window on room 1 of an account that may mention `people`.
    fn new(cx: &'a mut TestAppContext, people: Mentionable) -> Self {
        let asked = Arc::new(Mutex::new(Asked {
            people,
            ..Asked::default()
        }));
        let handle = Mentioning {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        Self {
            workspace,
            cx,
            asked,
        }
    }

    fn whole(cx: &'a mut TestAppContext, everyone: bool) -> Self {
        let people = Mentionable {
            people: people(),
            everyone,
            banned: Vec::new(),
            whole: true,
        };
        Self::new(cx, people)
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

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// Types `text` as a person does, a letter at a time.
    fn each(&mut self, text: &str) {
        for letter in text.chars() {
            self.cx.simulate_input(&letter.to_string());
            self.cx.run_until_parked();
        }
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, name: &'static str, modifiers: Modifiers) {
        let bounds = self.cx.debug_bounds(name);
        let at = bounds.unwrap_or_else(|| panic!("{name} is not drawn"));
        self.cx.simulate_click(at.center(), modifiers);
        self.cx.run_until_parked();
    }

    fn text(&mut self) -> String {
        let panel = self.focused();
        let thread = self.cx.update(|_, cx| {
            let at = self.workspace.read(cx).messages_at(panel);
            at.is_some_and(|at| at.thread.is_some())
        });
        draft(&self.workspace, self.cx, panel, thread)
    }

    fn snaps(&mut self) -> (Option<CompletionSnap>, Option<EmojiPickerSnap>) {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(
                    ModelSnap::Timeline {
                        completion,
                        emoji_picker,
                        ..
                    }
                    | ModelSnap::Thread {
                        completion,
                        emoji_picker,
                        ..
                    },
                ) => (completion.map(|c| *c), emoji_picker.map(|e| *e)),
                _ => (None, None),
            })
    }

    /// The entries offered, and the place of the selected one.
    fn menu(&mut self) -> Option<(Vec<String>, usize)> {
        let menu = self.snaps().0?;
        Some((menu.entries, menu.selected))
    }

    fn offered(&mut self) -> Vec<String> {
        self.menu().map_or_default(|(entries, _)| entries)
    }

    fn picker(&mut self) -> Option<EmojiPickerSnap> {
        self.snaps().1
    }

    fn rows(&mut self, rows: Vec<TimelineRow>) {
        let diffs = rows
            .into_iter()
            .map(|value| VectorDiff::PushBack { value })
            .collect();
        feed(&self.workspace, self.cx, diffs);
    }
}

fn row_from(key: u64, user: u64, name: &str) -> TimelineRow {
    TimelineRow {
        sender: Some(UserKey(user)),
        sender_name: name.to_owned(),
        sender_id: Some(format!("@{}:example.org", name.to_lowercase())),
        ..message_row(key, false)
    }
}

/// `@` offers the people, the last to write first, and `@room`; typing
/// narrows them by name and then by user ID; `enter` puts one in as a
/// mention with a space behind it, which is sent as one.
#[gpui::test]
fn an_at_sign_completes_a_person(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, true);
    w.rows(vec![row_from(1, 4, "Frank"), row_from(2, 2, "Dave")]);
    w.write();
    w.typed("ask @");
    let everyone = "@room, notifies everybody here";
    let all = ["Dave", "Frank Ocarina", "Carol", UNNAMED_PERSON, everyone];
    let (entries, selected) = w.menu().expect("a menu");
    assert_eq!(entries.len(), all.len());
    assert_eq!((&entries[..3], selected), (&all.map(str::to_owned)[..3], 1));
    assert!(entries.contains(&everyone.to_owned()), "{entries:?}");
    assert!(entries.iter().all(|e| !e.contains("example.org")));
    w.typed("car");
    assert_eq!(w.offered(), ["Carol", "Frank Ocarina"]);
    w.keys("enter");
    assert_eq!(w.text(), "ask @Carol ");
    assert_eq!(w.menu(), None);
    assert!(w.asked().sent.is_empty(), "enter took the entry");
    // By the user ID, which stands for a person without a name.
    w.typed("@zed");
    assert_eq!(w.offered(), ["Frank Ocarina"]);
    w.keys("backspace backspace backspace");
    w.typed("erin");
    w.keys("enter");
    assert_eq!(w.text(), "ask @Carol @erin:example.org ");
    w.typed("@room");
    w.keys("enter enter");
    let mention = |range, to| DraftMention { range, to };
    let sent = DraftText {
        text: "ask @Carol @erin:example.org @room ".to_owned(),
        mentions: vec![
            mention(4..10, MentionTo::User(UserKey(1))),
            mention(11..28, MentionTo::User(UserKey(3))),
            mention(29..34, MentionTo::Everyone),
        ],
        ..DraftText::default()
    };
    assert_eq!(w.asked().sent, [sent]);
    assert_eq!(w.text(), "");
}

/// Whom `@` lists first (D551): the name typed in full, those that start
/// with it, the user ID typed in full, and then names that only have it
/// inside or its letters near each other. Who wrote last decides only
/// between two that fit equally well.
#[gpui::test]
fn people_stand_by_fit_and_then_by_who_wrote_last(cx: &mut TestAppContext) {
    let people = vec![
        person(1, Some("Alan Nash"), "a1"),
        person(2, Some("Joanna"), "j2"),
        person(3, Some("Zoe"), "ann"),
        person(4, Some("Annabel"), "a4"),
        person(5, Some("Annette"), "a5"),
        person(6, Some("🦊 Ann"), "f6"),
        person(7, Some("A long night in"), "l7"),
    ];
    let people = Mentionable {
        people,
        everyone: false,
        banned: Vec::new(),
        whole: true,
    };
    let mut w = Window::new(cx, people);
    let wrote = [6, 3, 4, 5, 2, 1, 7];
    let rows = (1..).zip(wrote).map(|(key, user)| row_from(key, user, "x"));
    w.rows(rows.collect());
    w.write();
    w.typed("@ann");
    let expected = ["🦊 Ann", "Annette", "Annabel", "Zoe", "Joanna", "Alan Nash"];
    assert_eq!(w.offered(), expected);
    w.keys("backspace backspace backspace");
    w.typed("nn");
    assert_eq!(w.offered()[..3], ["Joanna", "Annette", "Annabel"]);
}

/// An entry replaces the whole word the caret stands in, whatever it is of
/// (D413): no rest of it is left, what ends the word stays, and one `undo`
/// brings the old word back.
#[gpui::test]
fn an_entry_replaces_the_whole_word(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    // What stands there, how far the caret goes back, and what an entry gives.
    for (text, back, then) in [
        ("@carl", 2, "@Carol "),
        ("ask @carl, now", 7, "ask @Carol, now"),
        ("(@carl)", 3, "(@Carol)"),
        ("@carl. Yes", 7, "@Carol. Yes"),
        ("@carl:example.org hi", 17, "@Carol hi"),
        ("a :tada", 1, "a 🎉 "),
        ("a :tada: b", 4, "a 🎉 b"),
    ] {
        // Pasted, since a short code typed whole is an emoji at once.
        let copied = ClipboardItem::new_string(text.to_owned());
        w.cx.write_to_clipboard(copied);
        w.keys("secondary-v");
        w.keys(&"left ".repeat(back));
        assert!(w.menu().is_some(), "{text}");
        w.keys("tab");
        assert_eq!(w.text(), then, "of {text}");
        w.keys("secondary-z");
        assert_eq!(w.text(), text, "undone");
        w.cx.dispatch_action(Redo);
        w.cx.run_until_parked();
        assert!(w.text().starts_with(then.trim_end()), "done again");
        w.keys("secondary-a backspace");
    }
    // `tab` completes a word without a sign the same way, and what is sent
    // names the person.
    w.typed("hi carl");
    w.keys("left tab tab");
    assert_eq!(w.text(), "hi @Carol ");
    w.keys("enter");
    let sent = w.asked().sent[0].clone();
    assert_eq!(sent.mentions.len(), 1);
    assert_eq!(sent.mentions[0].to, MentionTo::User(UserKey(1)));
}

/// The keys of the menu: they move and wrap, `escape` closes it for the
/// word and then leaves the composer, `secondary-enter` sends, and `tab`
/// opens it for a word without a sign and again after `escape`.
/// A short code typed whole becomes its emoji at the closing colon, once.
#[gpui::test]
fn a_closed_short_code_is_its_emoji(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    w.each("hi :tada: and :nosuchcode: at 10:30");
    assert_eq!(w.text(), "hi 🎉 and :nosuchcode: at 10:30");
    assert_eq!(w.menu(), None);
    w.keys("secondary-a backspace");
    w.each(":tada:");
    assert_eq!(w.text(), "🎉");
    w.keys("secondary-z");
    let undone = w.text();
    assert!(
        undone.starts_with(":tada"),
        "undo brings the code back: {undone}"
    );
    w.keys("secondary-a backspace");
    w.each(":tad");
    w.keys("escape");
    w.each("a:");
    assert_eq!(w.text(), ":tada:", "`escape` keeps it text");
    w.keys("secondary-a backspace");
    let copied = ClipboardItem::new_string(":tada:".to_owned());
    w.cx.write_to_clipboard(copied);
    w.keys("secondary-v");
    assert_eq!(w.text(), ":tada:", "as pasted text is");
}

#[gpui::test]
fn the_menus_keys(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    w.typed("@");
    let count = w.offered().len();
    assert_eq!(count, 4, "no @room");
    let mut places = Vec::new();
    for key in [
        "down",
        "down",
        "ctrl-n",
        "down",
        "up",
        "shift-tab",
        "ctrl-p",
    ] {
        w.keys(key);
        places.push(w.menu().expect("a menu").1);
    }
    assert_eq!(places, [2, 3, 4, 1, 4, 3, 2]);
    w.keys("escape");
    assert_eq!(w.menu(), None);
    w.typed("ca");
    assert_eq!(w.menu(), None, "the word is let alone");
    w.keys("tab");
    assert_eq!(w.offered(), ["Carol", "Frank Ocarina"]);
    w.keys("escape secondary-enter");
    assert_eq!(w.asked().sent[0].text, "@ca");
    w.typed("@ca");
    w.keys("secondary-enter");
    assert_eq!(w.asked().sent[1].text, "@ca", "it sends over a menu");

    w.typed("hi dav");
    assert_eq!(w.menu(), None);
    w.keys("tab");
    assert_eq!(w.offered(), ["Dave"]);
    w.keys("enter");
    assert_eq!(w.text(), "hi @Dave ");
    w.typed("ca");
    w.keys("tab tab");
    assert_eq!(w.text(), "hi @Dave @Carol ", "`tab` takes it as well");
    // With nothing to complete `tab` types nothing either.
    w.keys("tab");
    assert_eq!((w.text().as_str(), w.menu()), ("hi @Dave @Carol ", None));
    w.typed("@");
    assert!(w.menu().is_some());
    w.keys("escape escape");
    let focused = w.cx.update(|window, cx| {
        let ws = w.workspace.read(cx);
        let panel = ws.layout.focused_panel();
        ws.focus_handles[&panel.raw()].is_focused(window)
    });
    assert!(focused, "the second escape leaves the composer");
}

/// A click takes the entry under the pointer and writing goes on; the
/// menu closes with the caret elsewhere and with something selected.
#[gpui::test]
fn the_menu_follows_the_mouse_and_the_caret(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    let panel = w.focused().raw();
    w.write();
    w.typed("@");
    let second = w.offered()[1].clone();
    let entry: &'static str = Box::leak(format!("completion-{panel}-1").into_boxed_str());
    w.click(entry, Modifiers::none());
    assert_eq!(w.text(), format!("@{second} "));
    w.typed("and @ca");
    assert!(w.menu().is_some(), "the composer has the keys");
    w.keys("home");
    assert_eq!(w.menu(), None);
    w.keys("end");
    assert!(w.menu().is_some());
    w.keys("shift-left");
    assert_eq!(w.menu(), None);
}

/// The store's people are offered at once and the homeserver's when they
/// come, with the selection kept; neither is asked again for the word.
#[gpui::test]
fn the_homeserver_completes_the_people(cx: &mut TestAppContext) {
    let known = Mentionable {
        people: people()[..2].to_vec(),
        everyone: false,
        banned: Vec::new(),
        whole: false,
    };
    let mut w = Window::new(cx, known);
    assert_eq!(w.asked().asked, 0, "nothing is asked before a menu opens");
    w.write();
    w.typed("@");
    assert_eq!(w.offered(), ["Carol", "Dave"]);
    w.keys("down");
    let full = w.asked().full.take().expect("the homeserver is asked");
    let _gone = full.send(Some(Mentionable {
        people: people(),
        everyone: true,
        banned: Vec::new(),
        whole: true,
    }));
    w.cx.run_until_parked();
    let (entries, selected) = w.menu().expect("a menu");
    assert_eq!((entries.len(), selected), (5, 2));
    w.typed("d");
    assert_eq!(w.offered()[0], "Dave");
    assert_eq!(w.asked().asked, 1);
}

/// Rooms and emoji go in too, an edit offers no command, and text that is
/// no completion opens nothing.
#[gpui::test]
fn rooms_and_emoji_complete(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    let keys = Keys::default();
    // The panel's room is the first.
    let named = |n: u64, name: &str, is_space| {
        let id = format!("!room{n}:example.org");
        let room = keys.room(id.as_str().try_into().expect("a room ID"));
        JoinedRoom {
            handle: SpaceRef::of(&keys, room).expect("an interned room"),
            room,
            name: name.to_owned(),
            is_space,
        }
    };
    let rooms = vec![
        named(1, "general", false),
        named(2, "gardening", false),
        named(3, "Garden shed", false),
        named(4, "Gardens", true),
    ];
    let gardening = rooms[1].room;
    w.asked().rooms = rooms;
    w.write();
    w.typed("see #gard");
    let offered = w.offered();
    assert_eq!(offered.len(), 2, "no space: {offered:?}");
    w.typed("eni");
    w.keys("enter");
    assert_eq!(w.text(), "see #gardening ");
    w.typed(":tad");
    assert_eq!(w.offered()[0], "🎉, tada");
    w.keys("enter");
    assert_eq!(w.text(), "see #gardening 🎉 ");
    for text in [":) ", "10:30 ", "me@ca ", "a/b ", ":-D "] {
        w.typed(text);
        assert_eq!(w.menu(), None, "{text}");
    }
    w.keys("enter");
    let sent = w.asked().sent[0].clone();
    assert_eq!(sent.mentions.len(), 1);
    assert_eq!(sent.mentions[0].to, MentionTo::Room(gardening));
}

/// `/` at the start offers the commands of the modules active in the room;
/// one typed whole is run by `enter`.
#[gpui::test]
fn a_slash_offers_the_active_commands(cx: &mut TestAppContext) {
    use kyubi_core::gate::{GateReason, Resolution, ServerTier};
    use kyubi_feature_api::FeatureModule;
    use kyubi_feature_api::registry::Modules;

    use super::probe::{ID, PROBE_MODULE, PROBED};

    cx.update(|cx| {
        crate::features::install(
            Modules::freeze([&PROBE_MODULE as &'static dyn FeatureModule]),
            cx,
        );
    });
    let mut w = Window::whole(cx, false);
    let resolve = |w: &mut Window<'_>, active: bool| {
        let resolution = Resolution {
            active,
            tier: ServerTier::Unstable,
            reason: if active {
                GateReason::Active(ServerTier::Unstable)
            } else {
                GateReason::Flag
            },
        };
        w.workspace.update(w.cx, |ws, cx| {
            ws.features
                .set_room_resolutions(0, RoomKey(1), vec![(ID, resolution)]);
            cx.notify();
        });
        w.cx.run_until_parked();
    };
    w.write();
    resolve(&mut w, false);
    w.typed("/pr");
    assert_eq!(w.menu(), None, "the module is off here");
    w.keys("backspace backspace backspace");
    resolve(&mut w, true);
    w.typed("/pr");
    assert_eq!(w.offered(), ["/probe, Record where the probe ran"]);
    w.keys("enter");
    assert_eq!(w.text(), "/probe ");
    w.typed("3");
    w.keys("enter");
    assert_eq!(PROBED.with(|p| p.borrow_mut().pop().map(|p| p.n)), Some(3));
    w.typed("/probe");
    assert_eq!(w.menu(), None, "enter runs it");
}

/// `@` on a message mentions its sender in the composer and goes there; the
/// account's own is refused. A thread's composer completes and picks too.
#[gpui::test]
fn a_messages_sender_is_mentioned(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    let mut own = row_from(2, 9, "Me");
    own.own = true;
    w.rows(vec![row_from(1, 1, "Carol"), own]);
    let first = w.focused();
    let select = |w: &mut Window<'_>, row| {
        w.cx.dispatch_action(accounts::SelectRow { row });
        w.cx.run_until_parked();
    };
    select(&mut w, 2);
    w.keys("@");
    assert_eq!(w.text(), "");
    select(&mut w, 1);
    w.keys("@");
    assert_eq!(w.text(), "@Carol ");
    w.typed("hi");
    w.keys("enter");
    assert_eq!(
        w.asked().sent[0].mentions,
        [DraftMention {
            range: 0..6,
            to: MentionTo::User(UserKey(1)),
        }]
    );

    w.workspace.update_in(w.cx, |ws, window, cx| {
        ws.open_thread(first, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    w.cx.run_until_parked();
    w.write();
    w.typed("@dav");
    assert_eq!(w.offered(), ["Dave"]);
    w.keys("enter secondary-e");
    assert_eq!(w.picker().expect("a picker").of, "composer");
    w.typed("tada");
    w.keys("enter");
    assert_eq!(w.text(), "@Dave 🎉");
}

/// A short code with letters left out is taken like a right one. After a
/// slip the menu shows what was probably meant and selects nothing: `enter`
/// sends the text as it is, `tab` takes the first, and the arrows select.
#[gpui::test]
fn a_mistyped_short_code_is_offered(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    w.typed(":thmbup");
    let menu = w.menu().expect("a menu");
    assert_eq!((menu.0[0].as_str(), menu.1), ("👍, +1", 1));
    w.keys("enter");
    assert_eq!(w.text(), "👍 ");
    w.typed(":thumsbup");
    let menu = w.menu().expect("a menu");
    assert_eq!((menu.0[0].as_str(), menu.1), ("👍, +1", 0));
    w.keys("tab");
    assert_eq!(w.text(), "👍 👍 ");
    w.typed(":haert");
    w.keys("down");
    assert_eq!(w.menu().expect("a menu").1, 1);
    w.keys("up");
    let menu = w.menu().expect("a menu");
    assert_eq!(menu.1, menu.0.len(), "from the first to the last");
    w.keys("down enter");
    assert_eq!(w.text(), "👍 👍 ❤\u{FE0F} ");
    w.typed(":haert");
    w.keys("enter");
    assert_eq!(w.asked().sent[0].text, "👍 👍 ❤\u{FE0F} :haert");
    // Its colon closes no code that has a slip.
    w.each(":thumsbup:");
    assert_eq!(w.text(), ":thumsbup:");
}

/// The picker of a composer: the common emoji and then every other by
/// category, the filter, the arrows, `shift-enter` for more, what was
/// picked first the next time, and `escape`.
#[gpui::test]
fn the_picker_puts_an_emoji_at_the_caret(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    w.typed("ab");
    w.keys("left secondary-e");
    let open = w.picker().expect("a picker");
    assert_eq!(
        (open.of, open.category.as_deref()),
        ("composer", Some("Common"))
    );
    assert_eq!(open.selected.as_deref(), Some("👍"));
    assert!(open.listed > 1800, "{}", open.listed);
    w.keys("ctrl-pagedown");
    let smileys = w.picker().expect("a picker");
    assert_eq!(smileys.category.as_deref(), Some("Smileys and emotion"));
    assert_eq!(smileys.selected.as_deref(), Some("😀"));
    w.keys("right down up left");
    assert_eq!(w.picker(), Some(smileys));
    w.keys("ctrl-pageup up");
    assert_eq!(
        w.picker().expect("a picker").category.as_deref(),
        Some("Common")
    );

    w.typed("party pop");
    let found = w.picker().expect("a picker");
    assert_eq!((found.category.as_deref(), found.query_chars), (None, 9));
    assert_eq!(found.selected.as_deref(), Some("🎉"));
    w.keys("shift-enter shift-enter");
    assert_eq!(w.text(), "a🎉🎉b");
    assert!(w.picker().is_some(), "it stays open");
    w.typed("xyz");
    let none = w.picker().expect("a picker");
    assert_eq!((none.listed, none.selected), (0, None));
    w.keys("enter escape");
    assert_eq!(w.picker(), None);
    w.typed("!");
    assert_eq!(w.text(), "a🎉🎉!b", "the caret is behind what was picked");

    w.keys("secondary-e");
    let again = w.picker().expect("a picker");
    assert_eq!(again.category.as_deref(), Some("Recent and common"));
    assert_eq!(again.selected.as_deref(), Some("🎉"));
    // The common ones follow, without the one that is there already.
    w.keys("right");
    assert_eq!(
        w.picker().expect("a picker").selected.as_deref(),
        Some("👍")
    );
    w.keys("left enter");
    assert_eq!((w.text().as_str(), w.picker()), ("a🎉🎉!🎉b", None));
}

/// By mouse: the composer's button opens it, a click takes an emoji and
/// closes it, one with `shift` leaves it open, a category's button goes
/// there, and a press outside closes it.
#[gpui::test]
fn the_picker_by_mouse(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.cx.dispatch_action(composer::PickEmoji);
    w.cx.run_until_parked();
    w.click("emoji-0-1", Modifiers::shift());
    assert_eq!(w.text(), "❤\u{FE0F}");
    assert!(w.picker().is_some());
    w.click("emoji-category-9", Modifiers::none());
    let flags = w.picker().expect("a picker");
    assert_eq!(flags.category.as_deref(), Some("Flags"));
    w.click("emoji-category-0", Modifiers::none());
    w.click("emoji-0-0", Modifiers::none());
    assert_eq!((w.text().as_str(), w.picker()), ("❤\u{FE0F}👍", None));
    w.keys("secondary-e");
    let outside = gpui::point(gpui::px(3.), gpui::px(3.));
    w.cx.simulate_click(outside, Modifiers::none());
    w.cx.run_until_parked();
    assert_eq!(w.picker(), None);
}

/// The skin tone in use is on every emoji that has tones, picked or
/// completed, until the next is asked for by key or button; an emoji picked
/// before is offered in it too.
#[gpui::test]
fn a_skin_tone_by_key_and_by_mouse(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    w.keys("secondary-e alt-t alt-t alt-t");
    assert_eq!(
        w.picker().expect("a picker").selected.as_deref(),
        Some("👍🏽")
    );
    w.keys("enter");
    assert_eq!(w.text(), "👍🏽");
    w.typed(" :wave");
    assert_eq!(w.offered(), ["👋🏽, wave"]);
    w.keys("tab");
    assert_eq!(w.text(), "👍🏽 👋🏽 ");
    w.typed(":+1:");
    assert_eq!(w.text(), "👍🏽 👋🏽 👍🏽");

    w.keys("secondary-e");
    w.click("emoji-tone", Modifiers::none());
    let next = w.picker().expect("the button leaves it open");
    assert_eq!(next.selected.as_deref(), Some("👍🏾"));
    w.keys("alt-t alt-t");
    assert_eq!(
        w.picker().expect("a picker").selected.as_deref(),
        Some("👍")
    );
    // An emoji without tones stays as it is.
    w.keys("alt-t");
    w.typed("tada");
    assert_eq!(
        w.picker().expect("a picker").selected.as_deref(),
        Some("🎉")
    );
}

/// `+` picks a reaction for the selected message, which gets it even when
/// another is selected meanwhile.
#[gpui::test]
fn a_reaction_goes_to_the_message_it_was_picked_for(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.rows(vec![row_from(1, 1, "Carol"), row_from(2, 2, "Dave")]);
    w.cx.dispatch_action(accounts::SelectRow { row: 1 });
    w.keys("+");
    assert_eq!(w.picker().expect("a picker").of, "reaction");
    w.typed("tada");
    w.cx.dispatch_action(accounts::SelectRow { row: 2 });
    w.cx.dispatch_action(emoji::Take {
        keep_open: true,
        ..emoji::Take::default()
    });
    w.cx.run_until_parked();
    assert_eq!(w.picker(), None);
    assert_eq!(w.asked().reactions, [(RowKey(1), "🎉".to_owned())]);
    assert_eq!(w.text(), "");
}

/// The core's `edit_mentions` says what becomes of the mentions around an
/// edit, and the text field does it (SL-6 to SL-9): every edit of a draft
/// with two mentions, by characters of one and two bytes.
#[gpui::test]
fn the_core_and_the_field_edit_mentions_alike(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    let panel = w.focused().raw();
    let field: Entity<TextareaState> =
        w.cx.update(|_, cx| w.workspace.read(cx).composers[&panel].clone());
    let text = "é @Ana b@Bo";
    let mentions = [Mention { start: 3, end: 7 }, Mention { start: 9, end: 12 }];
    let bounds: Vec<usize> = (0..=text.len())
        .filter(|at| text.is_char_boundary(*at))
        .collect();
    for (from, &start) in bounds.iter().enumerate() {
        for &end in &bounds[from..] {
            for new in ["", "x", "né"] {
                if start == end && new.is_empty() {
                    continue;
                }
                let edit = DraftEdit {
                    start,
                    end,
                    inserted: new.len(),
                    mention: false,
                };
                let Ok(said) = edit_mentions(text.len(), &mentions, edit) else {
                    panic!("no edit of the draft is refused");
                };
                let did = field.update_in(w.cx, |state, window, cx| {
                    state.set_value(text, window, cx);
                    for (n, mention) in mentions.iter().enumerate() {
                        let range = mention.start..mention.end;
                        let token = InlineToken::new(
                            n.to_string(),
                            text.get(range.clone()).expect("on a boundary").to_owned(),
                        );
                        state
                            .replace_range_with_token(range, token, window, cx)
                            .expect("a token");
                    }
                    let utf16 = |at: usize| {
                        text.get(..at)
                            .expect("on a boundary")
                            .encode_utf16()
                            .count()
                    };
                    let range = utf16(start)..utf16(end);
                    state.replace_text_in_range(Some(range), new, window, cx);
                    let spans = state.tokens().iter().map(InlineTokenSpan::range);
                    (state.value().to_string(), spans.collect::<Vec<_>>())
                });
                let mut after = text.to_owned();
                after.replace_range(said.start..said.end, new);
                let left = said.mentions.iter().map(|m| m.start..m.end).collect();
                assert_eq!(did, (after, left), "{start}..{end} by {new:?}");
            }
        }
    }
}

/// D1193: with `ctrl-enter` as the key that sends, `enter` starts a new
/// line, still takes an entry of an open menu, and `secondary-enter` sends.
/// The status bar names the key that does, and the button sends.
#[gpui::test]
fn enter_starts_a_new_line_where_the_other_key_sends(cx: &mut TestAppContext) {
    let mut w = Window::whole(cx, false);
    w.write();
    let send_key = |w: &mut Window<'_>, key: &str| {
        w.workspace.update(w.cx, |ws, cx| {
            let account = ws.accounts.first().expect("the account");
            let handle = Arc::clone(&account.handle);
            let values = || RoomSettingValues(vec![(SEND_KEY.to_owned(), Some(key.into()))]);
            let event = AccountEvent::RoomSettings {
                room: RoomKey(1),
                values: values(),
                in_thread: values(),
            };
            let syncing = AccountState::Syncing;
            ws.features.watch(0, RoomKey(1));
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
            cx.notify();
        });
        w.cx.run_until_parked();
    };
    let sends = |w: &mut Window<'_>| {
        let workspace = w.workspace.clone();
        w.cx.update(|window, cx| {
            let leads = workspace.read(cx).leads_now(window, cx).into_iter();
            let mut keys = leads.filter(|(_, lead)| *lead == Lead::Send);
            keys.next().map(|(keys, _)| keys.to_string())
        })
    };
    assert_eq!(sends(&mut w).as_deref(), Some("enter"));

    send_key(&mut w, "ctrl-enter");
    w.typed("one");
    w.keys("enter");
    w.typed("two");
    assert_eq!(w.text(), "one\ntwo");
    assert!(w.asked().sent.is_empty(), "nothing is sent");
    let named = sends(&mut w).expect("the key that sends");
    assert_ne!(named, "enter");
    w.keys("secondary-enter");
    assert_eq!(w.asked().sent[0].text, "one\ntwo");

    w.typed("@fr");
    assert!(w.menu().is_some());
    w.keys("enter");
    assert_eq!(w.menu(), None, "the entry is taken");
    assert!(!w.text().contains('\n'), "{:?}", w.text());
    let panel = w.focused().raw();
    super::click(w.cx, &format!("{panel}.send"));
    assert_eq!(w.asked().sent.len(), 2, "the button sends");

    send_key(&mut w, "enter");
    w.typed("three");
    w.keys("enter");
    assert_eq!(w.asked().sent[2].text, "three");
}
