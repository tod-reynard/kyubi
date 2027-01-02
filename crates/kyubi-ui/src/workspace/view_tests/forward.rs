// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of forwarding a message (`forward.rs`, D252): from a
//! timeline, a thread and an event panel, by key and by the message's menu,
//! into a room of the same and of another account. A text ends as a draft
//! and a file in the attachment review, and no account is asked to send
//! anything.

use std::sync::{Arc, Mutex, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::attachment::NameMode;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command, SendError};
use kyubi_matrix::account::downloads::{FileKey, NotFetched, ReceivedFile, SentFile};
use kyubi_matrix::account::drafts::{Draft, DraftCommand, DraftPlace, Drafts};
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo};
use kyubi_matrix::account::room_settings::{LookupFor, RoomSettingValues};
use kyubi_matrix::account::rows::{
    FileKind, Membership, RoomKey, RowContent, RowFile, RowKey, RowPool, Shield, TimelineRow,
    UserKey,
};
use kyubi_matrix::account::same_file::{Said, SameFile, SameFileAsk, SameReview};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::events::room::message::FileInfo;
use tokio::sync::oneshot;

use super::super::attachment_review::ReviewSnap;
use super::super::context_menu_tests::{drawn, pick, right_click};
use super::super::read_only::REFUSED;
use super::super::send_as::PendingSend;
use super::super::tasks::phase_name;
use super::super::{PanelKind, Workspace};
use super::rich::{draw, html_row, status};
use super::{draft, feed, message_row, type_and_send, workspace_of};
use crate::palette::Listing;
use crate::views::ViewKind;
use crate::workspace::forward_actions::Forward;
use crate::workspace::switcher::{Destination, How};

/// A file asked for, the room it is shown in, and who waits for it.
type Fetch = (FileKey, RoomKey, Done<ReceivedFile, NotFetched>);
type Done<T, E> = oneshot::Sender<Result<T, E>>;

/// What an account's fake actor was asked for.
#[derive(Default)]
struct Asked {
    files: Vec<Fetch>,
    /// What it was asked about files that may go as they are, where it does
    /// not say no at once.
    weighs: bool,
    same: Vec<SameFileAsk>,
    /// The items it was to forget, and the one it was to send last.
    discarded: Vec<u64>,
    item: Option<(u64, Option<String>)>,
    /// The sizes of the files it was to prepare, with their names and room.
    prepared: Vec<(RoomKey, usize, String)>,
    /// Whether it holds back what its store has for the drafts, and who
    /// waits for that.
    holds_drafts: bool,
    drafts: Option<oneshot::Sender<Option<Drafts>>>,
    /// The texts it was to send.
    texts: Vec<String>,
    /// How often it was to send something.
    sends: usize,
    /// The answers it owes to a sent text.
    owed: Vec<Done<(), SendError>>,
}

type Log = Arc<Mutex<Asked>>;

struct Recording {
    acct: AcctId,
    asked: Log,
}

impl AccountHandle for Recording {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::FetchFile { file, room, done } => asked.files.push((file, room, done)),
            Command::PrepareAttachment {
                room, attachment, ..
            } => asked
                .prepared
                .push((room, attachment.bytes.len(), attachment.name)),
            Command::SendText { body, done, .. } => {
                asked.sends += 1;
                asked.texts.push(body.text);
                asked.owed.push(done);
            }
            Command::Drafts(DraftCommand::Load { done }) if asked.holds_drafts => {
                asked.drafts = Some(done);
            }
            Command::SameFile(ask) if asked.weighs => asked.same.push(ask),
            Command::DiscardAttachment { item } => asked.discarded.push(item),
            Command::SendAttachment { send, .. } => {
                asked.sends += 1;
                asked.item = Some((send.item, send.caption));
            }
            Command::SendReply { .. } => asked.sends += 1,
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

struct Two<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    logs: [Log; 2],
}

/// Two accounts. The first is in rooms 1 `general`, 2 `lake` and is invited
/// to room 3 `lakeside`; the second is in rooms 1 `harbour` and 4 `lake
/// house`. The first's room 1 is open with `rows`, the last selected.
fn two(cx: &mut TestAppContext, rows: Vec<TimelineRow>) -> Two<'_> {
    let logs = [Log::default(), Log::default()];
    let handles = logs
        .iter()
        .map(|log| -> Arc<dyn AccountHandle> {
            Arc::new(Recording {
                acct: AcctId::new_random(),
                asked: Arc::clone(log),
            })
        })
        .collect();
    let (workspace, cx) = workspace_of(cx, handles);
    // A room's settings are read once modules are there (GT-17).
    cx.update(|_, cx| crate::features::install(Modules::collect(), cx));
    let selected = rows.last().map(|row| row.key);
    workspace.update_in(cx, |ws, window, cx| {
        let mut room = |account: usize, key: u64, name: &str, membership| {
            let rooms = &mut ws.accounts[account].rooms;
            let mut entry = rooms[0].clone();
            entry.room = RoomKey(key);
            entry.name = name.to_owned();
            entry.membership = membership;
            rooms.push_back(entry);
        };
        room(0, 2, "lake", Membership::Joined);
        room(0, 3, "lakeside", Membership::Invited);
        room(1, 4, "lake house", Membership::Joined);
        ws.accounts[1].rooms[0].name = "harbour".to_owned();
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let values = rows.into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    let mut two = Two {
        workspace,
        cx,
        logs,
    };
    two.list();
    if let Some(key) = selected {
        two.select(key.0);
    }
    two
}

impl Two<'_> {
    fn settle(&mut self) {
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    /// Gives the keys to the focused panel's list, not its composer.
    fn list(&mut self) {
        self.workspace.update_in(self.cx, Workspace::sync_focus);
        self.settle();
    }

    fn select(&mut self, row: u64) {
        let panel = self.focused();
        self.workspace.update(self.cx, |ws, cx| {
            ws.select_message(panel, RowKey(row));
            cx.notify();
        });
        self.settle();
    }

    fn focused(&mut self) -> PanelId {
        let ws = &self.workspace;
        ws.read_with(self.cx, |ws, _| ws.layout.focused_panel())
    }

    /// Whether there is still a panel `panel`.
    fn shown(&mut self, panel: PanelId) -> bool {
        let ws = &self.workspace;
        ws.read_with(self.cx, |ws, _| ws.layout.panels().contains(&panel))
    }

    /// The account and room the focused timeline shows.
    fn room(&mut self) -> Option<(usize, u64)> {
        self.workspace.read_with(self.cx, |ws, _| {
            match ws.panel_kind(ws.layout.focused_panel()) {
                PanelKind::Timeline(account, room) => Some((account, room.0)),
                _ => None,
            }
        })
    }

    fn draft(&mut self) -> String {
        let panel = self.focused();
        draft(&self.workspace, self.cx, panel, false)
    }

    fn status(&mut self) -> String {
        status(&self.workspace, self.cx).unwrap_or_default()
    }

    /// The rooms the open palette lists; none where it lists none to
    /// forward to.
    fn listed(&mut self) -> Vec<String> {
        self.workspace.read_with(self.cx, |ws, cx| {
            let palette = ws.palette.as_ref().map(|palette| palette.read(cx));
            palette
                .filter(|palette| palette.listing() == Listing::Forward)
                .map_or_else(Vec::new, |palette| palette.place_labels(ws))
        })
    }

    /// Asks for a room and goes to the first that `query` finds.
    fn forward(&mut self, query: &str) {
        self.keys("g f");
        assert!(!self.listed().is_empty(), "{}", self.status());
        self.choose(query);
    }

    /// Types `query` and goes to the first, whose settings are then read
    /// where they were not.
    fn choose(&mut self, query: &str) {
        self.cx.simulate_input(query);
        self.settle();
        self.keys("enter");
        if self.status().starts_with("Reading the room's settings")
            && let Some((account, room)) = self.room()
        {
            self.markdown(account, room, true);
        }
    }

    fn log<T>(&self, account: usize, read: impl FnOnce(&mut Asked) -> T) -> T {
        let log = &self.logs[account];
        read(&mut log.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Goes to a room as a press on it in the navigator does.
    fn go(&mut self, account: usize, room: u64) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let to = Destination::Room(account, RoomKey(room));
            ws.go_to(to, How::Here, window, cx);
        });
        self.settle();
    }

    /// Opens the navigator, whose rooms open in one preview that each next
    /// one takes.
    fn navigator(&mut self) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            ws.open_view(ViewKind::Navigator, window, cx);
        });
        self.settle();
    }

    /// Has the first account's room 1 in the preview the next room takes,
    /// in place of its own tab, and gives that panel.
    fn go_as_preview(&mut self) -> PanelId {
        self.go(0, 1);
        self.cx.dispatch_action(crate::actions::Close);
        self.settle();
        self.go(0, 1);
        self.focused()
    }

    /// `g f`, `query` and `enter`, with the room's settings not read yet.
    fn forward_and_wait(&mut self, query: &str) {
        self.keys("g f");
        self.cx.simulate_input(query);
        self.keys("enter");
        assert!(self.status().contains("settings"), "{}", self.status());
    }

    fn sends(&self) -> usize {
        self.log(0, |a| a.sends) + self.log(1, |a| a.sends)
    }

    /// Answers the last file account `account` was asked for.
    fn answer(&mut self, account: usize, answer: Result<ReceivedFile, NotFetched>) {
        let (.., done) = self
            .log(account, |a| a.files.pop())
            .expect("a file was asked for");
        done.send(answer).expect("somebody waits for it");
        self.settle();
    }

    /// Answers the last question whether a file may go as it is with yes, and
    /// gives the number of the file under review.
    fn may_go(&mut self, account: usize) -> u64 {
        let ask = self.log(account, |a| a.same.pop()).expect("it was asked");
        let acct = self
            .workspace
            .read_with(self.cx, |ws, _| ws.accounts[account].handle.acct());
        let review = same(acct, "notes.txt");
        let item = review.file.item();
        ask.done.send(Some(review)).expect("somebody waits for it");
        self.settle();
        item
    }

    /// The focused panel's review.
    fn review(&mut self) -> Option<ReviewSnap> {
        let panel = self.focused().raw();
        let ws = &self.workspace;
        ws.read_with(self.cx, |ws, cx| ws.review_snap(panel, cx))
    }

    /// The caption field's text of the focused panel's review.
    fn caption(&mut self) -> Option<String> {
        let panel = self.focused().raw();
        self.workspace.read_with(self.cx, |ws, cx| {
            let review = ws.review_dialogs.dialogs.get(&panel)?;
            Some(review.caption.read(cx).value().to_string())
        })
    }

    /// Answers the settings of `room` of `account`, as its actor does once
    /// the room is open.
    fn markdown(&mut self, account: usize, room: u64, on: bool) {
        self.setting(account, room, "writing.composer.markdown", on);
    }

    /// The same for the setting `key`.
    fn setting(&mut self, account: usize, room: u64, key: &str, on: bool) {
        self.workspace.update(self.cx, |ws, cx| {
            let values = || RoomSettingValues(vec![(key.to_owned(), Some(on.into()))]);
            let event = AccountEvent::RoomSettings {
                room: RoomKey(room),
                values: values(),
                in_thread: values(),
            };
            ws.account_event(account, event, cx);
        });
        self.settle();
    }
}

/// The first account's room 1 again, its list with the keys and row `row`
/// selected.
fn back(two: &mut Two<'_>, row: u64) {
    two.go(0, 1);
    two.list();
    two.select(row);
}

/// A text message.
pub(super) fn text(key: u64, body: &str) -> TimelineRow {
    let mut row = html_row(key, body, "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
    }
    row
}

/// A message with a file, whose key is its row's. `caption` is its text.
pub(super) fn file(key: u64, name: &str, caption: Option<&str>, html: Option<&str>) -> TimelineRow {
    let mut row = text(key, caption.unwrap_or(name));
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.caption_html = html.map(Arc::from);
        source.file = Some(RowFile {
            file: FileKey(key),
            kind: FileKind::File,
            name: Arc::from(name),
            bytes: Some(3),
            length: None,
            captioned: caption.is_some(),
            text: kyubi_core::text_file::text_claim(name, ""),
            drawing: None,
        });
    }
    row
}

/// What an account answers where its file may go as it is.
pub(super) fn same(acct: AcctId, name: &str) -> SameReview {
    let sealed = serde_json::json!({ "file": {
        "url": "mxc://hs.test/a",
        "v": "v2",
        "key": {
            "kty": "oct", "alg": "A256CTR", "ext": true, "key_ops": ["decrypt", "encrypt"],
            "k": "qcHVMSgYg-71CauWBezXI5qkaRb0LuIy-Wx5kIaHMIA",
        },
        "iv": "X85+XgHN+HEAAAAAAAAAAA",
        "hashes": { "sha256": "5qG4fFnbbVdlAB1Q72JDKwCagV6Dbkx9uds4rSak37c" },
    } });
    let mut info = FileInfo::new();
    info.mimetype = Some("text/plain".to_owned());
    let file = SentFile {
        source: serde_json::from_value(sealed).expect("an encrypted file"),
        name: name.to_owned(),
        bytes: Some(3),
        pending: false,
        own: false,
        picture: false,
        said: Some(Said::File(info)),
    };
    SameReview {
        file: SameFile::new(acct, RoomKey(1), Arc::new(file)).expect("a media message"),
        filename_mode: NameMode::Hash,
        drawn: None,
    }
}

fn received() -> ReceivedFile {
    ReceivedFile::new(b"abc".to_vec(), "notes.txt")
}

/// `g f` lists the rooms the accounts are in, of both accounts, and neither
/// the one invited to nor a view. The chosen one opens with the text as its
/// draft, where typing goes on, and nothing is sent.
#[gpui::test]
fn a_text_waits_as_a_draft_in_the_chosen_room(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "see you at six")]);
    two.keys("g f");
    let mut listed = two.listed();
    listed.sort();
    assert_eq!(listed.len(), 4, "{listed:?}");
    assert!(listed.iter().all(|l| !l.contains("lakeside")), "{listed:?}");
    two.keys("escape");
    assert_eq!(two.listed(), Vec::<String>::new());
    assert_eq!(two.room(), Some((0, 1)));

    two.forward("lake house");
    assert_eq!(two.room(), Some((1, 4)), "a room of the other account");
    assert_eq!(two.draft(), "see you at six");
    two.cx.simulate_input("!");
    two.settle();
    assert_eq!(two.draft(), "see you at six!");
    assert_eq!(two.sends(), 0, "the user sends it");
    let preview = two.workspace.read_with(two.cx, |ws, _| {
        ws.layout.is_preview(ws.layout.focused_panel())
    });
    assert!(!preview, "a draft keeps the panel (D99)");
}

/// The text goes behind a draft that is there, and one that begins the
/// draft is no command: `enter` sends it as it was written.
#[gpui::test]
fn a_text_keeps_the_draft_and_is_no_command(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "/topic is a command")]);
    two.forward("general");
    assert_eq!(two.draft(), "//topic is a command");
    two.list();
    two.select(5);
    two.forward("general");
    assert_eq!(
        two.draft(),
        "//topic is a command\n\n/topic is a command",
        "behind a draft it begins nothing"
    );
    two.keys("enter");
    let sent = two.log(0, |a| a.texts.clone());
    assert_eq!(sent, ["/topic is a command\n\n/topic is a command"]);
}

/// Formatting becomes the Markdown the chosen room's composer reads, which
/// is known once the room's settings are read. A spoiler stays one there,
/// and is not written where the composer reads no Markdown (ME-4).
#[gpui::test]
fn a_spoiler_is_not_shown_by_forwarding_it(cx: &mut TestAppContext) {
    let html = "the end: <span data-mx-spoiler=\"\">rain</span>";
    let mut two = two(cx, vec![html_row(5, "the end: [Spoiler]", html)]);
    for (query, place, reads) in [("lake", (0, 2), false), ("lake house", (1, 4), true)] {
        two.keys("g f");
        two.cx.simulate_input(query);
        two.keys("enter");
        assert_eq!(two.room(), Some(place));
        assert!(two.status().contains("settings"), "{}", two.status());
        assert_eq!(two.draft(), "", "nothing before they are read");
        // Another room's settings are not the ones it waits for.
        two.markdown(0, 1, !reads);
        assert_eq!(two.draft(), "");
        two.markdown(place.0, place.1, reads);
        if reads {
            assert_eq!(two.draft(), "the end: ||rain||");
        } else {
            assert!(two.status().contains("hides text"), "{}", two.status());
            assert_eq!(two.draft(), "");
        }
        let first = two.workspace.clone();
        first.update_in(two.cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        two.list();
        two.select(5);
    }

    // The room is gone before its settings are there.
    two.keys("g f");
    two.cx.simulate_input("harbour");
    two.keys("enter");
    two.cx.dispatch_action(crate::actions::Close);
    two.settle();
    two.markdown(1, 1, true);
    assert_ne!(two.room(), Some((1, 1)));
    assert_eq!(two.draft(), "");
}

/// A text waits for the stored draft of the room it goes to, and goes behind
/// it: neither takes the other's place, and whom the draft mentions stays
/// mentioned (D412).
#[gpui::test]
fn a_text_goes_behind_a_stored_draft(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "see you at six")]);
    two.log(1, |a| a.holds_drafts = true);
    two.keys("g f");
    two.cx.simulate_input("lake house");
    two.keys("enter");
    two.markdown(1, 4, true);
    assert_eq!(two.draft(), "", "the store has not answered");
    let stored = DraftText {
        text: "ask @Carol ".to_owned(),
        mentions: vec![DraftMention {
            range: 4..10,
            to: MentionTo::User(UserKey(7)),
        }],
        ..DraftText::default()
    };
    let place = DraftPlace {
        room: RoomKey(4),
        thread: None,
    };
    let draft = Draft {
        text: stored.clone(),
        ..Draft::default()
    };
    let done = two.log(1, |a| a.drafts.take());
    let done = done.expect("the store is asked");
    done.send(Some(vec![(place, draft)])).expect("it waits");
    two.settle();
    assert_eq!(two.draft(), "ask @Carol\n\nsee you at six");
    let panel = two.focused().raw();
    let now = two.workspace.read_with(two.cx, |ws, cx| {
        ws.draft_in(&ws.composers[&panel], 1, cx).mentions
    });
    assert_eq!(now, stored.mentions);
}

/// Whom the message mentioned is a link in the copy and no mention, so that
/// forwarding calls nobody.
#[gpui::test]
fn a_forwarded_mention_calls_nobody(cx: &mut TestAppContext) {
    let html = "ask <a href=\"https://matrix.to/#/@carol:example.org\">Carol</a>";
    let mut two = two(cx, vec![html_row(5, "ask Carol", html)]);
    two.forward("lake house");
    assert_eq!(
        two.draft(),
        "ask [Carol](https://matrix.to/#/@carol:example.org)"
    );
    let panel = two.focused().raw();
    let now = two.workspace.read_with(two.cx, |ws, cx| {
        ws.draft_in(&ws.composers[&panel], 1, cx).mentions
    });
    assert_eq!(now, []);
}

/// What another account of the profile read for this one, and what nobody
/// could read, is refused before a room is asked for. So is a message whose
/// text may be a file's name.
#[gpui::test]
fn what_the_account_did_not_read_is_refused(cx: &mut TestAppContext) {
    let mut pooled = message_row(3, false);
    pooled.pool = Some(RowPool::Shown {
        by: AcctId::new_random(),
        room: RoomKey(1),
        shield: Shield::None,
    });
    let mut unread = text(4, "");
    unread.content = RowContent::Undecryptable;
    let mut two = two(cx, vec![pooled, unread, message_row(5, false)]);
    for (row, says) in [
        (3, "another of your accounts"),
        (4, "cannot be forwarded"),
        (5, "cannot be forwarded"),
    ] {
        two.select(row);
        two.keys("g f");
        assert_eq!(two.listed(), Vec::<String>::new(), "row {row}");
        assert!(two.status().contains(says), "{}", two.status());
        let offered = two.workspace.read_with(two.cx, |ws, _| ws.offers_forward());
        assert!(!offered, "row {row} is not offered in the palette");
    }
}

/// The message is read when the room is chosen: one deleted meanwhile is
/// not forwarded, and rows that came meanwhile do not change which one is.
#[gpui::test]
fn the_message_is_read_when_the_room_is_chosen(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "first")]);
    two.keys("g f");
    let earlier = VectorDiff::PushFront {
        value: text(4, "earlier"),
    };
    feed(&two.workspace, two.cx, vec![earlier]);
    two.choose("lake house");
    assert_eq!(two.draft(), "first");

    let first = two.workspace.clone();
    first.update_in(two.cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    two.list();
    two.select(5);
    two.keys("g f");
    feed(&two.workspace, two.cx, vec![VectorDiff::PopBack]);
    two.keys("enter");
    assert!(two.status().contains("is gone"), "{}", two.status());
    assert_eq!(two.room(), Some((0, 1)));
}

/// A text never joins an edit, nor a message that is on its way (ME-12).
#[gpui::test]
fn a_text_does_not_join_an_edit_or_a_message_on_its_way(cx: &mut TestAppContext) {
    let mut mine = text(5, "mine");
    mine.own = true;
    if let Some(source) = mine.source.as_mut().and_then(Arc::get_mut) {
        source.replaces = kyubi_matrix::account::edits::Replaces::Text;
    }
    let mut two = two(cx, vec![text(4, "forward me"), mine]);
    two.keys("e");
    assert_eq!(two.draft(), "mine", "an edit is open");
    two.list();
    two.select(4);
    two.forward("general");
    assert!(two.status().contains("you are editing"), "{}", two.status());
    assert_eq!(two.draft(), "mine");
    two.keys("escape");
    assert_eq!(two.draft(), "");

    let panel = two.focused();
    type_and_send(&two.workspace, two.cx, panel, false, "on its way");
    assert_eq!(two.sends(), 1);
    two.list();
    two.select(4);
    two.forward("general");
    assert!(
        two.status().contains("still being sent"),
        "{}",
        two.status()
    );
    assert_eq!(two.draft(), "on its way");

    // A text that waits for the user's answer is in the composer as well; a
    // reaction that waits is not.
    let answer = two.log(0, |a| a.owed.pop()).expect("the send waits");
    answer.send(Ok(())).expect("the send waits");
    two.settle();
    for (pending, taken) in [
        (
            PendingSend::Text {
                body: "asked".into(),
                reply: None,
            },
            false,
        ),
        (
            PendingSend::Module {
                kind: "poll",
                held: std::rc::Rc::default(),
            },
            true,
        ),
    ] {
        two.workspace.update(two.cx, |ws, _| {
            let ui = ws.timeline_ui.entry(panel.raw()).or_default();
            ui.send_confirm = Some(pending);
        });
        two.cx.dispatch_action(Forward);
        two.settle();
        two.choose("general");
        assert_eq!(two.draft() == "forward me", taken, "{}", two.status());
    }
}

/// A file is fetched by the account it is shown to and opens in the review
/// of the chosen room's panel, under that room's account, with its caption.
/// Nothing is sent, and the caption has the keys.
#[gpui::test]
fn a_file_opens_in_the_review_of_the_chosen_room(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", Some("for you"), None)]);
    two.forward("lake house");
    assert_eq!(two.room(), Some((1, 4)));
    assert_eq!(two.caption(), None, "the file is not there yet");
    let of = two.log(0, |a| {
        a.files.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>()
    });
    assert_eq!(of, [(FileKey(5), RoomKey(1))]);
    assert_eq!(two.log(1, |a| a.files.len()), 0);

    two.answer(0, Ok(received()));
    assert_eq!(two.caption().as_deref(), Some("for you"));
    let prepared = two.log(1, |a| a.prepared.clone());
    assert_eq!(prepared, [(RoomKey(4), 3, "notes.txt".to_owned())]);
    assert_eq!(two.status(), "", "nothing is left to say");
    two.cx.simulate_input("!");
    two.settle();
    assert_eq!(two.caption().as_deref(), Some("for you!"));
    assert_eq!((two.sends(), two.draft()), (0, String::new()));

    // Another cannot take the review's place, and its file is not fetched.
    let first = two.workspace.clone();
    first.update_in(two.cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    two.list();
    two.select(5);
    two.forward("lake house");
    assert!(two.status().contains("under review"), "{}", two.status());
    assert_eq!(two.log(0, |a| a.files.len()), 0);
    assert_eq!(two.caption().as_deref(), Some("for you!"));
}

/// The fetch is a task of the account that fetches. It can be cancelled
/// there, and then no review opens; a second file takes its place. What is
/// over leaves the list, as a file that is saved does.
#[gpui::test]
fn a_fetched_file_is_among_the_tasks(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", None, None)]);
    let source = two.focused();
    let again = |two: &mut Two<'_>| {
        two.workspace.update_in(two.cx, |ws, window, cx| {
            ws.activate_panel(source.raw(), window, cx);
        });
        two.list();
        two.select(5);
        two.forward("lake house");
    };
    let tasks = |two: &mut Two<'_>| {
        two.workspace.read_with(two.cx, |ws, _| {
            let tasks = ws.tasks.all();
            tasks
                .map(|(_, task)| {
                    (
                        task.account(),
                        ws.task_title(task),
                        phase_name(task.phase()),
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let one = |phase: &'static str| (Some(0), "Fetch notes.txt to forward it".to_owned(), phase);
    again(&mut two);
    assert_eq!(tasks(&mut two), [one("running")]);

    // A second one is fetched instead, and only that one opens.
    again(&mut two);
    assert_eq!(two.log(0, |a| a.files.len()), 2);
    assert_eq!(tasks(&mut two), [one("running")]);
    two.answer(0, Ok(received()));
    assert_eq!(two.caption().as_deref(), Some(""));
    assert_eq!(tasks(&mut two), []);
    two.keys("escape");

    again(&mut two);
    let listed = two.workspace.read_with(two.cx, |ws, _| {
        ws.tasks
            .all()
            .next_back()
            .map(|(id, _)| id)
            .expect("listed")
    });
    two.workspace
        .update(two.cx, |ws, cx| ws.end_task(listed, cx));
    two.settle();
    assert!(two.status().contains("no longer"), "{}", two.status());
    assert_eq!(tasks(&mut two), []);
    let (.., done) = two.log(0, |a| a.files.pop()).expect("it was asked for");
    assert!(done.send(Ok(received())).is_err(), "nobody waits for it");
    two.settle();
    assert_eq!(two.caption(), None);

    again(&mut two);
    two.answer(0, Err(NotFetched::Held));
    assert!(two.status().contains("settings hold"), "{}", two.status());
    assert_eq!(tasks(&mut two), []);
}

/// A file without a caption has an empty field, never its name; one whose
/// caption hides something goes nowhere, whatever the room's composer
/// reads, since a caption is sent as it stands.
#[gpui::test]
fn a_files_name_is_no_caption(cx: &mut TestAppContext) {
    let html = "<span data-mx-spoiler=\"\">rain</span>";
    let hidden = file(4, "end.txt", Some("[Spoiler]"), Some(html));
    let mut two = two(cx, vec![hidden, file(5, "notes.txt", None, None)]);
    two.forward("lake house");
    two.answer(0, Ok(received()));
    assert_eq!(two.caption().as_deref(), Some(""));

    two.keys("escape");

    // That room's composer reads Markdown, and would hide it again.
    two.markdown(1, 4, true);
    let reads = two.workspace.read_with(two.cx, |ws, _| {
        ws.features
            .composer_markdown(1, RoomKey(4), LookupFor::Room)
    });
    assert!(reads);
    back(&mut two, 4);
    two.forward("lake house");
    assert!(two.status().contains("hides text"), "{}", two.status());
    assert_eq!(two.log(0, |a| a.files.len()), 0);
}

/// While the file is fetched the user goes on: the review that opens then
/// does not take the keys from another panel, and has them once its panel is
/// focused again. A panel that is gone, a review opened meanwhile and a
/// fetch that failed each say so.
#[gpui::test]
fn what_changes_while_a_file_is_fetched(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", None, None)]);
    let source = two.focused();
    let again = |two: &mut Two<'_>| {
        two.workspace.update_in(two.cx, |ws, window, cx| {
            ws.activate_panel(source.raw(), window, cx);
        });
        two.list();
        two.select(5);
        two.forward("lake house");
        two.focused()
    };
    let target = again(&mut two);
    two.workspace.update_in(two.cx, |ws, window, cx| {
        ws.activate_panel(source.raw(), window, cx);
        ws.focus_composer(window, cx);
    });
    two.settle();
    two.answer(0, Ok(received()));
    two.cx.simulate_input("elsewhere");
    two.settle();
    assert_eq!(two.focused(), source);
    assert_eq!(two.draft(), "elsewhere");
    two.workspace.update_in(two.cx, |ws, window, cx| {
        ws.activate_panel(target.raw(), window, cx);
    });
    two.settle();
    two.cx.simulate_input("here");
    two.settle();
    assert_eq!(two.caption().as_deref(), Some("here"));
    two.keys("escape");
    assert_eq!(two.caption(), None);

    assert_eq!(again(&mut two), target);
    two.answer(0, Err(NotFetched::Held));
    assert!(two.status().contains("settings hold"), "{}", two.status());
    assert_eq!(two.caption(), None);

    assert_eq!(again(&mut two), target);
    two.workspace.update_in(two.cx, |ws, window, cx| {
        ws.open_review(target.raw(), vec![1], "mine.txt".into(), window, cx);
    });
    two.settle();
    two.cx.simulate_input("mine");
    two.answer(0, Ok(received()));
    assert!(two.status().contains("under review"), "{}", two.status());
    assert_eq!(two.caption().as_deref(), Some("mine"));
    two.keys("escape");

    assert_eq!(again(&mut two), target);
    two.cx.dispatch_action(crate::actions::Close);
    two.settle();
    assert_ne!(two.focused(), target, "closed");
    two.answer(0, Ok(received()));
    assert!(two.status().contains("no longer open"), "{}", two.status());
}

/// A thread and an event panel forward as a timeline does, and so does the
/// message's menu.
#[gpui::test]
fn every_panel_of_messages_forwards(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "by the menu")]);
    let at = drawn(two.cx, "kyubi.panel.timeline.", ".row.5");
    right_click(two.cx, at);
    pick(two.cx, "forward");
    assert_eq!(two.listed().len(), 4);
    two.choose("lake house");
    assert_eq!(two.draft(), "by the menu");

    let values: eyeball_im::Vector<_> = [text(6, "in a thread")].into_iter().collect();
    two.workspace.update_in(two.cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(9), window, cx);
        let event = ThreadEvent::Timeline {
            room: RoomKey(1),
            thread: ThreadKey(9),
            diffs: vec![VectorDiff::Reset { values }],
        };
        ws.threads.apply(0, event);
        cx.notify();
    });
    two.list();
    two.select(6);
    two.forward("lake house");
    assert_eq!(two.draft(), "by the menu\n\nin a thread");

    two.workspace.update_in(two.cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        let target = FocusTarget::Thread(ThreadKey(9));
        ws.open_focused(from, 0, RoomKey(1), target, window, cx);
    });
    two.cx.run_until_parked();
    let rows = vec![text(7, "an event")];
    super::panel_links::event_rows(&two.workspace, two.cx, 0, rows);
    two.list();
    two.select(7);
    two.forward("lake house");
    assert_eq!(two.draft(), "by the menu\n\nin a thread\n\nan event");
    assert_eq!(two.sends(), 0);
}

/// A draft that would take the text into a code block of its own would show
/// what the text hides, so the text stays out (D252). Behind another draft
/// it goes on hiding it.
#[gpui::test]
fn a_draft_does_not_undo_what_the_text_hides(cx: &mut TestAppContext) {
    let html = "the end: <span data-mx-spoiler=\"\">rain</span>";
    let mut two = two(cx, vec![html_row(5, "the end: [Spoiler]", html)]);
    two.go(1, 4);
    two.markdown(1, 4, true);
    for (before, taken) in [("```\ncode", false), ("look:", true)] {
        let panel = two.focused().raw();
        two.workspace.update_in(two.cx, |ws, window, cx| {
            let composer = ws.composers.get(&panel).expect("its composer").clone();
            composer.update(cx, |state, cx| state.set_value(before, window, cx));
        });
        back(&mut two, 5);
        two.forward("lake house");
        if taken {
            assert_eq!(two.draft(), "look:\n\nthe end: ||rain||");
        } else {
            assert_eq!(two.draft(), before);
            assert!(
                two.status().contains("behind the draft"),
                "{}",
                two.status()
            );
        }
    }
}

/// A caption keeps its lines.
#[gpui::test]
fn a_caption_of_two_lines_stays_one(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", Some("one\ntwo"), None)]);
    two.forward("lake house");
    two.answer(0, Ok(received()));
    assert_eq!(two.caption().as_deref(), Some("one\ntwo"));
}

/// While a text waits for the settings of its room, another room takes the
/// place of the preview it was going to: the text goes nowhere.
#[gpui::test]
fn a_text_does_not_go_to_the_room_shown_instead(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "for the lake house")]);
    two.navigator();
    back(&mut two, 5);
    two.forward_and_wait("lake house");
    let panel = two.focused();
    two.go(1, 1);
    assert_eq!((two.shown(panel), two.room()), (false, Some((1, 1))));
    two.markdown(1, 1, true);
    assert_eq!(two.draft(), "");
    assert!(two.status().contains("no longer open"), "{}", two.status());
    two.go(1, 4);
    two.markdown(1, 4, true);
    assert_eq!(two.draft(), "", "nor when the room is back");
}

/// A message sent while the text waits is in its way like one sent before
/// (ME-12), and the text of another forward is not.
#[gpui::test]
fn a_waiting_text_asks_again_before_it_is_placed(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "forward me")]);
    two.forward_and_wait("lake house");
    let panel = two.focused();
    type_and_send(&two.workspace, two.cx, panel, false, "on its way");
    assert_eq!(two.sends(), 1);
    two.markdown(1, 4, true);
    assert_eq!(two.draft(), "on its way");
    let status = two.status();
    assert!(status.contains("still being sent"), "{status}");
}

/// Another account's room is shown in place of the message's by the time a
/// room is chosen, with a row of the same number: that row is not the
/// message.
#[gpui::test]
fn another_rooms_row_is_not_the_message(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "chosen")]);
    two.navigator();
    let source = two.go_as_preview();
    two.list();
    two.select(5);
    two.keys("g f");
    two.workspace.update_in(two.cx, |ws, window, cx| {
        let to = Destination::Room(1, RoomKey(1));
        ws.go_to(to, How::Here, window, cx);
        let values = [text(5, "not chosen")].into_iter().collect();
        let event = AccountEvent::Timeline {
            room: RoomKey(1),
            diffs: vec![VectorDiff::Reset { values }],
            carried: Vec::new(),
        };
        ws.account_event(1, event, cx);
    });
    two.settle();
    assert_eq!((two.shown(source), two.room()), (false, Some((1, 1))));
    two.workspace.update_in(two.cx, |ws, window, cx| {
        let to = Destination::Room(1, RoomKey(4));
        ws.forward_to(to, How::Here, window, cx);
    });
    two.settle();
    assert!(two.status().contains("is gone"), "{}", two.status());
    assert_eq!(two.draft(), "");
}

/// A room left while the list was open takes nothing, and neither does the
/// room that has the focus instead.
#[gpui::test]
fn a_room_that_is_gone_takes_nothing(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(5, "forward me")]);
    two.keys("g f");
    two.cx.simulate_input("lake house");
    two.workspace.update(two.cx, |ws, _| {
        ws.accounts[1]
            .rooms
            .retain(|entry| entry.room != RoomKey(4));
    });
    two.keys("enter");
    assert_eq!(two.room(), Some((0, 1)));
    assert_eq!(two.draft(), "");
    assert!(two.status().contains("gone"), "{}", two.status());
}

/// What waits, or is being fetched, is given up with the account it comes
/// from, and a text with the account it goes to.
#[gpui::test]
fn a_removed_account_forwards_nothing(cx: &mut TestAppContext) {
    let rows = vec![file(4, "notes.txt", None, None), text(5, "forward me")];
    let mut two = two(cx, rows);
    let waits = |two: &mut Two<'_>| {
        two.workspace
            .read_with(two.cx, |ws, _| ws.forwards.on_its_way())
    };
    two.forward_and_wait("harbour");
    assert_eq!(waits(&mut two), (false, true));
    two.workspace
        .update(two.cx, |ws, cx| ws.account_removed(1, cx));
    assert_eq!(waits(&mut two), (false, false), "the account it goes to");
}

/// The same for the account it comes from.
#[gpui::test]
fn a_removed_accounts_messages_go_nowhere(cx: &mut TestAppContext) {
    let rows = vec![file(4, "notes.txt", None, None), text(5, "forward me")];
    let mut two = two(cx, rows);
    two.forward_and_wait("harbour");
    back(&mut two, 4);
    two.forward("lake house");
    let waits = |two: &mut Two<'_>| {
        two.workspace
            .read_with(two.cx, |ws, _| ws.forwards.on_its_way())
    };
    assert_eq!(
        waits(&mut two),
        (true, true),
        "neither takes the other's place"
    );
    two.workspace
        .update(two.cx, |ws, cx| ws.account_removed(0, cx));
    assert_eq!(waits(&mut two), (false, false));
    two.markdown(1, 1, true);
    two.go(1, 1);
    assert_eq!(two.draft(), "");
}

/// Nothing is forwarded into a room the account only reads (D350), whether
/// that is known when the room is chosen, once its settings are read, or
/// once the file is there.
#[gpui::test]
fn a_read_only_room_takes_no_forward(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![text(4, "hello"), file(5, "notes.txt", None, None)]);
    let read_only = "writing.composer.read_only";
    two.forward("lake house");
    two.setting(1, 4, read_only, true);
    two.answer(0, Ok(received()));
    assert_eq!((two.status().as_str(), two.caption()), (REFUSED, None));

    for row in [4, 5] {
        back(&mut two, row);
        two.forward("lake house");
        assert_eq!(two.room(), Some((1, 4)));
        assert_eq!(two.status(), REFUSED, "row {row}");
    }
    assert_eq!(two.log(0, |a| a.files.len()), 0);
    assert_eq!((two.sends(), two.draft()), (0, String::new()));
}

/// Where the account says that the file may go as it is, its review opens
/// without fetching it, says so, and sends that file. Its hash is no name it
/// can have, since nobody has its bytes, and no other room is offered, which
/// was not asked about.
#[gpui::test]
fn a_file_that_may_go_as_it_is_is_not_fetched(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", Some("for you"), None)]);
    two.log(0, |a| a.weighs = true);
    two.forward("lake");
    assert_eq!(two.room(), Some((0, 2)));
    let acct = two.log(0, |a| {
        let ask = &a.same[0];
        assert_eq!((ask.file, ask.from), (FileKey(5), RoomKey(1)));
        assert_eq!(ask.to.len(), 1);
        assert_eq!(ask.to[0].1, RoomKey(2));
        ask.to[0].0
    });
    let own = two
        .workspace
        .read_with(two.cx, |ws, _| ws.accounts[0].handle.acct());
    assert_eq!(acct, own);
    assert_eq!(two.review(), None, "the account has not answered");

    let item = two.may_go(0);
    let review = two.review().expect("the review is open");
    assert_eq!((review.stage, review.naming), ("same", "neutral"));
    assert_eq!(review.name.as_deref(), Some("file.txt"));
    assert_eq!(two.caption().as_deref(), Some("for you"));
    let fetched = two.log(0, |a| (a.files.len(), a.prepared.len()));
    assert_eq!(fetched, (0, 0));
    two.keys("alt-3");
    assert_eq!(two.review().expect("open").naming, "neutral");
    two.keys("alt-4");
    assert_eq!(two.review().expect("open").naming, "original");

    two.keys("secondary-shift-enter");
    assert!(two.status().starts_with("Refused"), "{}", two.status());
    assert_eq!(two.sends(), 0);
    two.cx.simulate_input("!");
    two.settle();
    two.keys("enter");
    let sent = two.log(0, |a| a.item.clone());
    assert_eq!(sent, Some((item, Some("for you!".to_owned()))));
}

/// The button, or its key, makes a new copy of it instead: the file is
/// fetched and looked through in the same dialog, which keeps the caption and
/// forgets the received file. One that cannot be fetched changes nothing.
#[gpui::test]
fn a_new_copy_can_be_made_instead(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", Some("for you"), None)]);
    two.log(0, |a| a.weighs = true);
    two.forward("lake");
    let item = two.may_go(0);
    two.keys("alt-m");
    assert_eq!(two.review().expect("open").stage, "fetching");
    two.keys("alt-m");
    two.keys("enter");
    assert_eq!(two.sends(), 0, "not while it is fetched");
    assert_eq!(two.log(0, |a| a.files.len()), 1);
    two.answer(0, Err(NotFetched::Failed));
    assert!(two.status().contains("No new copy"), "{}", two.status());
    assert_eq!(two.review().expect("open").stage, "same");

    super::click(two.cx, ".attachment.copy");
    two.answer(0, Ok(received()));
    // This account answers no step that prepares a file.
    assert_eq!(two.review().expect("open").stage, "failed");
    let prepared = two.log(0, |a| a.prepared.clone());
    assert_eq!(prepared, [(RoomKey(2), 3, "notes.txt".to_owned())]);
    assert_eq!(two.log(0, |a| a.discarded.clone()), [item]);
    assert_eq!(two.caption().as_deref(), Some("for you"));
    two.keys("alt-m");
    assert!(
        two.status().contains("new copy already"),
        "{}",
        two.status()
    );
}

/// The file of a new copy is listed while it is fetched. A cancel there
/// leaves its dialog open, and the end of the dialog ends it.
#[gpui::test]
fn a_file_for_a_new_copy_is_among_the_tasks(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", None, None)]);
    two.log(0, |a| a.weighs = true);
    two.forward("lake");
    let _item = two.may_go(0);
    let listed = |two: &mut Two<'_>| {
        two.workspace.read_with(two.cx, |ws, _| {
            let tasks = ws.tasks.all().map(|(id, task)| (id, ws.task_title(task)));
            tasks.collect::<Vec<_>>()
        })
    };
    assert_eq!(listed(&mut two), []);
    two.keys("alt-m");
    let now = listed(&mut two);
    let (id, title) = now.first().expect("it is fetched");
    assert_eq!(title, "Fetch notes.txt to forward a new copy");
    let id = *id;
    two.workspace.update(two.cx, |ws, cx| ws.end_task(id, cx));
    two.settle();
    assert_eq!(listed(&mut two), []);
    assert_eq!(two.review().expect("open").stage, "same");

    two.keys("alt-m");
    assert_eq!(listed(&mut two).len(), 1);
    two.keys("escape");
    two.settle();
    assert!(two.review().is_none());
    assert_eq!(listed(&mut two), [], "gone with its dialog");
}

/// Nothing else that the dialog can do loses the file, which is not there yet
/// to be processed, and one that turns out to be altered is not sent as it is
/// either.
#[gpui::test]
fn an_altered_file_is_not_sent_as_it_is(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", None, None)]);
    two.log(0, |a| a.weighs = true);
    two.forward("lake");
    let item = two.may_go(0);
    for stage in ["same", "fetching"] {
        for key in ["alt-q", "alt-c", "alt-i", "alt-p", "alt-3", "alt-n"] {
            two.keys(key);
            assert_eq!(two.review().expect("open").stage, stage, "{key}");
        }
        two.keys("alt-q");
        assert!(two.status().contains("new copy first"), "{}", two.status());
        assert_eq!(two.log(0, |a| a.prepared.len()), 0);
        assert!(two.log(0, |a| a.discarded.is_empty()));
        two.keys("alt-m");
    }
    two.answer(0, Err(NotFetched::Altered));
    assert_eq!(two.review().expect("open").stage, "failed");
    assert_eq!(two.log(0, |a| a.discarded.clone()), [item]);
    two.keys("enter");
    two.keys("alt-m");
    assert_eq!(two.sends(), 0);
    assert_eq!(two.log(0, |a| a.files.len()), 0, "nor asked for again");
}

/// The account forgets a file that is kept for a review which does not open
/// any more, and one whose review is closed, also while it is fetched.
#[gpui::test]
fn a_file_without_a_review_is_forgotten(cx: &mut TestAppContext) {
    let mut two = two(cx, vec![file(5, "notes.txt", None, None)]);
    two.log(0, |a| a.weighs = true);
    two.forward("lake");
    two.cx.dispatch_action(crate::actions::Close);
    two.settle();
    let unopened = two.may_go(0);
    assert!(two.status().contains("no longer open"), "{}", two.status());
    back(&mut two, 5);
    two.forward("lake");
    let closed = two.may_go(0);
    two.keys("alt-m");
    two.keys("escape");
    assert_eq!(two.review(), None);
    assert_eq!(two.log(0, |a| a.discarded.clone()), [unopened, closed]);
    let waits = two.log(0, |a| a.files.pop()).expect("it was asked for").2;
    assert!(waits.is_closed(), "nobody waits for the file");
}
