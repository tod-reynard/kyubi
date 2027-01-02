// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of text files (D570, D571): the first lines on a message's card
//! (`texts.rs`) and the whole of one in the media viewer (`text_page.rs`):
//! what the account's actor is asked for, what comes of its answers, and what
//! the keys and the mouse do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gpui::{ClipboardItem, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::text_file::text_claim;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowPool, TimelineRow};
use kyubi_matrix::account::texts::{NoText, TextHead, WholeText};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::link_opener::actions as link;
use super::super::media_viewer::actions as viewer;
use super::rich::{draw, html_row, rich, shown_with, status};
use crate::snapshot::ViewerSnap;

pub(in crate::workspace) type Whole = oneshot::Sender<Result<WholeText, NoText>>;

/// What the actor was asked for.
#[derive(Default)]
pub(in crate::workspace) struct Asked {
    heads: Vec<u64>,
    pub(in crate::workspace) whole: Vec<(u64, Whole)>,
    /// Whether anything of a file was asked for in another way.
    other: usize,
}

pub(in crate::workspace) struct Holding {
    pub(in crate::workspace) acct: AcctId,
    pub(in crate::workspace) asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Holding {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::PreviewTexts { wants } => {
                asked.heads.extend(wants.iter().map(|want| want.file.0));
            }
            Command::ViewText { file, done, .. } => asked.whole.push((file.0, done)),
            Command::ViewImage { .. } | Command::FetchFile { .. } => asked.other += 1,
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message with the file `name`, whose key is its row's.
pub(in crate::workspace) fn file_row(key: u64, name: &str) -> TimelineRow {
    let mut row = html_row(key, name, "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.file = Some(RowFile {
            file: FileKey(key),
            kind: FileKind::File,
            name: Arc::from(name),
            bytes: Some(2_000),
            length: None,
            captioned: false,
            text: text_claim(name, ""),
            drawing: None,
        });
    }
    row
}

struct Shown<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
    asked: Arc<Mutex<Asked>>,
}

/// Room 1 open with a program (row 3), an archive (row 4) and a Markdown file
/// (row 5), which is selected.
fn shown(cx: &mut TestAppContext) -> Shown<'_> {
    shown_rows(
        cx,
        vec![
            file_row(3, "fox.rs"),
            file_row(4, "foxes.zip"),
            file_row(5, "notes.md"),
        ],
    )
}

fn shown_rows(cx: &mut TestAppContext, rows: Vec<TimelineRow>) -> Shown<'_> {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Holding {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let (workspace, cx, panel) = shown_with(cx, handle, rows, 5);
    let mut shown = Shown {
        workspace,
        cx,
        panel,
        asked,
    };
    shown.settle();
    shown.cx.update(|window, cx| {
        shown
            .workspace
            .update(cx, |ws, cx| ws.sync_focus(window, cx));
    });
    shown.settle();
    shown
}

impl Shown<'_> {
    fn settle(&mut self) {
        draw(self.cx);
        self.cx.run_until_parked();
        draw(self.cx);
    }

    fn run(&mut self, action: impl gpui::Action) {
        self.cx.dispatch_action(action);
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn asked(&self) -> std::sync::MutexGuard<'_, Asked> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The account answers the card of file `key`.
    fn head(&mut self, key: u64, answer: Result<(&str, usize), NoText>) {
        let event = AccountEvent::TextPreview {
            file: FileKey(key),
            room: RoomKey(1),
            answer: answer.map(|(lines, left)| TextHead {
                lines: Arc::from(lines),
                left,
            }),
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        self.settle();
    }

    /// The account answers the viewer.
    fn whole(&mut self, answer: Result<&str, NoText>) {
        let last = self.asked().whole.pop();
        let (_, done) = last.expect("a text was asked for");
        let answer = answer.map(|text| WholeText(Arc::from(text)));
        assert!(done.send(answer).is_ok(), "the viewer waits");
        self.settle();
    }

    /// What the card of row `key` shows.
    fn card(&mut self, key: u64) -> Option<&'static str> {
        rich(&self.workspace, self.cx, key).and_then(|rich| rich.text)
    }

    fn viewer(&mut self) -> Option<ViewerSnap> {
        let workspace = self.workspace.clone();
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).viewer)
    }

    /// The row the viewer shows, its state, and what a text is shown as.
    fn viewing(&mut self) -> Option<(u64, &'static str, Option<&'static str>)> {
        let viewer = self.viewer()?;
        Some((viewer.row?, viewer.image, viewer.text))
    }

    fn line(&mut self) -> Option<u32> {
        self.viewer().and_then(|viewer| viewer.line)
    }

    fn status(&mut self) -> Option<String> {
        status(&self.workspace, self.cx)
    }

    fn copied(&mut self) -> Option<String> {
        let copied = self.cx.read_from_clipboard();
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(String::new()));
        copied.and_then(|item| item.text())
    }

    fn bounds(&mut self, selector: String) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.cx.debug_bounds(Box::leak(selector.into_boxed_str()))
    }
}

/// `count` lines, each with its number.
fn lines(count: usize) -> String {
    (1..=count)
        .map(|n| ["line ", &n.to_string(), "\n"].concat())
        .collect()
}

/// A drawn card asks its account for the first lines once, and shows them
/// when they come. A file that claims nothing asks for nothing, and one with
/// none to show stays the card it was.
#[gpui::test]
fn a_card_shows_the_first_lines(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let mut heads = shown.asked().heads.clone();
    heads.sort_unstable();
    assert_eq!(heads, [3, 5]);
    assert_eq!(shown.card(3), Some("loading"));
    assert_eq!(shown.card(4), None);
    let card = |shown: &mut Shown<'_>, key| {
        let panel = shown.panel;
        let bounds = shown.bounds(format!("file-{panel}-{key}"));
        bounds.expect("the card is drawn").size
    };
    let (small, other) = (card(&mut shown, 3), card(&mut shown, 5));

    shown.head(3, Ok(("fn main() {\n\t\u{202e}\n}", 7)));
    assert_eq!(shown.card(3), Some("shown"));
    let large = card(&mut shown, 3);
    assert!(large.height > small.height + px(50.), "{large:?} {small:?}");
    for (why, name) in [
        (NoText::Held, "held"),
        (NoText::TooLarge, "too_large"),
        (NoText::NotText, "not_text"),
    ] {
        shown.head(5, Err(why));
        assert_eq!(shown.card(5), Some(name));
        assert_eq!(card(&mut shown, 5), other);
    }
    assert_eq!(shown.asked().heads.len(), 2, "nothing is asked for twice");
    let asked = shown.asked();
    assert_eq!((asked.whole.len(), asked.other), (0, 0));
}

/// A click on a card opens the whole file in the viewer, and `o` the selected
/// message's. The arrows step through the files that open there.
#[gpui::test]
fn a_file_opens_in_the_viewer(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let card = shown.bounds(format!("file-{}-3", shown.panel));
    let at = card.expect("the card is drawn").center();
    shown.cx.simulate_click(at, Modifiers::default());
    shown.settle();
    assert_eq!(shown.viewing(), Some((3, "loading", None)));
    let asked = shown
        .asked()
        .whole
        .iter()
        .map(|(file, _)| *file)
        .collect::<Vec<_>>();
    assert_eq!(asked, [3], "its neighbour is not asked for");
    shown.whole(Ok("fn main() {}\n"));
    assert_eq!(shown.viewing(), Some((3, "shown", Some("text"))));
    let place = shown.viewer().map(|v| (v.nth, v.count, v.line));
    assert_eq!(place, Some((Some(1), 2, Some(1))));

    shown.keys("right");
    assert_eq!(shown.viewing(), Some((5, "loading", None)));
    shown.whole(Ok("# Fox\n\nA *fox*.\n"));
    assert_eq!(shown.viewing(), Some((5, "shown", Some("document"))));
    shown.keys("right");
    assert_eq!(
        shown.viewing(),
        Some((5, "shown", Some("document"))),
        "the last"
    );
    shown.keys("escape");
    assert_eq!(shown.viewer(), None);
    shown.keys("o");
    assert_eq!(shown.viewing(), Some((5, "loading", None)));
    assert_eq!(shown.asked().other, 0);
}

/// The viewer says why it shows none, and `f5` asks once more for one that
/// failed.
#[gpui::test]
fn the_viewer_says_why_there_is_no_text(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    for (why, name) in [
        (NoText::NotText, "not_text"),
        (NoText::TooLarge, "too_large"),
        (NoText::Held, "held"),
        (NoText::Failed, "failed"),
    ] {
        shown.keys("o");
        shown.whole(Err(why));
        assert_eq!(shown.viewing(), Some((5, name, None)));
        // Nothing to copy, nor to look at in another way.
        for keys in ["y", "m", "j", "shift-g"] {
            shown.keys(keys);
        }
        assert_eq!(shown.viewing(), Some((5, name, None)));
        if why == NoText::Failed {
            shown.keys("f5");
            assert_eq!(shown.viewing(), Some((5, "loading", None)));
        }
        shown.keys("escape");
    }
}

/// The keys move down the file and back, in every preset by those it has.
#[gpui::test]
fn the_keys_move_the_page(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.run(super::super::media::actions::Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    shown.whole(Ok(&lines(1000)));
    let mut moved = |keys: &str| {
        shown.keys(keys);
        shown.line().expect("a text is shown")
    };
    assert_eq!(moved("j"), 4);
    assert_eq!(moved("down"), 7);
    assert_eq!(moved("k"), 4);
    assert_eq!(moved("up"), 1);
    assert_eq!(moved("up"), 1);
    let half = moved("ctrl-d");
    let page = moved("pagedown");
    assert!(half > 5 && page - half > half, "{half} {page}");
    assert_eq!(moved("pageup"), half);
    assert_eq!(moved("ctrl-u"), 1);
    let last = moved("shift-g");
    assert!(last > 900, "{last}");
    assert_eq!(moved("g g"), 1);
    assert_eq!(moved("end"), last);
    assert_eq!(moved("home"), 1);
}

/// `y` copies the whole file as it is, with what is drawn by its name as
/// itself, and the window's copy says so where nothing is selected.
#[gpui::test]
fn the_whole_file_is_copied(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let long = "word ".repeat(200);
    let text = format!("a\t\u{202e}b\r\n{long}\nend\n");
    shown.run(super::super::media::actions::Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    shown.whole(Ok(&text));
    shown.run(gpui_base::input::Copy);
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: no text is selected")
    );
    shown.keys("y");
    assert_eq!(shown.copied().as_deref(), Some(text.as_str()));
}

/// A window of another width wraps the lines anew and stays where it was.
#[gpui::test]
fn another_width_keeps_the_place(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.run(super::super::media::actions::Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    let line = format!("{}\n", "word ".repeat(60));
    shown.whole(Ok(&line.repeat(100)));
    for _ in 0..4 {
        shown.keys("pagedown");
    }
    let before = shown.line().expect("a text is shown");
    assert!(before > 10, "{before}");
    let wide = shown.cx.update(|window, _| window.viewport_size());
    for width in [500., 900., f32::from(wide.width)] {
        shown.cx.simulate_resize(size(px(width), wide.height));
        shown.settle();
        shown.settle();
        assert_eq!(shown.line(), Some(before), "{width}");
    }
}

/// `m` goes between a Markdown file's document and its source, and a
/// document that is past the bounds is shown as its source alone.
#[gpui::test]
fn a_document_has_a_source(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.keys("o");
    shown.whole(Ok(
        "# Fox\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<script>x</script>\n",
    ));
    let state = |shown: &mut Shown<'_>| shown.viewing().and_then(|(.., text)| text);
    assert_eq!(state(&mut shown), Some("document"));
    assert_eq!(shown.line(), None);
    shown.keys("m");
    assert_eq!(state(&mut shown), Some("source"));
    assert_eq!(shown.line(), Some(1));
    shown.keys("m");
    assert_eq!(state(&mut shown), Some("document"));
    shown.keys("escape o");

    shown.whole(Ok(&"> ".repeat(500)));
    assert_eq!(state(&mut shown), Some("source"));
    shown.keys("m");
    assert_eq!(state(&mut shown), Some("source"));
}

/// Opens the Markdown file with one link in it, and presses the link.
fn press_link(shown: &mut Shown<'_>, href: &str) {
    shown.keys("o");
    shown.whole(Ok(&format!("[fox]({href})\n")));
    let line = shown.bounds("text-viewer-0".to_owned());
    let line = line.expect("the paragraph is drawn");
    let at = point(line.left() + px(4.), line.center().y);
    shown.cx.simulate_click(at, Modifiers::default());
    shown.settle();
}

/// A web link of a document asks as one of a message does, over the viewer,
/// which stays open whatever the answer.
#[gpui::test]
fn a_link_of_a_document_asks_first(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    press_link(&mut shown, "https://example.org/fox");
    let panel = shown.panel;
    let asking = |shown: &mut Shown<'_>| {
        let ws = shown.workspace.clone();
        shown.cx.update(|_, cx| ws.read(cx).link_snap(panel))
    };
    assert_eq!(asking(&mut shown).map(|ask| ask.ask), Some("browser"));
    assert_eq!(shown.viewing(), Some((5, "shown", Some("document"))));
    // The viewer's own keys wait.
    shown.keys("m");
    assert_eq!(shown.viewing(), Some((5, "shown", Some("document"))));
    shown.keys("escape");
    assert!(asking(&mut shown).is_none());
    assert!(shown.viewer().is_some());

    let again = viewer::OpenLink {
        link: 0,
        ask: false,
    };
    shown.run(again);
    assert!(asking(&mut shown).is_some());
    shown.run(link::Copy);
    assert_eq!(shown.copied().as_deref(), Some("https://example.org/fox"));
    assert_eq!(shown.cx.opened_url(), None);
    assert!(shown.viewer().is_some());
}

/// A link to a setting in a document shows that setting, without the viewer
/// over it, and one that this version does not know leaves the viewer open
/// (D710).
#[gpui::test]
fn a_link_of_a_document_shows_a_setting(cx: &mut TestAppContext) {
    let direct = NetworkPolicy::Direct;
    super::links::settings(cx, "document", AcctId::new_random(), direct, false);
    let mut shown = shown(cx);
    let asks = |shown: &mut Shown<'_>| {
        let panel = shown.panel;
        let asks = |ws: &Workspace, _: &gpui::App| ws.link_asking(panel);
        shown.workspace.read_with(shown.cx, asks)
    };
    press_link(&mut shown, "kyubi://rooms/garden");
    let said = shown.status().expect("the reason");
    assert!(said.starts_with("Refused: this version"), "{said}");
    assert!(shown.viewer().is_some() && !asks(&mut shown));
    shown.keys("escape");

    press_link(&mut shown, "kyubi://settings/writing.composer.send_key");
    assert!(shown.viewer().is_none() && !asks(&mut shown));
    let open = super::setting_links::setting_shown(&shown.workspace, shown.cx);
    assert_eq!(open, Some("writing.composer.send_key"));
    assert_eq!(shown.cx.opened_url(), None);
}

/// A link that goes nowhere in a message goes nowhere in a file: a script's,
/// a file's and one that is relative are text.
#[gpui::test]
fn a_link_that_is_never_opened_is_text(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    for href in [
        "javascript:alert(1)",
        "file:///etc/fox",
        "../fox.md",
        "#fox",
    ] {
        press_link(&mut shown, href);
        assert!(shown.viewer().is_some(), "{href}");
        assert_eq!(shown.cx.opened_url(), None, "{href}");
        let panel = shown.panel;
        let asks = |ws: &Workspace, _: &gpui::App| ws.link_asking(panel);
        assert!(!shown.workspace.read_with(shown.cx, asks), "{href}");
        shown.keys("escape");
    }
}

/// No link of a file is followed from a message another account decrypted
/// (D46).
#[gpui::test]
fn a_pooled_messages_file_opens_no_link(cx: &mut TestAppContext) {
    let mut row = file_row(5, "notes.md");
    row.pool = Some(RowPool::Hidden {
        by: AcctId::new_random(),
    });
    let mut shown = shown_rows(cx, vec![row]);
    press_link(&mut shown, "https://example.org/fox");
    let refused = shown
        .status()
        .is_some_and(|said| said.starts_with("Refused"));
    assert!(refused);
}

/// Hint mode labels the document's links, so the keyboard has them too.
#[gpui::test]
fn hint_mode_opens_a_documents_link(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.keys("o");
    shown.whole(Ok("[fox](https://example.org/fox)\n"));
    shown.keys("secondary-j");
    let workspace = shown.workspace.clone();
    let hints = shown
        .cx
        .update(|_, cx| workspace.read(cx).snapshot(cx).hints);
    let hint = hints
        .iter()
        .find(|hint| hint.target == "kyubi.media_viewer.link.0");
    let label = hint.expect("the link has a label").label.clone();
    let keys: Vec<String> = label.chars().map(String::from).collect();
    shown.keys(&keys.join(" "));
    let panel = shown.panel;
    let asks = |ws: &Workspace, _: &gpui::App| ws.link_asking(panel);
    assert!(shown.workspace.read_with(shown.cx, asks));
    assert!(shown.viewer().is_some());
}

/// The preset without bare keys has chords for what the others have letters
/// for.
#[gpui::test]
fn the_standard_preset_has_the_viewers_chords(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.cx.update(|_, cx| {
        cx.clear_key_bindings();
        crate::keymap::bind_preset(cx, KeymapPreset::Standard);
    });
    shown.keys("enter");
    shown.whole(Ok("# Fox\n"));
    shown.keys("secondary-shift-v");
    assert_eq!(shown.viewing(), Some((5, "shown", Some("source"))));
    shown.keys("secondary-shift-c");
    assert_eq!(shown.copied().as_deref(), Some("# Fox\n"));
}

/// A file that declares no size has no preview until it was opened: then its
/// card asks once more. One that is no text does not.
#[gpui::test]
fn an_opened_file_gets_its_preview(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    let asked = |shown: &mut Shown<'_>| std::mem::take(&mut shown.asked.lock().unwrap().heads);
    asked(&mut shown);
    shown.head(3, Err(NoText::NotText));
    shown.head(5, Err(NoText::NotLoaded));
    assert_eq!(asked(&mut shown), Vec::<u64>::new());
    shown.keys("o");
    shown.whole(Ok("# Fox\n"));
    shown.keys("escape");
    shown.settle();
    assert_eq!(asked(&mut shown), [5]);
}

/// A document that shows nothing is not called empty where its file is not.
#[gpui::test]
fn a_document_of_nothing_has_its_source(cx: &mut TestAppContext) {
    let mut shown = shown(cx);
    shown.keys("o");
    shown.whole(Ok("<!-- fox -->\n"));
    assert_eq!(shown.viewing(), Some((5, "shown", Some("document"))));
    shown.keys("m");
    assert_eq!(shown.viewing(), Some((5, "shown", Some("source"))));
}

/// Files made to break a viewer are shown, or refused, without a panic: what
/// is empty, one line of a million characters, characters that turn or hide
/// others. It takes seconds and turns on the files, not on the schedule, so
/// where tests run over and over with other schedules it runs once.
#[gpui::test]
fn hostile_files_are_drawn(cx: &mut TestAppContext) {
    static RAN: AtomicBool = AtomicBool::new(false);
    if RAN.swap(true, Ordering::Relaxed) {
        return;
    }
    let mut shown = shown(cx);
    let texts = [
        String::new(),
        "\n".to_owned(),
        "\r\r\n\r".to_owned(),
        "x".repeat(300_000),
        "\u{202e}\u{2066}\u{200b}\u{feff}".repeat(2_000),
        "狐\t".repeat(5_000),
        "e\u{301}\u{301}\u{301}".repeat(5_000),
        "\n".repeat(100_000),
    ];
    for text in &texts {
        for row in [3, 5] {
            shown.run(super::super::media::actions::Open {
                panel: None,
                row: Some(row),
                drawing: None,
            });
            shown.whole(Ok(text));
            assert_eq!(shown.viewing().map(|(_, state, _)| state), Some("shown"));
            for keys in ["shift-g", "g g", "m", "shift-g"] {
                shown.keys(keys);
            }
            shown.keys("escape");
        }
    }
}
