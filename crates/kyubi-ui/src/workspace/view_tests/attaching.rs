// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of how a file gets into the review dialog and out of it
//! (`attachment_review.rs`, `pasted.rs`): pasted into the composer, dropped
//! on the timeline, driven by its buttons, and closed with its panel. The
//! dialog's names and its answers to the core are tested in
//! `view_tests.rs`.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eyeball_im::VectorDiff;
use gpui::{
    ClipboardEntry, ClipboardItem, Entity, ExternalPaths, FileDropEvent, Image, ImageFormat,
    Modifiers, TestAppContext, VisualTestContext,
};
use kyubi_core::attachment::{
    Finding, FindingKind, MimeKey, NameMode, Sniffed, Stem, Unstrippable,
};
use kyubi_core::layout::{Axis, Side};
use kyubi_matrix::account::actor::{
    AccountHandle, ActorGone, Command, PrepareOutcome, SendError, SendOutcome,
};
use kyubi_matrix::account::attachments::{
    AttachmentSend, Done, Drawn, Review, Reviewed, RoomAttachments, SvgGoes, SvgReview,
};
use kyubi_matrix::account::previews::PreviewPixels;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::attachment_review::{Control, ReviewSnap, actions as review};
use super::super::drafts::ReplyTo;
use super::super::layouts::Preset;
use super::super::{OpenKind, Workspace};
use super::rich::draw;
use super::{feed, message_row, thread_waiting, workspace};
use crate::a11y::Pressables;
use crate::accounts::Reader;

type Answer = Box<dyn FnOnce(PrepareOutcome) + Send>;

/// The thread a file went to, the message it answers, and whether the user
/// confirmed answering one that another account's keys decrypted.
type To = (Option<ThreadKey>, Option<RowKey>, bool);

/// What an actor was asked, and the prepares it has not answered.
#[derive(Default)]
struct Asked {
    files: Vec<(Vec<u8>, String)>,
    waiting: Vec<Answer>,
    sent: Vec<AttachmentSend>,
    /// Where each prepare and each send went.
    prepared: Vec<Option<ThreadKey>>,
    to: Vec<To>,
    /// Whether each send notifies the person it answers (D695).
    notify: Vec<bool>,
    /// Whether the test answers the sends too, and those that wait.
    holds_sends: bool,
    sending: Vec<oneshot::Sender<SendOutcome>>,
    discarded: Vec<u64>,
    /// The items whose animation was to play.
    plays: Vec<u64>,
}

/// An actor that answers a prepare only when the test does.
struct Keeping {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

fn held(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AccountHandle for Keeping {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = held(&self.asked);
        match command {
            Command::PrepareAttachment {
                attachment,
                thread,
                done,
                ..
            } => {
                asked.prepared.push(thread);
                asked.files.push((attachment.bytes, attachment.name));
                asked.waiting.push(Box::new(move |outcome| {
                    let _answered = done.send(outcome);
                }));
            }
            Command::SendAttachment {
                send,
                thread,
                answers,
                notify,
                confirmed,
                done,
                ..
            } => {
                // The question before it is of the message it answers, or of
                // the thread's first.
                let confirmed = confirmed || thread.as_ref().is_some_and(|to| to.confirmed);
                asked
                    .to
                    .push((thread.map(|to| to.thread), answers, confirmed));
                asked.notify.push(notify);
                asked.sent.push(send);
                if asked.holds_sends {
                    asked.sending.push(done);
                } else {
                    let _answered = done.send(Ok(()));
                }
            }
            Command::DiscardAttachment { item } => asked.discarded.push(item),
            Command::PlayAttachment { item, .. } => asked.plays.push(item),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A picture that was written again, or with `found` one that holds a place
/// the user has to confirm.
pub(super) fn picture(item: u64, name: &str, found: bool) -> Review {
    Review {
        item,
        sniffed: Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Jpeg),
        },
        done: if found { Done::Ask } else { Done::ReEncoded },
        findings: if found {
            vec![Finding {
                id: 4,
                kind: FindingKind::Location,
            }]
        } else {
            Vec::new()
        },
        parse_ok: true,
        len: 245_000,
        dimensions: Some((1200, 800)),
        animated: false,
        picture: Some(Arc::new(PreviewPixels {
            width: 30,
            height: 20,
            rgba: vec![200; 2400],
            moves: None,
        })),
        svg: None,
        mime_type: "image/jpeg",
        original_quality: false,
        room: RoomAttachments::DEFAULTS,
        drawn: Drawn::draw(),
        reviewed: super::reviewed(name),
    }
}

/// Room 1 open and drawn with its composer focused, and what its account
/// was asked.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Arc<Mutex<Asked>>) {
    let asked = Arc::<Mutex<Asked>>::default();
    let (workspace, cx) = workspace(
        cx,
        Arc::new(Keeping {
            acct: AcctId::new_random(),
            asked: Arc::clone(&asked),
        }),
    );
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(crate::accounts::FocusComposer);
    settle(cx);
    (workspace, cx, asked)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
}

/// The focused panel's dialog.
fn dialog(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<ReviewSnap> {
    let panel = focused(workspace, cx);
    cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx))
}

/// Answers the oldest prepare that waits.
fn answer(asked: &Mutex<Asked>, cx: &mut VisualTestContext, with: Review) {
    let waiting = held(asked).waiting.remove(0);
    waiting(Ok(with));
    settle(cx);
}

/// Answers the oldest send that waits.
fn answer_send(asked: &Mutex<Asked>, cx: &mut VisualTestContext, with: SendOutcome) {
    let _answered = held(asked).sending.remove(0).send(with);
    settle(cx);
}

/// Opens the dialog of `panel` on `name`.
fn attach(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, panel: u64, name: &str) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(panel, vec![1], name.to_owned(), window, cx);
    });
    settle(cx);
}

/// Clicks the pressable element whose ID ends in `end`.
fn click(cx: &mut VisualTestContext, end: &str) {
    let at = drawn(cx, end).unwrap_or_else(|| panic!("{end} is drawn"));
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
}

fn drawn(cx: &mut VisualTestContext, end: &str) -> Option<gpui::Point<gpui::Pixels>> {
    cx.update(|window, cx| {
        Pressables::drawn(window, cx)
            .into_iter()
            .find(|p| p.id.ends_with(end))
            .map(|p| p.bounds.center())
    })
}

fn paste(cx: &mut VisualTestContext, entries: Vec<ClipboardEntry>) {
    cx.write_to_clipboard(ClipboardItem { entries });
    cx.dispatch_action(gpui_base::input::Paste);
    settle(cx);
}

/// A picture pasted into the composer opens the dialog on the picture's own
/// bytes, with no name and none offered to keep; text goes into the
/// composer.
#[gpui::test]
fn a_pasted_picture_is_reviewed_and_pasted_text_is_text(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    cx.write_to_clipboard(ClipboardItem::new_string("a word".to_owned()));
    cx.dispatch_action(gpui_base::input::Paste);
    settle(cx);
    assert_eq!(dialog(&workspace, cx), None);
    let panel = focused(&workspace, cx);
    let said = cx.update(|_, cx| {
        let composer = workspace.read(cx).composers.get(&panel).cloned();
        composer.map(|c| c.read(cx).value().to_string())
    });
    assert_eq!(said.as_deref(), Some("a word"));

    let image = Image::from_bytes(ImageFormat::Png, vec![7, 8, 9]);
    paste(cx, vec![ClipboardEntry::Image(image)]);
    assert_eq!(
        dialog(&workspace, cx).expect("the dialog").stage,
        "preparing"
    );
    assert_eq!(held(&asked).files, [(vec![7, 8, 9], String::new())]);
    answer(&asked, cx, picture(1, "", false));
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(shown.done, Some("re_encoded"));
    assert_eq!(shown.dimensions, Some((1200, 800)));
    assert!(shown.pictured);
    assert!(drawn(cx, ".attachment.original_quality").is_some());
    assert!(drawn(cx, ".attachment.name.hash").is_some());
    assert_eq!(
        drawn(cx, ".attachment.name.original"),
        None,
        "it has no name of its own"
    );
    // The key and the setting's `original` give the neutral name instead.
    cx.dispatch_action(review::NameOriginal);
    settle(cx);
    assert_eq!(
        dialog(&workspace, cx).expect("the dialog").naming,
        "neutral"
    );

    let tiff = Image::from_bytes(ImageFormat::Tiff, vec![1]);
    cx.dispatch_action(review::Cancel);
    cx.dispatch_action(crate::accounts::FocusComposer);
    settle(cx);
    paste(cx, vec![ClipboardEntry::Image(tiff)]);
    assert_eq!(dialog(&workspace, cx), None, "a format kyubi cannot send");
    assert_eq!(held(&asked).files.len(), 1);
}

/// A file dropped on the timeline opens the dialog with the file and its
/// name.
#[gpui::test]
fn a_dropped_file_is_reviewed(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("kyubi-drop-{}", AcctId::new_random()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("fox.png");
    std::fs::write(&path, b"a picture").expect("a file");
    let (workspace, cx, asked) = open(cx);
    let position = drawn(cx, ".attach").expect("the composer's button");
    cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(vec![path].into()),
    });
    draw(cx);
    cx.simulate_event(FileDropEvent::Submit { position });
    settle(cx);
    std::fs::remove_dir_all(&dir).expect("removed");
    assert!(dialog(&workspace, cx).is_some());
    assert_eq!(
        held(&asked).files,
        [(b"a picture".to_vec(), "fox.png".to_owned())]
    );
}

/// A confirmation counts only for what the dialog shows: pressed while the
/// step still runs, or where nothing was found, it does nothing (AT-2 of
/// the audit of 2026-12-16).
#[gpui::test]
fn what_is_not_shown_cannot_be_confirmed(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(panel, vec![1], "fox.jpg".to_owned(), window, cx);
    });
    settle(cx);
    cx.dispatch_action(review::ConfirmFindings);
    settle(cx);
    answer(&asked, cx, picture(1, "fox.jpg", true));
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(shown.findings, ["location"]);
    assert!(!shown.confirmed, "confirmed before anything was shown");

    cx.dispatch_action(review::ConfirmFindings);
    settle(cx);
    assert!(dialog(&workspace, cx).expect("the dialog").confirmed);
    // The step runs again: what it finds is to be confirmed again.
    cx.dispatch_action(review::ToggleOriginalQuality);
    settle(cx);
    answer(&asked, cx, picture(2, "fox.jpg", true));
    assert!(!dialog(&workspace, cx).expect("the dialog").confirmed);
}

/// Everything the keys do is a button: the choices are ticked, the item is
/// sent with them, and the caption keeps the keys after a click.
#[gpui::test]
fn the_dialog_works_by_mouse(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(panel, vec![1], "fox.jpg".to_owned(), window, cx);
    });
    settle(cx);
    answer(&asked, cx, picture(1, "fox.jpg", true));
    click(cx, ".attachment.name.original");
    click(cx, ".attachment.confirm");
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert_eq!((shown.naming, shown.confirmed), ("original", true));
    cx.simulate_keystrokes("alt-n");
    settle(cx);
    assert_eq!(
        dialog(&workspace, cx).expect("the dialog").naming,
        "neutral",
        "the caption has the keys"
    );
    click(cx, ".attachment.original_quality");
    answer(&asked, cx, picture(2, "fox.jpg", false));
    assert!(dialog(&workspace, cx).expect("the dialog").original_quality);
    click(cx, ".attachment.send");
    {
        let asked = held(&asked);
        let sent: Vec<_> = asked.sent.iter().map(|s| s.item).collect();
        assert_eq!(sent, [2]);
        assert_eq!(asked.sent[0].name, NameMode::Neutral);
        assert_eq!(asked.discarded, [1], "the first run's item");
    }
    assert_eq!(dialog(&workspace, cx), None);

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_review(panel, vec![1], "fox.jpg".to_owned(), window, cx);
    });
    settle(cx);
    answer(&asked, cx, picture(3, "fox.jpg", false));
    click(cx, ".attachment.cancel");
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(held(&asked).discarded, [1, 3]);
}

/// The four ways to name a file, by keys alone and by clicks alone: the
/// name that is sent is shown for each, the step to the next one goes round,
/// and what a hash tells is said beside it (D583).
#[gpui::test]
fn a_file_is_named_by_keys_or_by_clicks(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let naming = ws.review_snap(panel, cx).expect("the dialog").naming;
            (naming, ws.review_shown(panel).expect("a name"))
        })
    };
    let hexadecimal = |name: &str| {
        let digits = name.strip_suffix(".jpg").expect("its type");
        digits.len() == 16 && digits.bytes().all(|b| b.is_ascii_hexdigit())
    };
    assert_eq!(shown(cx), ("neutral", "image.jpg".to_owned()));
    let mut by_key = Vec::new();
    for key in ["alt-2", "alt-3", "alt-4", "alt-1"] {
        cx.simulate_keystrokes(key);
        settle(cx);
        by_key.push(shown(cx));
    }
    let words: Vec<_> = by_key.iter().map(|(naming, _)| *naming).collect();
    assert_eq!(words, ["random", "hash", "original", "neutral"]);
    let (random, hash) = (&by_key[0].1, &by_key[1].1);
    assert!(hexadecimal(random) && hexadecimal(hash) && random != hash);
    assert_eq!(by_key[2].1, "fox.jpg");

    let mut by_step = Vec::new();
    let mut by_click = Vec::new();
    for _step in 0..4 {
        cx.simulate_keystrokes("alt-n");
        settle(cx);
        by_step.push(shown(cx));
    }
    for way in ["random", "hash", "original", "neutral"] {
        click(cx, &format!(".attachment.name.{way}"));
        by_click.push(shown(cx));
    }
    assert_eq!(by_step, by_key, "a random name is drawn once for a file");
    assert_eq!(by_click, by_key);

    click(cx, ".attachment.name.random");
    click(cx, ".attachment.send");
    assert_eq!(held(&asked).sent[0].name, NameMode::Random);
}

/// Under a hash the dialog says what the name tells, and more where the file
/// is sent as the user gave it: the name is then that file's own hash
/// (Q871).
#[gpui::test]
fn what_a_hash_tells_is_said_beside_it(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let note =
        |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.review_name_note(panel));
    for unchanged in [false, true] {
        attach(&workspace, cx, panel, "fox.jpg");
        let made = picture(1, "fox.jpg", false);
        // The hash of the file as given: of the bytes sent, or of others.
        let given = if unchanged { super::NOTE_HASH } else { [0; 32] };
        let reviewed = Reviewed::new("fox.jpg", given, super::note());
        answer(&asked, cx, Review { reviewed, ..made });
        assert_eq!(note(cx), None, "the neutral name tells nothing");
        cx.simulate_keystrokes("alt-3");
        settle(cx);
        let said = note(cx).expect("a hash tells something");
        assert!(said.starts_with("Whoever sees this name twice"));
        assert_eq!(said.contains("whoever has the file already"), unchanged);
        cx.dispatch_action(review::Cancel);
        settle(cx);
    }
}

/// A way the system gave no random bytes for cannot be sent: nothing stands
/// in for the name.
#[gpui::test]
fn a_file_without_random_bytes_is_not_sent_at_random(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    let review = Review {
        drawn: None,
        ..picture(1, "fox.jpg", false)
    };
    answer(&asked, cx, review);
    cx.dispatch_action(review::NameRandom);
    cx.dispatch_action(review::Send);
    settle(cx);
    assert_eq!(held(&asked).sent.len(), 0);
    let shown = dialog(&workspace, cx).expect("it stays");
    assert_eq!((shown.naming, shown.sending), ("random", false));
    let said = "Refused: the system gave no random name. Choose another way to name it";
    let status = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| ws.status.as_ref().map(ToString::to_string))
    };
    assert_eq!(status(cx).as_deref(), Some(said));
    cx.dispatch_action(review::NameHash);
    cx.dispatch_action(review::Send);
    settle(cx);
    assert_eq!(held(&asked).sent[0].name, NameMode::Hash);
}

/// Closing the panel drops its dialog, and the account forgets the item:
/// one that was prepared, and one whose step still runs.
#[gpui::test]
fn a_closed_panel_gives_its_item_up(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    for (item, answered) in [(1, true), (2, false)] {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        settle(cx);
        let panel = focused(&workspace, cx);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_review(panel, vec![1], "fox.jpg".to_owned(), window, cx);
        });
        settle(cx);
        if answered {
            answer(&asked, cx, picture(item, "fox.jpg", false));
        }
        cx.dispatch_action(crate::actions::Close);
        settle(cx);
        if !answered {
            answer(&asked, cx, picture(item, "fox.jpg", false));
        }
        assert_eq!(held(&asked).discarded.last(), Some(&item));
    }
}

/// A file that arrives after the user went on to another panel opens its
/// dialog without the keys, which the other panel's dialog keeps: `Send`
/// sends what is typed under. The keys go to it once its panel is focused.
#[gpui::test]
fn a_late_file_does_not_take_the_keys_of_another_panel(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let first = focused(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
        ws.open_room(0, RoomKey(2), beside, window, cx);
    });
    settle(cx);
    let second = focused(&workspace, cx);
    assert_ne!(first, second);
    attach(&workspace, cx, second, "second.jpg");
    answer(&asked, cx, picture(2, "second.jpg", false));
    attach(&workspace, cx, first, "first.jpg");
    answer(&asked, cx, picture(1, "first.jpg", false));
    cx.simulate_input("words");
    settle(cx);
    let chars = |cx: &mut VisualTestContext, panel| {
        cx.update(|_, cx| workspace.read(cx).review_snap(panel, cx))
            .map(|snap| snap.caption_chars)
    };
    assert_eq!((chars(cx, first), chars(cx, second)), (Some(0), Some(5)));
    cx.dispatch_action(review::Send);
    settle(cx);
    {
        let asked = held(&asked);
        let sent: Vec<_> = asked
            .sent
            .iter()
            .map(|s| (s.item, s.caption.as_deref()))
            .collect();
        assert_eq!(sent, [(2, Some("words"))]);
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.activate_panel(first, window, cx);
    });
    settle(cx);
    cx.simulate_input("abc");
    settle(cx);
    assert_eq!(chars(cx, first), Some(3), "its panel has the keys now");
}

/// While the send-as question waits, the dialog cannot be changed, so what
/// goes is what it shows. Saying no gives the dialog back; cancelling the
/// dialog takes the question with it.
#[gpui::test]
fn what_waits_for_a_confirmation_is_what_the_dialog_shows(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    held(&asked).holds_sends = true;
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    cx.dispatch_action(review::NameOriginal);
    cx.dispatch_action(review::Send);
    settle(cx);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    click(cx, ".attachment.name.hash");
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(
        (shown.naming, shown.sending),
        ("original", true),
        "it cannot be changed"
    );

    cx.dispatch_action(crate::accounts::send_as::Cancel);
    settle(cx);
    assert!(!dialog(&workspace, cx).expect("the dialog").sending);
    cx.simulate_keystrokes("alt-n");
    settle(cx);
    assert_eq!(
        dialog(&workspace, cx).expect("the dialog").naming,
        "neutral"
    );
    cx.dispatch_action(review::Send);
    settle(cx);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    cx.dispatch_action(crate::accounts::send_as::Confirm);
    settle(cx);
    answer_send(&asked, cx, Ok(()));
    let kept: Vec<bool> = held(&asked)
        .sent
        .iter()
        .map(|s| s.name == NameMode::Original)
        .collect();
    assert_eq!(kept, [true, false, false]);
    assert_eq!(dialog(&workspace, cx), None);

    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(2, "fox.jpg", false));
    cx.dispatch_action(review::Send);
    settle(cx);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    click(cx, ".attachment.cancel");
    let waits = cx.update(|_, cx| {
        let ui = workspace.read(cx).timeline_ui.get(&panel);
        ui.is_some_and(|ui| ui.send_confirm.is_some())
    });
    assert!(!waits, "a question about a file that is gone");
    assert_eq!(held(&asked).discarded, [2]);
}

/// A file dropped while another's send is under way is refused with a
/// sentence, and the answer to that send closes its own dialog alone. A
/// send that failed leaves the dialog as it was.
#[gpui::test]
fn a_send_under_way_keeps_its_dialog(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    held(&asked).holds_sends = true;
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    cx.dispatch_action(review::Send);
    settle(cx);
    attach(&workspace, cx, panel, "owl.jpg");
    assert_eq!(held(&asked).files.len(), 1, "the second file waits");
    assert_eq!(held(&asked).discarded, [0; 0]);
    answer_send(&asked, cx, Err(SendError::Gone));
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert!(!shown.sending);

    cx.dispatch_action(review::Send);
    settle(cx);
    cx.dispatch_action(review::Cancel);
    settle(cx);
    attach(&workspace, cx, panel, "owl.jpg");
    answer(&asked, cx, picture(2, "owl.jpg", false));
    answer_send(&asked, cx, Ok(()));
    assert!(dialog(&workspace, cx).is_some(), "the first file's answer");
}

/// What a strip left behind can be confirmed, as what was found in a file
/// left as it is can; where the room refuses it, nothing can.
#[gpui::test]
fn what_a_strip_leaves_can_be_confirmed(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    for (item, unstrippable, sends) in [(1, Unstrippable::Refuse, 0), (2, Unstrippable::Ask, 1)] {
        attach(&workspace, cx, panel, "song.mp3");
        let mut left = picture(item, "song.mp3", true);
        left.done = Done::Processed;
        left.room.unstrippable = unstrippable;
        answer(&asked, cx, left);
        cx.dispatch_action(review::ConfirmFindings);
        settle(cx);
        let confirmed = dialog(&workspace, cx).expect("the dialog").confirmed;
        assert_eq!(confirmed, sends == 1);
        cx.dispatch_action(review::Send);
        settle(cx);
        if sends == 1 {
            let asked = held(&asked);
            assert_eq!(
                asked.sent.last().map(|s| s.confirmed.clone()),
                Some(vec![4])
            );
        }
    }
}

/// Of a file that Kyubi has no parser for the dialog says that it can't tell
/// what is hidden in it, and a send names it as confirmed only once the user
/// has done that (Q186). The actor refuses the send that doesn't.
#[gpui::test]
fn a_file_that_is_not_read_goes_only_after_it_is_confirmed(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    for (item, confirms) in [(1, false), (2, true)] {
        attach(&workspace, cx, panel, "clip.webm");
        let mut clip = picture(item, "clip.webm", false);
        clip.sniffed = Sniffed {
            stem: Stem::Video,
            mime: Some(MimeKey::Webm),
        };
        clip.mime_type = "video/webm";
        clip.done = Done::Ask;
        clip.findings = vec![Finding {
            id: 0,
            kind: FindingKind::Unknown,
        }];
        (clip.picture, clip.dimensions) = (None, None);
        answer(&asked, cx, clip);

        let tree = cx.update(|window, _| window.debug_a11y_tree_json());
        let tree = tree.expect("a screen reader is connected");
        assert!(tree.contains("tell you what is hidden in it"), "it says so");
        if confirms {
            cx.dispatch_action(review::ConfirmFindings);
            settle(cx);
        }
        cx.dispatch_action(review::Send);
        settle(cx);
        let sent = held(&asked)
            .sent
            .last()
            .map(|s| (s.item, s.confirmed.len()));
        assert_eq!(sent, Some((item, usize::from(confirms))));
    }
}

/// Holding the key for original quality runs the step once more, not once
/// a press: the last choice counts.
#[gpui::test]
fn one_step_runs_at_a_time(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    for _ in 0..5 {
        cx.dispatch_action(review::ToggleOriginalQuality);
    }
    settle(cx);
    assert_eq!(held(&asked).files.len(), 1);
    answer(&asked, cx, picture(1, "fox.jpg", false));
    assert_eq!(held(&asked).files.len(), 2);
    assert_eq!(held(&asked).discarded, [1]);
    assert_eq!(dialog(&workspace, cx).expect("it").stage, "preparing");
    answer(&asked, cx, picture(2, "fox.jpg", false));
    let shown = dialog(&workspace, cx).expect("the dialog");
    assert_eq!(shown.stage, "ready");
    assert!(shown.original_quality);
    assert_eq!(held(&asked).files.len(), 2);
}

/// The dialog says that a picture is too large to be shown.
#[gpui::test]
fn what_is_not_pictured_is_said(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let note = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let draft = workspace.read(cx).review_dialogs.dialogs.get(&panel);
            draft.and_then(super::super::attachment_review::ReviewDraft::note)
        })
    };
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    assert_eq!(note(cx), None);
    let mut large = picture(2, "fox.jpg", false);
    large.picture = None;
    attach(&workspace, cx, panel, "large.jpg");
    answer(&asked, cx, large);
    assert!(note(cx).is_some_and(|said| said.contains("large")));
}

/// An animation plays in the dialog as it would be sent (D750): its key asks
/// the account for the item that is held, and for no file of the server's.
#[gpui::test]
fn an_animation_plays_in_the_dialog(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    cx.update(|window, _| window.activate_window());
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    cx.simulate_keystrokes("alt-p");
    settle(cx);
    assert!(held(&asked).plays.is_empty(), "it does not move");

    let mut moving = picture(2, "fox.gif", false);
    moving.animated = true;
    attach(&workspace, cx, panel, "fox.gif");
    answer(&asked, cx, moving);
    draw(cx);
    assert!(held(&asked).plays.is_empty(), "nobody asked for it");
    cx.simulate_keystrokes("alt-p");
    settle(cx);
    draw(cx);
    settle(cx);
    assert_eq!(held(&asked).plays, [2]);
}

/// The lines stand beside the picture where the panel has room for both,
/// and under it in a narrow one, where they would get a word each.
#[gpui::test]
fn the_lines_go_under_the_picture_in_a_narrow_panel(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    attach(&workspace, cx, panel, "photo.jpg");
    let mut review = picture(1, "photo.jpg", false);
    review.picture = Some(Arc::new(PreviewPixels {
        width: 300,
        height: 200,
        rgba: vec![0; 300 * 200 * 4],
        moves: None,
    }));
    answer(&asked, cx, review);
    let lines: &'static str = format!("attachment-lines-{panel}").leak();
    for (width, beside) in [(1200., true), (340., false)] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(900.)));
        draw(cx);
        let shown = cx.debug_bounds("attachment-picture").expect("a picture");
        let lines = cx.debug_bounds(lines).expect("its lines");
        assert_eq!(lines.left() >= shown.right(), beside, "{width}: {lines:?}");
        assert_eq!(lines.top() < shown.bottom(), beside, "{width}: {lines:?}");
        assert!(lines.size.width >= gpui::px(200.), "{width}: {lines:?}");
    }
}

/// Has the draft of the focused panel answer `row`, which its timeline has.
fn reply_to(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, row: u64) {
    let panel = focused(workspace, cx);
    workspace.update(cx, |ws, cx| {
        let target = Target {
            acct: ws.accounts.first().expect("the account").acct,
            room: RoomKey(1),
        };
        ws.timeline_ui.entry(panel).or_default().reply_to = Some(ReplyTo::of(row, target));
        cx.notify();
    });
    settle(cx);
}

/// The focused panel's draft and the row it answers.
fn draft(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<String>, Option<RowKey>) {
    let panel = focused(workspace, cx);
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let composer = ws.composers.get(&panel);
        let reply = ws.timeline_ui.get(&panel).and_then(|ui| ui.reply_to);
        (
            composer.map(|c| c.read(cx).value().to_string()),
            reply.map(|reply| reply.row),
        )
    })
}

/// A file goes out as the answer to the message the composer replies to, as
/// a text would, and the dialog says so. The reply is then done, and what
/// was typed stays (B1060). Another message's file answers nothing.
#[gpui::test]
fn a_file_answers_what_the_draft_answers(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let row = message_row(5, false);
    feed(&workspace, cx, vec![VectorDiff::PushBack { value: row }]);
    settle(cx);
    cx.simulate_input("later");
    settle(cx);
    let said = |cx: &mut VisualTestContext| {
        draw(cx);
        cx.debug_bounds("attachment-reply").is_some()
    };

    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    assert!(!said(cx));
    // Also a reply chosen while the dialog is open.
    reply_to(&workspace, cx, 5);
    assert!(dialog(&workspace, cx).expect("the dialog").replies);
    assert!(said(cx), "the dialog names the reply");
    cx.dispatch_action(review::Send);
    settle(cx);
    assert_eq!(held(&asked).to, [(None, Some(RowKey(5)), false)]);
    assert_eq!(draft(&workspace, cx), (Some("later".to_owned()), None));
    assert_eq!(dialog(&workspace, cx), None);

    attach(&workspace, cx, panel, "owl.jpg");
    answer(&asked, cx, picture(2, "owl.jpg", false));
    reply_to(&workspace, cx, 5);
    workspace.update(cx, |ws, cx| {
        let draft = ws.review_dialogs.dialogs.get_mut(&panel).expect("it");
        draft.forwarded = true;
        cx.notify();
    });
    assert!(!said(cx));
    cx.dispatch_action(review::Send);
    settle(cx);
    assert_eq!(held(&asked).to.last(), Some(&(None, None, false)));
    assert_eq!(draft(&workspace, cx).1, Some(RowKey(5)), "it still waits");
}

/// The dialog of a file that answers a message has the reply's bell as a box
/// to tick, by click and by key, and the file goes as it says (D695). A file
/// that answers nothing has none.
#[gpui::test]
fn the_dialog_has_the_bell_of_the_reply(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let row = message_row(5, false);
    feed(&workspace, cx, vec![VectorDiff::PushBack { value: row }]);
    let box_drawn = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let drawn = Pressables::drawn(window, cx);
            drawn.iter().any(|d| d.id.ends_with("attachment.bell"))
        })
    };
    let notifies = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel);
            ui.and_then(|ui| ui.reply_to).map(|reply| reply.notify)
        })
    };
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    assert!(!box_drawn(cx));
    cx.simulate_keystrokes("alt-i");
    settle(cx);

    reply_to(&workspace, cx, 5);
    assert!(box_drawn(cx));
    assert_eq!(notifies(cx), Some(true));
    super::click(cx, "attachment.bell");
    assert_eq!(notifies(cx), Some(false));
    cx.simulate_keystrokes("alt-i");
    settle(cx);
    assert_eq!(notifies(cx), Some(true));
    cx.simulate_keystrokes("alt-i");
    settle(cx);
    cx.dispatch_action(review::Send);
    settle(cx);
    assert_eq!(held(&asked).to, [(None, Some(RowKey(5)), false)]);
    assert_eq!(held(&asked).notify, [false]);
}

/// A file that did not go leaves the reply and its dialog as they were; so
/// does the question of `writing.composer.confirm_send` when the answer is no.
#[gpui::test]
fn a_file_that_did_not_go_still_answers(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    held(&asked).holds_sends = true;
    let panel = focused(&workspace, cx);
    let row = message_row(5, false);
    feed(&workspace, cx, vec![VectorDiff::PushBack { value: row }]);
    reply_to(&workspace, cx, 5);
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(1, "fox.jpg", false));
    for outcome in [SendError::Gone, SendError::ConfirmSend] {
        cx.dispatch_action(review::Send);
        settle(cx);
        answer_send(&asked, cx, Err(outcome));
        cx.dispatch_action(crate::accounts::send_as::Cancel);
        settle(cx);
        let shown = dialog(&workspace, cx).expect("the dialog");
        assert!(shown.replies && !shown.sending);
        assert_eq!(draft(&workspace, cx).1, Some(RowKey(5)));
    }
    cx.dispatch_action(review::Send);
    settle(cx);
    answer_send(&asked, cx, Ok(()));
    assert_eq!(held(&asked).to, [(None, Some(RowKey(5)), false); 3]);
    assert_eq!(draft(&workspace, cx).1, None);
}

/// What is on its way answers what it answered when it was sent, and the
/// dialog says so though the composer answers another message by then. A file
/// dropped before its account asked about it brings up no question, nor does
/// one whose workspace was left.
#[gpui::test]
fn the_dialog_names_the_message_the_file_answers(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    held(&asked).holds_sends = true;
    let panel = focused(&workspace, cx);
    let another = TimelineRow {
        sender_name: "Dave".to_owned(),
        ..message_row(6, false)
    };
    let rows = [message_row(5, false), another];
    let rows = rows.map(|value| VectorDiff::PushBack { value });
    feed(&workspace, cx, rows.into());
    let says = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let draft = ws.review_dialogs.dialogs.get(&panel)?;
            let whose = ws.review_reply(ws.messages_in(panel)?, draft)?;
            Some(whose.text(Reader::Eye).to_owned())
        })
    };
    let waits = |cx: &mut VisualTestContext| {
        workspace.read_with(cx, |ws, _| {
            let ui = ws.timeline_ui.get(&panel);
            ui.is_some_and(|ui| ui.send_confirm.is_some())
        })
    };
    let review = |cx: &mut VisualTestContext, item| {
        reply_to(&workspace, cx, 5);
        attach(&workspace, cx, panel, "fox.jpg");
        answer(&asked, cx, picture(item, "fox.jpg", false));
        cx.dispatch_action(review::Send);
        settle(cx);
    };

    review(cx, 1);
    reply_to(&workspace, cx, 6);
    assert_eq!(says(cx).as_deref(), Some("Carol"));
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    assert_eq!(says(cx).as_deref(), Some("Carol"));
    cx.dispatch_action(crate::accounts::send_as::Cancel);
    settle(cx);
    assert_eq!(
        says(cx).as_deref(),
        Some("Dave"),
        "what it would answer now"
    );
    cx.dispatch_action(review::Cancel);

    review(cx, 2);
    cx.dispatch_action(review::Cancel);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    assert!(!waits(cx), "a question about a file that is gone");

    review(cx, 3);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    assert!(waits(cx));
    workspace.update_in(cx, |ws, window, cx| {
        ws.apply_preset(Preset::Classic, window, cx);
        let previous = ws.session.previous.as_ref().expect("what was left");
        let mut left = previous.timelines.ui.values();
        assert!(left.all(|ui| ui.send_confirm.is_none()));
    });
    assert!(!waits(cx));
}

/// Which part of the dialog has the keys, by the end of its ID.
fn keys_on(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Control> {
    let panel = focused(workspace, cx);
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        ws.review_dialogs.dialogs.get(&panel)?.keys_on(window, cx)
    })
}

/// In the caption `enter` sends and `shift-enter` makes a new line, as in
/// the composer. `tab` goes to the buttons, to the one that sends first, and
/// around; `enter` and `space` press the one that has the keys, and nothing
/// else does.
#[gpui::test]
fn the_dialog_works_by_keys(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let keys = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        settle(cx);
    };
    attach(&workspace, cx, panel, "fox.jpg");
    cx.simulate_input("one");
    keys(cx, "enter");
    assert_eq!(held(&asked).sent.len(), 0);
    let why = workspace.read_with(cx, |ws, _| ws.status.as_deref().map(str::to_owned));
    assert!(why.is_some_and(|why| why.contains("still being processed")));
    answer(&asked, cx, picture(1, "fox.jpg", false));
    keys(cx, "shift-enter");
    cx.simulate_input("two");
    keys(cx, "enter");
    let caption = held(&asked).sent.last().and_then(|s| s.caption.clone());
    assert_eq!(caption.as_deref(), Some("one\ntwo"));
    assert_eq!(dialog(&workspace, cx), None);

    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(2, "fox.jpg", true));
    assert_eq!(keys_on(&workspace, cx), Some(Control::Caption));
    let around = [
        Control::Send,
        Control::Cancel,
        Control::OriginalQuality,
        Control::Confirm,
        Control::Name(NameMode::Neutral),
        Control::Name(NameMode::Random),
        Control::Name(NameMode::Hash),
        Control::Name(NameMode::Original),
        Control::Caption,
    ];
    for control in around {
        keys(cx, "tab");
        assert_eq!(keys_on(&workspace, cx), Some(control));
    }
    for control in around.into_iter().rev().skip(1) {
        keys(cx, "shift-tab");
        assert_eq!(keys_on(&workspace, cx), Some(control));
    }
    // GPUI presses what has the keys when `space` is let go.
    let space = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("space");
        let keystroke = gpui::Keystroke::parse("space").expect("a key");
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
        settle(cx);
    };
    // From the one that sends back to the last way to name the file, and to
    // the box that confirms.
    keys(cx, "shift-tab shift-tab");
    space(cx);
    let original = Control::Name(NameMode::Original);
    assert_eq!(keys_on(&workspace, cx), Some(original));
    assert_eq!(
        dialog(&workspace, cx).expect("the dialog").naming,
        "original"
    );
    keys(cx, "shift-tab shift-tab shift-tab shift-tab");
    space(cx);
    assert_eq!(keys_on(&workspace, cx), Some(Control::Confirm));
    assert!(dialog(&workspace, cx).expect("the dialog").confirmed);
    // The box that had the keys goes with what it was about.
    keys(cx, "alt-q");
    assert_eq!(keys_on(&workspace, cx), Some(Control::Caption));
    answer(&asked, cx, picture(3, "fox.jpg", false));
    assert_eq!(held(&asked).sent.len(), 1);
    keys(cx, "tab enter");
    let sent = held(&asked).sent.last().map(|s| (s.item, s.name));
    assert_eq!(sent, Some((3, NameMode::Original)));
    assert_eq!(dialog(&workspace, cx), None);

    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(4, "fox.jpg", false));
    keys(cx, "tab escape");
    assert_eq!(dialog(&workspace, cx), None, "escape works on a button");
    attach(&workspace, cx, panel, "fox.jpg");
    answer(&asked, cx, picture(5, "fox.jpg", false));
    keys(cx, "tab tab enter");
    assert_eq!(dialog(&workspace, cx), None);
    assert_eq!(held(&asked).sent.len(), 2);
}

/// Thread 7 of room 1, in a panel that has the focus, its composer with the
/// keys.
fn open_thread(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    settle(cx);
    write(workspace, cx);
}

/// Gives the keys to the focused panel's composer.
fn write(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        let at = ws.messages_at(ws.layout.focused_panel());
        ws.focus_composer_at(at.expect("a room or a thread"), window, cx);
    });
    settle(cx);
}

/// A file is attached in a thread as in a room, pasted or dropped there, and
/// goes to the thread, once the user has answered what the thread's panel
/// asks: first about its root, which another account's keys decrypted, then
/// for `writing.composer.confirm_send`.
#[gpui::test]
fn a_file_goes_to_the_thread_it_was_attached_in(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    open_thread(&workspace, cx);
    held(&asked).holds_sends = true;
    let image = || {
        let bytes = Image::from_bytes(ImageFormat::Png, vec![7]);
        vec![ClipboardEntry::Image(bytes)]
    };
    paste(cx, image());
    answer(&asked, cx, picture(1, "", false));
    assert_eq!(held(&asked).prepared, [Some(ThreadKey(7))]);
    cx.simulate_input("words");
    cx.simulate_keystrokes("enter");
    settle(cx);
    let asks = |cx: &mut VisualTestContext| thread_waiting(&workspace, cx).map(|(what, _)| what);
    answer_send(&asked, cx, Err(SendError::RootNeedsConfirmation));
    assert_eq!(asks(cx).as_deref(), Some("pooled_thread_reply"));
    assert!(dialog(&workspace, cx).expect("the dialog").sending);
    cx.simulate_keystrokes("enter");
    settle(cx);
    answer_send(&asked, cx, Err(SendError::ConfirmSend));
    assert_eq!(asks(cx).as_deref(), Some("attachment"));
    // No: the dialog can be changed, and sent, again.
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(asks(cx), None);
    assert!(!dialog(&workspace, cx).expect("the dialog").sending);
    assert_eq!(keys_on(&workspace, cx), Some(Control::Caption));
    cx.simulate_keystrokes("enter");
    settle(cx);
    answer_send(&asked, cx, Ok(()));
    assert_eq!(dialog(&workspace, cx), None);
    let there = |confirmed| (Some(ThreadKey(7)), None, confirmed);
    assert_eq!(held(&asked).to, [there(false), there(true), there(false)]);

    // Dropping the dialog takes the question with it.
    write(&workspace, cx);
    paste(cx, image());
    answer(&asked, cx, picture(2, "", false));
    cx.simulate_keystrokes("enter");
    settle(cx);
    answer_send(&asked, cx, Err(SendError::RootNeedsConfirmation));
    click(cx, ".attachment.cancel");
    assert_eq!((dialog(&workspace, cx), asks(cx)), (None, None));
    assert_eq!(held(&asked).discarded, [2]);
}

/// A thread's composer has the button that attaches a file, and a file
/// dropped on the thread is attached there and not in the room beside it.
#[gpui::test]
fn a_file_dropped_on_a_thread_is_for_the_thread(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("kyubi-drop-{}", AcctId::new_random()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let path = dir.join("fox.png");
    std::fs::write(&path, b"a picture").expect("a file");
    let (workspace, cx, asked) = open(cx);
    open_thread(&workspace, cx);
    let panel = focused(&workspace, cx);
    let button = format!("kyubi.panel.thread.{panel}.attach");
    let position = drawn(cx, &button).expect("the thread's button");
    cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(vec![path].into()),
    });
    draw(cx);
    cx.simulate_event(FileDropEvent::Submit { position });
    settle(cx);
    std::fs::remove_dir_all(&dir).expect("removed");
    assert!(dialog(&workspace, cx).is_some());
    assert_eq!(held(&asked).prepared, [Some(ThreadKey(7))]);
}

/// The dialog says what is sent of an SVG, and whether its picture may leave
/// out some of its text (D1375); of any other file it says neither.
#[gpui::test]
fn the_dialog_says_what_an_svg_is_sent_as(cx: &mut TestAppContext) {
    let (workspace, cx, asked) = open(cx);
    let panel = focused(&workspace, cx);
    let ways = [SvgGoes::Picture, SvgGoes::Itself, SvgGoes::File];
    let ways = ways.map(|goes| {
        let missing_text = goes == SvgGoes::Picture;
        Some(SvgReview { goes, missing_text })
    });
    for svg in ways.into_iter().chain([None]) {
        attach(&workspace, cx, panel, "fox.svg");
        let review = Review {
            svg,
            ..picture(1, "fox.svg", false)
        };
        answer(&asked, cx, review);
        let said = cx.debug_bounds("attachment-line-svg").is_some();
        let missing = cx.debug_bounds("attachment-line-svg_text").is_some();
        assert_eq!(said, svg.is_some(), "{svg:?}");
        assert_eq!(missing, svg.is_some_and(|svg| svg.missing_text), "{svg:?}");
        cx.dispatch_action(review::Cancel);
        settle(cx);
    }
}
