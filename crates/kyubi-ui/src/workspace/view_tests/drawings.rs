// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of drawings in messages (`drawings.rs`, D932, D933): a code
//! block tagged `svg` is asked for and drawn, its code is a press away, the
//! settings and a spoiler hold it back, and it follows the theme. An SVG that
//! was sent as a file does the same under its card (D1376).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use kyubi_core::animation::ImageKind;
use kyubi_core::appearance::ThemeMode;
use kyubi_core::decoding::code_block::DrawingPlace;
use kyubi_decoder::Palette;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorGone, Command};
use kyubi_matrix::account::drawings::{CodeWant, DrawnAs};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels, PreviewWant};
use kyubi_matrix::account::rows::{RoomKey, RowImage, RowKey, TimelineRow};
use kyubi_matrix::account::texts::{NoText, WholeText};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::drawings::actions::ToggleDrawing;
use super::super::media::actions::Open;
use super::super::media_viewer::actions as viewer;
use super::super::rich_rows::actions::ToggleSpoilers;
use super::rich::{draw, html_row, rich, shown_with, status};
use super::text_files::{Whole, file_row};
use crate::snapshot::{ModelSnap, ViewerSnap};

/// Two drawings that say so to themselves.
const FOX: &str = "<svg><title>fox</title></svg>";
const LAKE: &str = "<svg><title>lake</title></svg>";

/// What the actor was asked for and has not answered.
#[derive(Default)]
struct Asked {
    codes: Vec<CodeWant>,
    previews: Vec<PreviewWant>,
    viewed: Vec<(String, Palette, oneshot::Sender<PreviewAnswer>)>,
    /// The cards that want the beginning of their file's text.
    heads: usize,
    /// The files the viewer wants the text of.
    texts: Vec<Whole>,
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
            Command::DrawCode { wants } => asked.codes.extend(wants),
            Command::LoadPreviews { wants } => asked.previews.extend(wants),
            Command::ViewDrawing {
                text,
                palette,
                done,
                ..
            } => asked.viewed.push((text.0.to_string(), palette, done)),
            Command::ViewImage { palette, done, .. } => {
                asked.viewed.push(("a file".to_owned(), palette, done));
            }
            Command::PreviewTexts { wants } => asked.heads += wants.len(),
            Command::ViewText { done, .. } => asked.texts.push(done),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// Room 1 with some messages.
struct Room<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    panel: u64,
    asked: Arc<Mutex<Asked>>,
}

/// The formatted body of a message of `blocks`, each a code block tagged
/// `svg`.
fn fenced(blocks: &[&str]) -> String {
    let block = |code: &&str| {
        let code = code.replace('<', "&lt;");
        format!("<pre><code class=\"language-svg\">{code}\n</code></pre>")
    };
    blocks.iter().map(block).collect()
}

/// A message of the drawings `blocks`, with `body` as its plain text.
fn message(key: u64, body: &str, blocks: &[&str]) -> TimelineRow {
    html_row(key, body, &fenced(blocks))
}

/// The preview of every image message here.
const PREVIEW: PreviewKey = PreviewKey(7);

/// An image message whose file is an SVG of `size`.
fn svg_image(key: u64, size: (u32, u32)) -> TimelineRow {
    let mut row = html_row(key, "fox.svg", "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.image = Some(RowImage {
            preview: PREVIEW,
            size: Some(size),
            bytes: None,
            captioned: false,
            sticker: false,
            moves: None,
            kind: ImageKind::Other,
            drawing: true,
        });
    }
    row
}

/// A message with the file `fox.svg`, sent as a file.
fn svg_file(key: u64) -> TimelineRow {
    let mut row = file_row(key, "fox.svg");
    let source = row.source.as_mut().and_then(Arc::get_mut);
    if let Some(file) = source.and_then(|source| source.file.as_mut()) {
        file.drawing = Some(PREVIEW);
    }
    row
}

/// `rows` with row 5 selected and the keys at them.
fn room(cx: &mut TestAppContext, rows: Vec<TimelineRow>) -> Room<'_> {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Holding {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let (workspace, cx, panel) = shown_with(cx, handle, rows, 5);
    let mut room = Room {
        workspace,
        cx,
        panel,
        asked,
    };
    let workspace = room.workspace.clone();
    workspace.update(room.cx, |ws, _| ws.previews.colour(palette(false)));
    room.settle();
    room.cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| ws.sync_focus(window, cx));
    });
    room.settle();
    room
}

/// A drawing of `width` by `height` logical pixels.
fn drawing(width: u32, height: u32) -> DrawnAs {
    DrawnAs {
        place: Some(DrawingPlace {
            width,
            height,
            rows: height,
        }),
        cut: false,
        follows_theme: false,
        missing_text: false,
        palette: palette(false),
    }
}

/// The colours of the light theme here, or of the dark one.
const fn palette(dark: bool) -> Palette {
    Palette {
        dark,
        ..Palette::PAPER
    }
}

/// Four pixels of a drawing shown as `shown`.
fn drawn(shown: DrawnAs) -> PreviewAnswer {
    let pixels = PreviewPixels {
        width: 2,
        height: 2,
        rgba: vec![128; 16],
        moves: None,
    };
    PreviewAnswer::Drawn(pixels, shown)
}

impl Room<'_> {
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

    /// What was asked for of the previews since this was last called: whether
    /// each was the reader's own wish.
    fn previews(&self) -> Vec<bool> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let asked = std::mem::take(&mut asked.previews);
        asked.iter().map(|want| want.clicked).collect()
    }

    /// How many cards have asked for the beginning of their text.
    fn heads(&self) -> usize {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .heads
    }

    /// What row 5's file shows: its drawing, and its text.
    fn file(&mut self) -> (Option<&'static str>, Option<&'static str>) {
        rich(&self.workspace, self.cx, 5).map_or_default(|rich| (rich.image, rich.text))
    }

    /// Whether `name` of row 5's file is in the frame.
    fn sees_file(&mut self, name: &str) -> bool {
        let name = format!("{name}-{}-5-file", self.panel);
        self.cx.debug_bounds(name.leak()).is_some()
    }

    fn click_file(&mut self, name: &str) {
        let name = format!("{name}-{}-5-file", self.panel);
        let at = self.cx.debug_bounds(name.leak()).expect("it is drawn");
        self.cx.simulate_click(at.center(), Modifiers::default());
        self.settle();
    }

    /// What was asked for since this was last called: the code, whether it
    /// was the reader's own wish or is shown already, so that no setting holds
    /// it back, and whether in a dark theme's colours.
    fn codes(&self) -> Vec<(String, bool, bool)> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.codes)
            .into_iter()
            .map(|code| {
                let wish = code.want.clicked || code.want.shown;
                (code.text.0.to_string(), wish, code.want.palette.dark)
            })
            .collect()
    }

    /// The actor answers for `preview`.
    fn answer(&mut self, preview: PreviewKey, answer: PreviewAnswer) {
        let event = AccountEvent::Preview {
            preview,
            room: RoomKey(1),
            answer,
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        self.settle();
    }

    fn answer_code(&mut self, code: &str, answer: PreviewAnswer) {
        self.answer(PreviewKey::of_code(code), answer);
    }

    /// How the drawings of row `key` are shown.
    fn states(&mut self, key: u64) -> Vec<&'static str> {
        rich(&self.workspace, self.cx, key).map_or_default(|rich| rich.drawings)
    }

    /// What the label of row `key` says.
    fn text(&mut self, key: u64) -> Option<String> {
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let ws = workspace.read(cx);
            match ws.panel_model(ws.layout.focused_panel(), cx) {
                Some(ModelSnap::Timeline { rows, .. }) => {
                    rows.into_iter().find(|r| r.key == key).and_then(|r| r.text)
                }
                _ => None,
            }
        })
    }

    /// Whether `name` of row 5's drawing `nth` is in the frame.
    fn sees(&mut self, name: &str, nth: usize) -> bool {
        self.size(name, nth).is_some()
    }

    /// Its size.
    fn size(&mut self, name: &str, nth: usize) -> Option<(f32, f32)> {
        let name = format!("{name}-{}-5-{nth}", self.panel);
        let bounds = self.cx.debug_bounds(name.leak())?;
        Some((bounds.size.width.into(), bounds.size.height.into()))
    }

    /// Where `name` of the first drawing of row `key` is.
    fn bounds(&mut self, name: &str, key: u64) -> Option<Bounds<Pixels>> {
        let name = format!("{name}-{}-{key}-0", self.panel);
        self.cx.debug_bounds(name.leak())
    }

    fn click(&mut self, name: &str, nth: usize) {
        let name = format!("{name}-{}-5-{nth}", self.panel);
        let at = self.cx.debug_bounds(name.leak()).expect("it is drawn");
        self.cx.simulate_click(at.center(), Modifiers::default());
        self.settle();
    }

    /// The theme becomes a dark one, or a light one again.
    fn dark(&mut self, dark: bool) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.mode = if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
            ws.previews.colour(palette(dark));
            cx.notify();
        });
        self.settle();
    }

    /// How many background tasks, such as "Loading images", are listed once
    /// they have gone on for a while.
    fn loading(&mut self) -> usize {
        self.cx.executor().advance_clock(Duration::from_secs(6));
        self.settle();
        let workspace = self.workspace.clone();
        self.cx
            .update(|_, cx| workspace.read(cx).tasks_snap().active)
    }

    fn viewer(&mut self) -> Option<ViewerSnap> {
        let workspace = self.workspace.clone();
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).viewer)
    }

    /// What the viewer asked for last and still waits for.
    fn viewed(&self) -> Option<(String, bool, oneshot::Sender<PreviewAnswer>)> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let (text, palette, done) = asked.viewed.pop()?;
        (!done.is_closed()).then_some((text, palette.dark, done))
    }
}

/// The block is asked for once as its row is drawn, a tile stands in its place
/// with "Show code" under it, and then the drawing in the size the core gave
/// it. A press changes it for its code and back.
#[gpui::test]
fn a_code_block_is_drawn_and_its_code_is_a_press_away(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "a fox", &[FOX])]);
    assert_eq!(room.codes(), [(FOX.to_owned(), false, false)]);
    assert_eq!(room.states(5), ["loading"]);
    assert!(room.sees("drawing", 0), "the tile");
    assert!(!room.sees("text", 0), "the code is not drawn");

    room.answer_code(FOX, drawn(drawing(300, 150)));
    assert_eq!(room.states(5), ["shown"]);
    let (width, height) = room.size("drawing", 0).expect("the drawing");
    assert!((width / height - 2.).abs() < 0.01, "{width} by {height}");

    room.click("drawing-code", 0);
    assert_eq!(room.states(5), ["code"]);
    assert!(!room.sees("drawing", 0));
    assert!(room.sees("text", 0), "the code");
    room.click("drawing-code", 0);
    assert_eq!(room.states(5), ["shown"]);
    assert_eq!(room.codes(), [], "nothing was asked for again");
}

/// `g z` does the same from the keyboard for every drawing of the selected
/// message, and says so of a message without any.
#[gpui::test]
fn the_key_shows_the_code_and_the_drawings_again(cx: &mut TestAppContext) {
    let rows = vec![
        message(5, "two", &[FOX, LAKE]),
        html_row(6, "none", "<pre><code>&lt;svg/></code></pre>"),
    ];
    let mut room = room(cx, rows);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    room.answer_code(LAKE, drawn(drawing(300, 150)));
    assert_eq!(room.states(5), ["shown", "shown"]);
    room.click("drawing-code", 1);
    assert_eq!(room.states(5), ["shown", "code"]);
    room.keys("g z");
    assert_eq!(room.states(5), ["shown", "shown"]);
    room.keys("g z");
    assert_eq!(room.states(5), ["code", "code"]);
    assert_eq!(room.states(6), Vec::<&str>::new());
    for (row, drawing, why) in [
        (6, None, "Refused: the message has no drawing"),
        (5, Some(2), "Refused: the message has no such drawing"),
    ] {
        let panel = Some(room.panel);
        room.run(ToggleDrawing {
            panel,
            row: Some(row),
            drawing,
            file: false,
        });
        assert_eq!(status(&room.workspace, room.cx).as_deref(), Some(why));
    }
    assert_eq!(room.states(5), ["code", "code"]);
}

/// Where the room's media waits for a click the code stands, and a press
/// draws it as the reader's own wish.
#[gpui::test]
fn a_held_drawing_is_code_until_it_is_asked_for(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "a fox", &[FOX])]);
    room.codes();
    room.answer_code(FOX, PreviewAnswer::Held);
    assert_eq!(room.states(5), ["held"]);
    assert!(room.sees("text", 0) && !room.sees("drawing", 0));
    assert_eq!(room.codes(), []);
    room.click("drawing-code", 0);
    assert_eq!(room.codes(), [(FOX.to_owned(), true, false)]);
    assert_eq!(room.states(5), ["loading"]);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    assert_eq!(room.states(5), ["shown"]);
}

/// What was refused stays code, whatever else changes, until the reader tries
/// again; what only waited for its turn is asked for once more.
#[gpui::test]
fn a_refused_drawing_is_tried_again_only_by_a_press(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "two", &[FOX, LAKE])]);
    assert_eq!(room.codes().len(), 2);
    room.answer_code(FOX, PreviewAnswer::Refused);
    assert_eq!(room.states(5), ["failed", "loading"]);
    room.workspace.update(room.cx, |ws, cx| {
        ws.previews.ask_again(None);
        cx.notify();
    });
    room.dark(true);
    assert_eq!(room.states(5), ["failed", "loading"]);
    assert_eq!(room.codes(), [(LAKE.to_owned(), false, false)]);
    room.answer_code(LAKE, drawn(drawing(300, 150)));
    // The key shows the code of the one before it tries the other again.
    room.keys("g z");
    assert_eq!(room.states(5), ["failed", "code"]);
    room.click("drawing-code", 0);
    assert_eq!(room.codes(), [(FOX.to_owned(), true, true)]);
    assert_eq!(room.states(5), ["loading", "code"]);
}

/// A drawing in a masked spoiler is not asked for, and nothing says that there
/// is one until it is revealed.
#[gpui::test]
fn a_spoiler_hides_a_drawing(cx: &mut TestAppContext) {
    let html = format!("<span data-mx-spoiler>{}</span>", fenced(&[FOX]));
    let mut room = room(cx, vec![html_row(5, "a fox", &html)]);
    assert_eq!(room.codes(), []);
    assert_eq!(room.states(5), ["masked"]);
    assert!(!room.sees("drawing", 0) && !room.sees("drawing-code", 0));
    assert_eq!(room.text(5).as_deref(), Some("(spoiler)"));
    room.keys("g z");
    assert_eq!(
        status(&room.workspace, room.cx).as_deref(),
        Some("Refused: a spoiler hides the drawing until it is revealed")
    );
    room.keys("o");
    assert!(room.viewer().is_none(), "nor is it opened");
    room.run(ToggleSpoilers::default());
    assert_eq!(room.codes(), [(FOX.to_owned(), false, false)]);
    assert_eq!(room.states(5), ["loading"]);
}

/// A drawing that uses the theme's colours is drawn again in the new ones, and
/// the old one stands until then; another is left as it is. A change while an
/// answer is on its way is made good once it has come (D933).
#[gpui::test]
fn a_drawing_follows_the_theme(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "two", &[FOX, LAKE])]);
    let follows = DrawnAs {
        follows_theme: true,
        ..drawing(300, 150)
    };
    room.codes();
    room.answer_code(LAKE, drawn(drawing(300, 150)));
    room.dark(true);
    assert_eq!(room.codes(), [], "the fox is on its way, the lake as it is");
    room.answer_code(FOX, drawn(follows));
    assert_eq!(room.codes(), [(FOX.to_owned(), true, true)]);
    assert_eq!(room.states(5), ["shown", "shown"], "the old one stands");
    // Away and back before the answer, which is not wanted by then.
    room.dark(false);
    assert_eq!(room.codes(), []);
    let dark = DrawnAs {
        palette: palette(true),
        ..follows
    };
    room.answer_code(FOX, drawn(dark));
    assert_eq!(room.codes(), [(FOX.to_owned(), true, false)]);
    // The one that stands is the dark theme's, and may not be readable.
    room.answer_code(FOX, PreviewAnswer::Refused);
    assert_eq!(room.states(5), ["failed", "shown"]);
    room.dark(true);
    assert_eq!(
        room.codes(),
        [],
        "one that failed is not tried again for it"
    );
}

/// The account makes the first of two asks alone, so an answer can be in
/// colours that are not the last ones asked for. Then it is asked for again.
#[gpui::test]
fn a_drawing_in_the_old_colours_is_asked_for_again(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "a fox", &[FOX])]);
    room.codes();
    // As a change of the theme in the settings does it: what was not answered
    // is let go, and then the colours are others.
    room.workspace
        .update(room.cx, |ws, _| ws.previews.ask_again(None));
    room.dark(true);
    assert_eq!(room.codes(), [(FOX.to_owned(), false, true)]);
    let light = DrawnAs {
        follows_theme: true,
        ..drawing(300, 150)
    };
    room.answer_code(FOX, drawn(light));
    assert_eq!(room.codes(), [(FOX.to_owned(), true, true)]);
    let dark = DrawnAs {
        palette: palette(true),
        ..light
    };
    room.answer_code(FOX, drawn(dark));
    assert_eq!(room.codes(), []);
    // A failure in colours that are not wanted any more takes nothing away.
    room.dark(false);
    room.dark(true);
    room.answer_code(FOX, PreviewAnswer::Refused);
    assert_eq!(room.states(5), ["shown"]);
}

/// An ask that a stopped account may have lost is made again, for the first
/// drawing as for new colours.
#[gpui::test]
fn a_lost_ask_is_made_again(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "a fox", &[FOX])]);
    let again = |room: &mut Room<'_>| {
        room.codes();
        room.workspace.update(room.cx, |ws, cx| {
            ws.previews.ask_again(Some(0));
            cx.notify();
        });
        room.settle();
        room.codes()
    };
    assert_eq!(again(&mut room), [(FOX.to_owned(), false, false)]);
    let follows = DrawnAs {
        follows_theme: true,
        ..drawing(300, 150)
    };
    room.answer_code(FOX, drawn(follows));
    assert_eq!(again(&mut room), [], "nothing is on its way");
    room.dark(true);
    assert_eq!(again(&mut room), [(FOX.to_owned(), true, true)]);
}

/// `o` and a click open the drawing in the viewer, which draws it anew, steps
/// to the others of the panel, saves nothing, and follows the theme.
#[gpui::test]
fn a_drawing_opens_in_the_viewer(cx: &mut TestAppContext) {
    let rows = vec![
        message(5, "two", &[FOX, LAKE]),
        html_row(6, "hello", "<p>hello</p>"),
    ];
    let mut room = room(cx, rows);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    room.answer_code(LAKE, drawn(drawing(300, 150)));
    room.keys("o");
    let open = room.viewer().expect("the viewer is open");
    assert_eq!((open.row, open.nth, open.count), (Some(5), Some(1), 2));
    let (text, dark, done) = room.viewed().expect("it is asked for");
    assert_eq!((text.as_str(), dark), (FOX, false));
    let whole = DrawnAs {
        place: None,
        follows_theme: true,
        ..drawing(1, 1)
    };
    done.send(drawn(whole)).expect("the viewer waits");
    room.settle();
    assert_eq!(room.viewer().map(|v| v.image), Some("shown"));
    assert!(room.cx.debug_bounds("media-viewer-save").is_none());
    room.run(viewer::Save);
    assert_eq!(
        status(&room.workspace, room.cx).as_deref(),
        Some("Refused: only the file of a message can be saved")
    );
    room.run(viewer::ActualSize);
    let scale = room.viewer().and_then(|v| v.scale);
    assert!(scale.is_some());
    room.dark(true);
    let (text, dark, _done) = room.viewed().expect("it is asked for again");
    assert_eq!((text.as_str(), dark), (FOX, true));
    let now = room.viewer().expect("the viewer is open");
    assert_eq!((now.image, now.scale), ("shown", scale), "it stands");

    room.run(viewer::Next);
    assert_eq!(room.viewer().and_then(|v| v.nth), Some(2));
    assert_eq!(room.viewed().map(|(text, ..)| text).as_deref(), Some(LAKE));
    room.run(viewer::Close);
    assert!(room.viewer().is_none());

    room.click("drawing", 1);
    assert_eq!(room.viewer().and_then(|v| v.nth), Some(2));
    room.run(viewer::Close);
    let panel = Some(room.panel);
    room.run(Open {
        panel,
        row: Some(5),
        drawing: Some(2),
    });
    assert!(room.viewer().is_none());
    assert_eq!(
        status(&room.workspace, room.cx).as_deref(),
        Some("Refused: the message has no such drawing")
    );
}

/// What a bot sends: the Mermaid source in `body`, the drawing in the
/// formatted body (D932). The drawing is shown, and `body` is what the message
/// is as a line of text. Where `body` has the fence, it reads "Drawing".
#[gpui::test]
fn a_message_reads_as_its_body_and_a_fence_as_a_word(cx: &mut TestAppContext) {
    let mermaid = "```mermaid\nflowchart LR\n  fox --> lake\n```";
    let fence = format!("before\n```svg\n{LAKE}\n```\nafter");
    let plain = {
        let mut row = html_row(7, &fence, "");
        if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
            source.html = None;
        }
        row
    };
    let rows = vec![
        plain,
        message(6, &fence, &[LAKE]),
        message(5, mermaid, &[FOX]),
    ];
    let mut room = room(cx, rows);
    assert_eq!(room.codes().len(), 2);
    assert_eq!(room.text(5).as_deref(), Some(mermaid));
    assert_eq!(room.text(6).as_deref(), Some("before\nDrawing\nafter"));
    // Without a formatted body nothing is drawn, and all of it is there.
    assert_eq!(room.text(7).as_deref(), Some(fence.as_str()));
}

/// Two messages with the same drawing ask once and are answered together.
#[gpui::test]
fn the_same_drawing_is_asked_for_once(cx: &mut TestAppContext) {
    let rows = vec![message(5, "a", &[FOX]), message(6, "b", &[FOX])];
    let mut room = room(cx, rows);
    assert_eq!(room.codes().len(), 1);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    assert_eq!(
        (room.states(5), room.states(6)),
        (vec!["shown"], vec!["shown"])
    );
}

/// The SVG of an image message has the core's place for a drawing before it is
/// there and after, and follows the theme by the room's rules, as no wish of
/// the reader's (D932, D933).
#[gpui::test]
fn the_svg_of_an_image_message_is_shown_as_a_drawing(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![svg_image(5, (1200, 400))]);
    let name = format!("preview-{}-5", room.panel).leak();
    let ratio = |room: &mut Room<'_>| {
        let size = room.cx.debug_bounds(name).expect("the image").size;
        f32::from(size.width) / f32::from(size.height)
    };
    assert!((ratio(&mut room) - 3.).abs() < 0.02);
    assert_eq!(room.loading(), 1);
    let follows = DrawnAs {
        follows_theme: true,
        cut: true,
        missing_text: true,
        ..drawing(400, 400)
    };
    room.answer(PREVIEW, drawn(follows));
    assert!((ratio(&mut room) - 1.).abs() < 0.02);
    room.dark(true);
    assert_eq!(room.loading(), 0, "what is shown is not on its way");
    let asked = {
        let mut asked = room.asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.previews)
    };
    let asked: Vec<_> = asked
        .into_iter()
        .map(|want| (want.preview.0, want.clicked, want.shown, want.palette.dark))
        .collect();
    let first = (7, false, false, false);
    assert_eq!(asked, [first, (7, false, true, true)]);
}

/// A drawing in a message that another account's key opened goes when the
/// message's text does (D46).
#[gpui::test]
fn a_pooled_drawing_goes_with_its_message(cx: &mut TestAppContext) {
    let mut row = message(5, "a fox", &[FOX]);
    row.pooled_html = Some(Arc::from(fenced(&[FOX]).as_str()));
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
    }
    let mut room = room(cx, vec![row]);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    assert_eq!(room.states(5), ["shown"]);
    let place = (0, RoomKey(1), PreviewKey::of_code(FOX));
    let kept = |room: &mut Room<'_>| {
        let workspace = &room.workspace;
        workspace.read_with(room.cx, |ws, _| ws.preview_picture(place).is_some())
    };
    assert!(kept(&mut room));
    room.workspace.update(room.cx, |ws, cx| {
        let rows = ws
            .accounts
            .get_mut(0)
            .and_then(|m| m.timelines.get_mut(&RoomKey(1)));
        for row in rows.expect("the room is loaded").iter_mut() {
            assert_eq!(row.key, RowKey(5));
            row.pooled_html = None;
        }
        cx.notify();
    });
    room.settle();
    assert!(!kept(&mut room));
    // One that was on its way when the message went is not kept either.
    room.answer_code(FOX, drawn(drawing(300, 150)));
    assert!(!kept(&mut room));
}

/// With no drawing named, `o` opens the first that did not fail: opening one
/// that did would run its file again (D930).
#[gpui::test]
fn a_failed_drawing_is_not_opened_by_itself(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![message(5, "two", &[FOX, LAKE])]);
    room.answer_code(FOX, PreviewAnswer::Refused);
    room.answer_code(LAKE, drawn(drawing(300, 150)));
    room.keys("o");
    assert_eq!(room.viewed().map(|(text, ..)| text).as_deref(), Some(LAKE));
    assert_eq!(room.viewer().and_then(|v| v.nth), Some(2));
}

/// The viewer closes with the message of a drawing that another account's key opened (D46),
/// also where the row has only left the loaded ones.
#[gpui::test]
fn the_viewer_goes_with_a_pooled_message(cx: &mut TestAppContext) {
    let mut row = message(5, "a fox", &[FOX]);
    row.pooled_html = Some(Arc::from(fenced(&[FOX]).as_str()));
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
    }
    let mut room = room(cx, vec![row]);
    room.answer_code(FOX, drawn(drawing(300, 150)));
    room.keys("o");
    assert!(room.viewer().is_some());
    room.workspace.update(room.cx, |ws, cx| {
        let model = ws.accounts.get_mut(0).expect("the account");
        let rows = model.timelines.get_mut(&RoomKey(1));
        rows.expect("the room is loaded").clear();
        cx.notify();
    });
    room.settle();
    assert!(room.viewer().is_none());
}

/// In a message narrower than the drawing's place it shrinks on both sides
/// alike, and what follows moves up with it.
#[gpui::test]
fn a_drawing_shrinks_with_its_message(cx: &mut TestAppContext) {
    let rows = vec![
        message(5, "wide", &[FOX]),
        message(6, "next", &[LAKE]),
        svg_image(7, (600, 400)),
        message(8, "last", &[LAKE]),
    ];
    let mut room = room(cx, rows);
    room.answer_code(FOX, drawn(drawing(600, 400)));
    room.answer_code(LAKE, drawn(drawing(60, 40)));
    for width in [1400., 700., 560.] {
        room.cx.simulate_resize(size(px(width), px(1600.)));
        room.settle();
        let control = room.bounds("drawing-code", 5).expect("its control");
        let block = room.bounds("drawing", 5).expect("the drawing");
        let image = format!("preview-{}-7", room.panel).leak();
        let image = room.cx.debug_bounds(image).expect("the image");
        for (at, bottom, next) in [(block, control.bottom(), 6), (image, image.bottom(), 8)] {
            let (wide, high) = (f32::from(at.size.width), f32::from(at.size.height));
            assert!((wide / high - 1.5).abs() < 0.02, "{wide} by {high}");
            let next = room.bounds("drawing", next).expect("the next").top();
            let apart: f32 = (next - bottom).into();
            assert!(
                (0. ..45.).contains(&apart),
                "{apart} at {width}, {wide} wide"
            );
        }
    }
}

/// A file that claims to be an SVG is drawn under its card, and its text is
/// asked for only once the reader wants that in its place (D1376). The key does
/// the same as the button.
#[gpui::test]
fn an_svg_sent_as_a_file_is_drawn_and_its_text_is_a_press_away(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![svg_file(5)]);
    assert_eq!(room.previews(), [false]);
    assert_eq!(room.file(), (Some("loading"), None));
    assert!(room.sees_file("drawing"), "the tile");

    room.answer(PREVIEW, drawn(drawing(300, 150)));
    assert_eq!(room.file(), (Some("shown"), None));
    assert!(room.sees_file("drawing"));
    assert_eq!(room.heads(), 0, "its text is not asked for");

    room.click_file("drawing-code");
    assert_eq!(room.file(), (Some("shown"), Some("loading")));
    assert!(!room.sees_file("drawing"));
    assert_eq!(room.heads(), 1);
    room.keys("g z");
    assert_eq!(room.file(), (Some("shown"), None));
    assert!(room.sees_file("drawing"));
    room.keys("g z");
    assert!(!room.sees_file("drawing"));
    assert_eq!(room.previews(), [false; 0], "nothing was asked for again");
}

/// Where the drawing is held back or fails its text stands, and a press draws
/// it as the reader's own wish. One that is too large says so, and no press
/// fetches it again.
#[gpui::test]
fn an_svg_file_that_is_not_drawn_is_text(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![svg_file(5)]);
    room.previews();
    for (answer, state) in [
        (PreviewAnswer::Held, "held"),
        (PreviewAnswer::Failed, "failed"),
        (PreviewAnswer::Refused, "failed"),
    ] {
        room.answer(PREVIEW, answer);
        assert_eq!(room.file(), (Some(state), Some("loading")));
        assert!(!room.sees_file("drawing"));
        room.click_file("drawing-code");
        assert_eq!(room.previews(), [true]);
        assert_eq!(room.file(), (Some("loading"), None));
    }
    room.answer(PREVIEW, PreviewAnswer::TooLarge);
    assert_eq!(room.file(), (Some("too_large"), Some("loading")));
    assert!(!room.sees_file("drawing-code"));
    room.keys("g z");
    let said = status(&room.workspace, room.cx);
    assert_eq!(said.as_deref(), Some("Refused: the file can't be drawn"));
    assert_eq!(room.previews(), [false; 0]);
}

/// A file that is called an SVG and is another picture shows that, in the
/// place a picture has.
#[gpui::test]
fn another_picture_called_an_svg_is_shown(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![svg_file(5)]);
    let pixels = PreviewPixels {
        width: 40,
        height: 20,
        rgba: vec![128; 3200],
        moves: None,
    };
    room.answer(PREVIEW, PreviewAnswer::Loaded(pixels));
    assert_eq!(room.file(), (Some("shown"), None));
    let name = format!("drawing-{}-5-file", room.panel);
    let bounds = room.cx.debug_bounds(name.leak()).expect("the picture");
    let ratio = bounds.size.width / bounds.size.height;
    assert!((ratio - 2.).abs() < 0.05, "{bounds:?}");
}

/// The viewer opens the file as its card stands, and `m` goes between the
/// drawing and the text. It is one file among the others all the while.
#[gpui::test]
fn the_viewer_shows_an_svg_files_drawing_and_its_text(cx: &mut TestAppContext) {
    let mut room = room(cx, vec![svg_file(5), file_row(6, "fox.rs")]);
    room.answer(PREVIEW, drawn(drawing(300, 150)));
    room.keys("o");
    let (what, _, done) = room.viewed().expect("the whole drawing is asked for");
    assert_eq!(what, "a file");
    done.send(drawn(drawing(300, 150))).expect("somebody waits");
    room.settle();
    let state = |room: &mut Room<'_>| {
        let viewer = room.viewer().expect("it is open");
        assert_eq!(
            (viewer.row, viewer.nth, viewer.count),
            (Some(5), Some(1), 2)
        );
        (viewer.image, viewer.text)
    };
    assert_eq!(state(&mut room), ("shown", None));

    let text = |room: &Room<'_>| {
        let mut asked = room.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.texts.pop().expect("its text is asked for")
    };
    room.keys("m");
    assert_eq!(state(&mut room), ("loading", None));
    let done = text(&room);
    done.send(Ok(WholeText(Arc::from(FOX))))
        .expect("somebody waits");
    room.settle();
    assert_eq!(state(&mut room), ("shown", Some("text")));
    room.keys("m");
    assert!(room.viewed().is_some(), "the drawing again");

    // The card shows the text, and so does the viewer.
    room.keys("escape g z o");
    let done = text(&room);
    done.send(Err(NoText::Failed)).expect("somebody waits");
    room.settle();
    assert_eq!(state(&mut room), ("failed", None));
}
