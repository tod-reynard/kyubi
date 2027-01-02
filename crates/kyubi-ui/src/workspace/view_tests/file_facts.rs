// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of what the files of messages give away (`file_facts.rs`,
//! D580 to D582): what the account's actor is asked to look at, what is
//! shown of its answers and to whom, and what the keys and buttons do. Every
//! value here is made up.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, point, px, size};
use kyubi_core::exposure::{CheckOwn, TraceKind, value_shown};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::file_facts::{
    FileAnswer, FileFacts, FileWant, Found, OlderPhotos, OlderPhotosAsk,
};
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::members::{ChatError, ChatOutcome, MembersCommand};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::reach::{OwnAsked, ReachStep};
use kyubi_matrix::account::rows::{
    FileKind, RoomKey, RowFile, RowImage, RowKey, SendState, TimelineRow, UserKey,
};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::file_facts::MediaExposure;
use super::super::file_facts::actions::{
    CheckOlderPhotos, HideWarning, ShowDetails, ShowExposed, StopCheckingPhotos, TellSender,
};
use super::super::media_viewer::actions as viewer;
use super::super::row_notes::Kind;
use super::super::{PanelKind, Workspace};
use super::rich::{draw, html_row, rich, shown_with, status};
use crate::accounts::Reader;
use crate::snapshot::MetadataSnap;

/// What a made-up picture says of its place.
const SECRET: &str = "12.34, 56.78";

/// The reply to where a message is.
type Located = oneshot::Sender<Option<(RoomKey, LinkedEvent)>>;

/// What the actor was asked for.
#[derive(Default)]
struct Asked {
    looks: Vec<FileWant>,
    images: Vec<oneshot::Sender<PreviewAnswer>>,
    /// Each chat asked for: the member, whether to start one, and the reply.
    chats: VecDeque<(u64, bool, oneshot::Sender<ChatOutcome>)>,
    /// What each chat to start was agreed with, of an account of the
    /// user's own.
    agreed: Vec<Option<OwnAsked>>,
    older: Vec<OlderPhotosAsk>,
    /// Each file whose message was asked for, and the reply.
    located: Vec<(FileKey, Located)>,
}

struct Holding {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Holding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::LookAtFiles { wants } => asked.looks.extend(wants),
            Command::OlderPhotos(ask) => asked.older.push(ask),
            Command::LocateFile { file, done, .. } => asked.located.push((file, done)),
            Command::ViewImage { done, .. } => asked.images.push(done),
            Command::Members(MembersCommand::OpenChat { member, done }) => {
                asked.chats.push_back((member.0, false, done));
            }
            Command::Members(MembersCommand::StartChat { member, own, done }) => {
                asked.agreed.push(own);
                asked.chats.push_back((member.0, true, done));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message of somebody else, or of the account's own, with a picture whose
/// keys are its row's.
pub(super) fn photo(key: u64, own: bool) -> TimelineRow {
    let mut row = html_row(key, "fox.jpg", "");
    row.own = own;
    row.sender = Some(UserKey(if own { 1 } else { 9 }));
    row.time = Some(1_000_000_000_000 + key);
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.file = Some(RowFile {
            file: FileKey(key),
            kind: FileKind::Image,
            name: Arc::from("fox.jpg"),
            bytes: Some(2_000_000),
            length: None,
            captioned: false,
            text: kyubi_core::text_file::TextClaim::Nothing,
            drawing: None,
        });
        source.image = Some(RowImage {
            preview: PreviewKey(key),
            size: Some((40, 20)),
            bytes: Some(2_000_000),
            captioned: false,
            sticker: false,
            moves: None,
            kind: kyubi_core::animation::ImageKind::Jpeg,
            drawing: false,
        });
    }
    row
}

/// What the actor answers of a file that holds `kinds`.
pub(super) fn holds(own: bool, kinds: &[TraceKind]) -> FileFacts {
    FileFacts {
        own,
        found: kinds
            .iter()
            .map(|kind| {
                let shown = value_shown(*kind, own);
                Found {
                    kind: *kind,
                    values: shown.then(|| SECRET.to_owned()).into_iter().collect(),
                    held: !shown,
                }
            })
            .collect(),
        unread: false,
        check_own: Some(CheckOwn::Fetch),
        mark: Some(false),
        may_delete: false,
        sent: None,
    }
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
    asked: Arc<Mutex<Asked>>,
}

/// Room 1 open with somebody else's picture (row 3), one of the account's
/// own (row 4), a text (row 5) and a picture being sent (row 6), and row
/// `selected` selected.
fn shown(cx: &mut TestAppContext, selected: u64) -> Shown<'_> {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Holding {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let mut sending = photo(6, true);
    sending.send_state = SendState::Sending;
    let rows = vec![
        photo(3, false),
        photo(4, true),
        html_row(5, "hello", "<p>hello</p>"),
        sending,
    ];
    let (workspace, cx, panel) = shown_with(cx, handle, rows, selected);
    // The direct chat a test opens.
    workspace.update(cx, |ws, _| {
        if let Some(model) = ws.accounts.get_mut(0)
            && let Some(mut chat) = model.rooms.front().cloned()
        {
            chat.room = RoomKey(2);
            chat.name = "fox".to_owned();
            chat.direct = true;
            model.rooms.push_back(chat);
        }
    });
    let mut shown = Shown {
        workspace,
        cx,
        panel,
        asked,
    };
    shown.settle();
    let workspace = shown.workspace.clone();
    shown.cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| ws.sync_focus(window, cx));
    });
    shown.settle();
    shown
}

impl Shown<'_> {
    fn settle(&mut self) {
        draw(self.cx);
        self.cx.run_until_parked();
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn run(&mut self, action: impl gpui::Action) {
        self.cx.dispatch_action(action);
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn click(&mut self, selector: &str) {
        let at = self
            .cx
            .debug_bounds(Box::leak(selector.to_owned().into_boxed_str()));
        let at = at.unwrap_or_else(|| panic!("{selector} is not drawn"));
        self.cx.simulate_click(at.center(), Modifiers::default());
        self.settle();
    }

    /// Whether `name` stands at row `key`.
    fn draws(&mut self, name: &str, key: u64) -> bool {
        let selector = format!("{name}-{}-{key}", self.panel);
        self.cx
            .debug_bounds(Box::leak(selector.into_boxed_str()))
            .is_some()
    }

    fn event(&mut self, event: AccountEvent) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        self.settle();
    }

    fn answer(&mut self, file: u64, answer: FileAnswer) {
        self.event(AccountEvent::FileFacts {
            file: FileKey(file),
            room: RoomKey(1),
            answer,
        });
    }

    /// Where `selector` is drawn.
    fn bounds(&mut self, selector: String) -> Bounds<Pixels> {
        let name: &'static str = Box::leak(selector.into_boxed_str());
        let at = self.cx.debug_bounds(name);
        at.unwrap_or_else(|| panic!("{name} is not drawn"))
    }

    /// The part of the panel the messages are drawn in.
    fn view(&mut self) -> Bounds<Pixels> {
        let (workspace, panel) = (self.workspace.clone(), self.panel);
        let view = self.cx.update(|_, cx| {
            let list = workspace.read(cx).lists.list(panel);
            list.map(gpui::ListState::viewport_bounds)
        });
        view.expect("the panel has a list")
    }

    /// What was asked for since the last time, as (file, details open).
    fn looks(&self) -> Vec<(u64, bool)> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let looks = std::mem::take(&mut asked.looks);
        assert!(looks.iter().all(|want| want.room == RoomKey(1)));
        looks.iter().map(|w| (w.file.0, w.asked)).collect()
    }

    fn chat(&mut self) -> (u64, bool, oneshot::Sender<ChatOutcome>) {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.chats.pop_front().expect("a chat was asked for")
    }

    fn chats(&self) -> usize {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.chats.len()
    }

    fn snap(&mut self, key: u64) -> Option<MetadataSnap> {
        rich(&self.workspace, self.cx, key)?.metadata
    }

    fn status(&mut self) -> String {
        status(&self.workspace, self.cx).unwrap_or_default()
    }

    /// The focused panel's kind, and the text of its composer.
    fn writes(&mut self) -> (PanelKind, String) {
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel();
            let text = ws
                .composers
                .get(&panel.raw())
                .map(|composer| composer.read(cx).value().to_string());
            (ws.panel_kind(panel), text.unwrap_or_default())
        })
    }

    /// Nothing the snapshot, the status line or a row's note says holds a
    /// value.
    fn keeps_quiet(&mut self) {
        let snapshot = {
            let workspace = self.workspace.clone();
            self.cx
                .update(|_, cx| format!("{:?}", workspace.read(cx).snapshot(cx)))
        };
        assert!(!snapshot.contains("12.34"), "a value is in the snapshot");
        assert!(!self.status().contains("12.34"), "a value is in the status");
    }
}

/// Every message with a file that was sent is asked about once, unasked;
/// somebody else's picture is not pointed at, whatever it holds.
#[gpui::test]
fn somebody_elses_picture_is_not_pointed_at(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    let mut looks = shown.looks();
    looks.sort_unstable();
    assert_eq!(looks, [(3, false), (4, false)]);
    shown.answer(3, FileAnswer::NotLooked);
    assert_eq!(
        shown.snap(3).map(|snap| snap.state),
        Some("closed"),
        "nothing is said of it"
    );
    // Not even where something is known of it.
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Place])));
    let snap = shown.snap(3).expect("it has a file");
    assert_eq!(
        (snap.state, snap.warned, snap.marked),
        ("closed", false, false)
    );
    assert_eq!(snap.kinds, [] as [&str; 0]);
    assert!(!shown.draws("exposed", 3) && !shown.draws("metadata", 3));
    assert_eq!(shown.snap(5), None, "a text has no file");
    assert_eq!(shown.snap(6), None, "nor has one that is on its way");
    assert_eq!(shown.looks(), [], "each is asked about once");
}

/// `g m` opens and closes the details, and asks as the user's own wish.
#[gpui::test]
fn the_details_open_by_key_and_close_again(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.answer(3, FileAnswer::NotLooked);
    shown.looks();
    shown.keys("g m");
    assert_eq!(shown.looks(), [(3, true)]);
    assert!(shown.draws("metadata", 3));
    assert_eq!(shown.snap(3).map(|snap| snap.state), Some("looking"));
    let kinds = [TraceKind::Place, TraceKind::Camera];
    shown.answer(3, FileAnswer::Facts(holds(false, &kinds)));
    let snap = shown.snap(3).expect("it has a file");
    assert_eq!((snap.state, snap.open), ("found", true));
    assert_eq!(snap.kinds, ["place", "camera"]);
    assert_eq!(
        shown.status(),
        "The file holds: location, camera or phone",
        "it is said too"
    );
    shown.keeps_quiet();
    shown.keys("g m");
    assert!(!shown.draws("metadata", 3));
    assert_eq!(shown.snap(3).map(|snap| snap.state), Some("closed"));
    assert_eq!(shown.looks(), [(3, false)], "nobody asks any more");
    // Known by now, it is there at once. The answer to the look before
    // comes late and is followed by this one's.
    shown.keys("g m");
    assert_eq!(shown.snap(3).map(|snap| snap.state), Some("found"));
    assert_eq!(shown.looks(), [(3, true)]);
    shown.answer(3, FileAnswer::NotLooked);
    shown.answer(3, FileAnswer::Facts(holds(false, &kinds)));
    assert_eq!(shown.snap(3).map(|snap| snap.state), Some("found"));
    // The button closes it too.
    let button = format!("metadata.details-{}-3", shown.panel);
    shown.click(&button);
    assert!(!shown.draws("metadata", 3));
}

/// A picture that is not here is looked at again once the viewer or its
/// preview has brought it, and the viewer's own button leads back here.
#[gpui::test]
fn a_picture_that_came_is_looked_at_again(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.keys("g m");
    shown.answer(3, FileAnswer::NotHere { waits: false });
    shown.looks();
    assert_eq!(shown.snap(3).map(|snap| snap.state), Some("not_here"));
    let pixels = || {
        PreviewAnswer::Loaded(PreviewPixels {
            width: 4,
            height: 2,
            rgba: vec![200; 32],
            moves: None,
        })
    };
    shown.event(AccountEvent::Preview {
        preview: PreviewKey(3),
        room: RoomKey(1),
        answer: pixels(),
    });
    assert_eq!(shown.looks(), [(3, true)]);
    shown.answer(3, FileAnswer::NotHere { waits: false });
    // The viewer does not draw every type, so saving is offered too.
    assert!(shown.draws("metadata.open", 3) && shown.draws("metadata.save", 3));
    shown.keys("g m");
    assert_eq!(shown.looks(), [(3, false)]);
    shown.keys("o");
    let done = {
        let mut asked = shown.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.images.pop().expect("the viewer asks for the image")
    };
    done.send(pixels()).expect("the answer is waited for");
    shown.settle();
    assert_eq!(shown.looks(), [(3, false)]);
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Serial])));
    shown.keys("m");
    let workspace = shown.workspace.clone();
    assert!(shown.cx.update(|_, cx| workspace.read(cx).viewer.is_none()));
    assert_eq!(
        shown.snap(3).map(|snap| (snap.open, snap.kinds)),
        Some((true, vec!["serial"]))
    );
}

/// The viewer's action does nothing where no viewer is.
#[gpui::test]
fn a_message_without_a_file_has_no_details(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 5);
    shown.run(ShowDetails::default());
    assert!(shown.status().starts_with("Refused"));
    shown.run(viewer::ShowDetails);
    assert!(!shown.draws("metadata", 5));
}

/// The account's own picture is warned of by itself, camera alone included,
/// until the line is hidden; the values are in the details alone.
#[gpui::test]
fn the_users_own_picture_is_warned_of(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.answer(4, FileAnswer::Facts(holds(true, &[])));
    assert!(!shown.draws("exposed", 4), "nothing to warn of");
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Camera])));
    assert!(shown.draws("exposed", 4));
    let snap = shown.snap(4).expect("it has a file");
    assert_eq!((snap.state, snap.warned, snap.open), ("found", true, false));
    assert_eq!(snap.kinds, ["camera"]);
    shown.keeps_quiet();
    // The details stand in its place.
    shown.keys("g m");
    assert!(shown.draws("metadata", 4) && !shown.draws("exposed", 4));
    shown.keeps_quiet();
    shown.keys("g m");
    assert!(shown.draws("exposed", 4));
    shown.keys("g shift-m");
    assert!(!shown.draws("exposed", 4));
    assert_eq!(shown.snap(4).map(|snap| snap.warned), Some(false));
    shown.run(HideWarning::default());
    assert!(shown.status().starts_with("Refused"));
}

/// `never` takes the warning away, and what decides it is asked for anew
/// when the room's settings, or the account's power in it, change.
#[gpui::test]
fn the_settings_decide_whether_to_warn(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    assert!(shown.draws("exposed", 4));
    shown.looks();
    shown.event(AccountEvent::RedactRights {
        room: RoomKey(2),
        rights: RedactRights::default(),
    });
    assert_eq!(shown.looks(), [], "another room's power changes nothing");
    shown.event(AccountEvent::RedactRights {
        room: RoomKey(1),
        rights: RedactRights::default(),
    });
    let mut looks = shown.looks();
    looks.sort_unstable();
    assert_eq!(looks, [(3, false), (4, false)]);
    assert!(shown.draws("exposed", 4), "the line stays meanwhile");
    let mut never = holds(true, &[TraceKind::Place]);
    never.check_own = Some(CheckOwn::Never);
    shown.answer(4, FileAnswer::Facts(never));
    assert!(!shown.draws("exposed", 4));
}

/// A moderator who asked for it sees a note in the head, with the kinds and
/// without a value; camera data alone gives none.
#[gpui::test]
fn a_moderator_sees_a_note(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    let notes = |shown: &mut Shown<'_>| {
        let (workspace, panel) = (shown.workspace.clone(), shown.panel);
        shown.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let rows = ws
                .accounts
                .first()
                .expect("an account")
                .timelines
                .get(&RoomKey(1));
            let row = rows.and_then(|rows| rows.iter().find(|row| row.key.0 == 3));
            ws.row_notes(panel, Reader::Eye, row.expect("the row is loaded"), false)
                .into_iter()
                .filter(|note| note.kind == Kind::Exposed)
                .map(|note| note.text)
                .collect::<Vec<_>>()
        })
    };
    let marked = |kinds: &[TraceKind]| {
        let mut facts = holds(false, kinds);
        (facts.mark, facts.may_delete) = (Some(true), true);
        FileAnswer::Facts(facts)
    };
    shown.answer(3, marked(&[TraceKind::Camera, TraceKind::Lens]));
    assert_eq!(notes(&mut shown), Vec::<String>::new());
    shown.answer(3, marked(&[TraceKind::Place, TraceKind::Camera]));
    assert_eq!(
        notes(&mut shown),
        ["Its file holds metadata that the room can read: location, camera or phone"]
    );
    let snap = shown.snap(3).expect("it has a file");
    assert!(snap.marked && !snap.open && !snap.warned);
    assert_eq!(snap.kinds, ["place", "camera"]);
    shown.keys("g n");
    assert!(shown.status().contains("location"));
    shown.keeps_quiet();
}

/// Telling the sender needs the open details, asks before it starts a chat,
/// and leaves a draft that nobody sent, behind what stood there.
#[gpui::test]
fn the_sender_is_told_by_a_draft(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Place])));
    shown.keys("g w");
    assert!(shown.status().starts_with("Refused"));
    assert_eq!(shown.chats(), 0, "the details are closed");

    shown.keys("g m");
    shown.keys("g w");
    let (member, starts, done) = shown.chat();
    assert_eq!((member, starts), (9, false));
    shown.keys("g w");
    assert_eq!(shown.chats(), 0, "one at a time");
    done.send(Err(ChatError::NoChat(None)))
        .expect("the answer is waited for");
    shown.settle();
    assert_eq!(shown.snap(3).map(|snap| snap.asks_chat), Some(true));

    // Done again, it is the answer to the question.
    let button = format!("metadata.tell-{}-3", shown.panel);
    shown.click(&button);
    let (member, starts, done) = shown.chat();
    assert_eq!((member, starts), (9, true));
    done.send(Ok(RoomKey(2))).expect("the answer is waited for");
    shown.settle();
    let (kind, text) = shown.writes();
    assert_eq!(kind, PanelKind::Timeline(0, RoomKey(2)));
    assert!(text.starts_with("The picture you posted on 2001-09-09 01:46 UTC"));
    assert!(text.contains("location"));
    assert!(!text.contains("12.34") && !text.contains("fox.jpg"));
    assert!(shown.status().starts_with("Not sent yet"));
}

/// A sender who is another account of the user's own is asked about in the
/// details, and only doing it again agrees to that (D821).
#[gpui::test]
fn a_sender_of_the_users_own_is_asked_about(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Place])));
    shown.keys("g m");
    shown.keys("g w");
    let question = OwnAsked::new(
        AcctId::new_random(),
        UserKey(9),
        ReachStep::DirectChat,
        false,
    );
    let (.., done) = shown.chat();
    done.send(Err(ChatError::NoChat(Some(question))))
        .expect("the answer is waited for");
    shown.settle();
    assert_eq!(shown.snap(3).map(|snap| snap.asks_chat), Some(true));
    assert!(shown.status().contains("another account of yours"));
    assert_eq!(shown.chats(), 0, "nothing more is asked for");

    shown.keys("g w");
    let (member, starts, _done) = shown.chat();
    assert_eq!((member, starts), (9, true));
    let agreed = shown.asked.lock().expect("lock").agreed.clone();
    assert_eq!(agreed, [Some(question)]);
}

/// Closing the details takes the question back, and an answer that comes
/// after the user went on opens nothing.
#[gpui::test]
fn a_late_chat_opens_nothing(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Place])));
    shown.keys("g m");
    shown.run(TellSender::default());
    let (.., done) = shown.chat();
    shown.keys("g m");
    done.send(Ok(RoomKey(2))).expect("the answer is waited for");
    shown.settle();
    assert_eq!(shown.writes().0, PanelKind::Timeline(0, RoomKey(1)));
    // The next one begins with the question whether there is a chat.
    shown.keys("g m");
    shown.run(TellSender::default());
    assert!(!shown.chat().1);
}

/// Nobody is told of the account's own picture.
#[gpui::test]
fn there_is_nobody_to_tell_of_an_own_picture(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    shown.keys("g m");
    shown.keys("g w");
    assert!(shown.status().starts_with("Refused"));
    assert_eq!(shown.chats(), 0);
}

/// The button under an own picture that tells too much asks to delete that
/// message alone, whatever else is ticked.
#[gpui::test]
fn the_button_deletes_its_own_message(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 5);
    shown.workspace.update(shown.cx, |ws, cx| {
        let rights = RedactRights {
            own: true,
            others: true,
        };
        ws.accounts[0].redact_rights.insert(RoomKey(1), rights);
        cx.notify();
    });
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    shown.keys("space");
    let button = format!("metadata.delete-{}-4", shown.panel);
    shown.click(&button);
    let panel = shown.panel;
    shown.workspace.read_with(shown.cx, |ws, cx| {
        assert!(ws.messages_ticked(panel), "message 5 still is");
        assert!(ws.edits.is_asking(panel), "one message is asked about");
        assert_eq!(ws.snapshot(cx).deleting, None);
        assert_eq!(ws.timeline_ui[&panel].selected, Some(RowKey(4)));
    });
}

/// The dashboard's tally counts the account's own files that were looked
/// at, and leaves out one whose message was deleted since; its action goes
/// to the newest.
#[gpui::test]
fn own_files_are_counted_and_gone_to(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 5);
    let counted = |shown: &mut Shown<'_>| {
        let workspace = shown.workspace.clone();
        shown
            .cx
            .update(|_, cx| workspace.read(cx).media_exposure(0))
    };
    shown.run(ShowExposed::default());
    assert!(shown.status().starts_with("No file of yours"));
    shown.answer(3, FileAnswer::Facts(holds(false, &[TraceKind::Place])));
    assert_eq!(counted(&mut shown), None, "somebody else's is not counted");
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    let one = MediaExposure {
        looked: 1,
        places: 1,
        others: 0,
    };
    assert_eq!(counted(&mut shown), Some(one));
    shown.run(ShowExposed { account: Some(2) });
    assert!(!shown.draws("metadata", 4), "that account has none");
    shown.run(ShowExposed { account: Some(0) });
    assert!(!shown.draws("metadata", 4), "there is no such account");
    shown.run(ShowExposed { account: Some(1) });
    assert!(shown.draws("metadata", 4));

    shown.workspace.update(shown.cx, |ws, cx| {
        let rows = ws
            .accounts
            .get_mut(0)
            .and_then(|m| m.timelines.get_mut(&RoomKey(1)));
        let row = rows.and_then(|rows| rows.iter_mut().find(|row| row.key.0 == 4));
        row.expect("the row is loaded").source = None;
        cx.notify();
    });
    assert_eq!(counted(&mut shown), None);
}

/// The dashboard's check of older photos: an action starts it once and
/// another stops it, also before the account has answered; the numbers are
/// the account's, and the end is said once, with what is not checked.
#[gpui::test]
fn older_photos_are_checked_on_request(cx: &mut TestAppContext) {
    use OlderPhotosAsk::{Check, Count, Stop};
    let mut shown = shown(cx, 4);
    let asked = |shown: &Shown<'_>| {
        let mut asked = shown.asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.older)
    };
    let older = |shown: &mut Shown<'_>| {
        let workspace = shown.workspace.clone();
        shown.cx.update(|_, cx| workspace.read(cx).older_photos(0))
    };
    let runs = |left| OlderPhotos {
        missing: None,
        left,
        running: true,
    };
    let ended = |missing| OlderPhotos {
        missing: Some(missing),
        left: 0,
        running: false,
    };
    shown.run(StopCheckingPhotos::default());
    assert!(shown.status().starts_with("No older photos"));
    assert_eq!((asked(&shown), older(&mut shown)), (Vec::new(), None));
    shown
        .workspace
        .update(shown.cx, |ws, _| ws.count_older_photos(0));
    assert_eq!(asked(&shown), [Count]);
    shown.event(AccountEvent::OlderPhotos(ended(3)));
    assert_eq!(older(&mut shown), Some(ended(3)));

    shown.run(CheckOlderPhotos { account: Some(2) });
    assert!(shown.status().starts_with("Refused"));
    shown.run(CheckOlderPhotos::default());
    assert_eq!(asked(&shown), [Check]);
    assert!(shown.status().contains("your homeserver sees"));
    shown.run(CheckOlderPhotos::default());
    assert!(shown.status().ends_with("already"));
    shown.run(StopCheckingPhotos { account: Some(2) });
    assert_eq!(asked(&shown), []);
    shown.run(StopCheckingPhotos::default());
    assert_eq!(asked(&shown), [Stop], "before the account has answered");

    shown.event(AccountEvent::OlderPhotos(runs(3)));
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    shown.event(AccountEvent::OlderPhotos(runs(2)));
    assert!(shown.status().starts_with("Stopped"));
    shown.event(AccountEvent::OlderPhotos(ended(2)));
    let said = "The check has ended. 1 file of yours gives something away. \
                2 photos were not downloaded, so they are not checked";
    assert_eq!(shown.status(), said);
    shown.run(StopCheckingPhotos::default());
    shown.event(AccountEvent::OlderPhotos(ended(2)));
    assert!(shown.status().starts_with("No older photos"));
}

/// A file that a check found in a message no timeline has shown is gone to
/// all the same: the account says where it is. Where it was deleted since,
/// it is not counted any more.
#[gpui::test]
fn a_file_found_further_back_is_gone_to(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 5);
    let mut found = holds(true, &[TraceKind::Place]);
    found.sent = Some(1);
    shown.answer(90, FileAnswer::Facts(found));
    let reply = |shown: &Shown<'_>| {
        let mut asked = shown.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.located.pop().expect("the account is asked")
    };
    shown.run(ShowExposed::default());
    let (file, done) = reply(&shown);
    assert_eq!(file, FileKey(90));
    let place = (RoomKey(1), LinkedEvent::NotLoaded(7));
    done.send(Some(place)).expect("the answer is waited for");
    shown.settle();
    let kind = shown
        .workspace
        .read_with(shown.cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert!(matches!(kind, PanelKind::Event(0, ..)));

    shown.run(ShowExposed::default());
    let (_, done) = reply(&shown);
    done.send(None).expect("the answer is waited for");
    shown.settle();
    assert!(shown.status().starts_with("That message is not here"));
    shown.run(ShowExposed::default());
    assert!(shown.status().starts_with("No file of yours"));
}

/// Nothing of an account's files is left once it is removed.
#[gpui::test]
fn a_removed_accounts_files_are_forgotten(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.answer(4, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    shown.keys("g m");
    let workspace = shown.workspace.clone();
    let kept = |shown: &mut Shown<'_>| {
        let count = |ws: &Workspace| ws.file_facts.kept();
        shown.cx.update(|_, cx| count(workspace.read(cx)))
    };
    assert!(kept(&mut shown) > 0);
    shown
        .workspace
        .update(shown.cx, |ws, cx| ws.empty_slot(0, cx));
    shown.settle();
    assert_eq!(kept(&mut shown), 0);
}

/// A stopped sync that comes back asks again, for what has no answer too.
#[gpui::test]
fn an_account_that_is_back_is_asked_again(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    assert_eq!(shown.looks().len(), 2);
    shown.event(AccountEvent::State(AccountState::Syncing));
    assert_eq!(shown.looks().len(), 2);
}

/// Details that open below the edge of the panel are scrolled into view, at
/// once and when the first answer makes them grow; the list is left alone
/// after that.
#[gpui::test]
fn opened_details_are_scrolled_into_view(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.answer(3, FileAnswer::NotLooked);
    shown.cx.simulate_resize(size(px(1000.), px(420.)));
    shown.settle();
    let kinds = [
        TraceKind::Place,
        TraceKind::Person,
        TraceKind::Serial,
        TraceKind::Camera,
    ];
    shown.keys("g m");
    shown.answer(3, FileAnswer::Facts(holds(false, &kinds)));
    let (panel, view) = (shown.panel, shown.view());
    let details = shown.bounds(format!("metadata-{panel}-3"));
    assert!(
        details.bottom() <= view.bottom() + px(1.) || details.top() <= view.top() + px(1.),
        "the details are in view, or fill it: {details:?} in {view:?}"
    );
    assert!(details.top() < view.bottom() && details.bottom() > view.top());
    // The user scrolls away, and a later answer does not bring them back.
    let workspace = shown.workspace.clone();
    shown.cx.update(|_, cx| {
        if let Some(list) = workspace.read(cx).lists.list(panel) {
            list.scroll_to(gpui::ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
    });
    shown.settle();
    let before = shown.bounds(format!("metadata-{panel}-3"));
    shown.answer(3, FileAnswer::Facts(holds(false, &kinds[..3])));
    let after = shown.bounds(format!("metadata-{panel}-3"));
    assert_eq!(before.origin, after.origin, "the list stays where it is");
}

/// In a panel too narrow for both, a value goes under its kind, inside the
/// box, and is not cut into single letters.
#[gpui::test]
fn a_narrow_panel_draws_values_under_their_kinds(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.keys("g m");
    shown.answer(3, FileAnswer::Facts(holds(true, &[TraceKind::Place])));
    let panel = shown.panel;
    let mut heights = Vec::new();
    for width in [1000., 560., 480., 420.] {
        shown.cx.simulate_resize(size(px(width), px(900.)));
        shown.settle();
        let details = shown.bounds(format!("metadata-{panel}-3"));
        let value = shown.bounds(format!("metadata.value-{panel}-3-0"));
        assert!(
            value.left() >= details.left() && value.right() <= details.right(),
            "{value:?} in {details:?} at {width}"
        );
        assert!(details.contains(&point(value.left(), value.bottom())));
        heights.push(value.size.height);
    }
    assert!(
        heights.iter().all(|height| *height <= heights[0] * 2.),
        "a value keeps its lines: {heights:?}"
    );
}
