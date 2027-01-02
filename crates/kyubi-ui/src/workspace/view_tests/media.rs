// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of saving a message's file (`media.rs`, D300) and of the media
//! viewer (`media_viewer.rs`, D301): what the account's actor is asked for,
//! what comes of its answers, and what the keys and the mouse do.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    Bounds, Entity, Focusable as _, Modifiers, MouseButton, Pixels, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px, size,
};
use kyubi_core::animation::ImageKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::downloads::{FileKey, NotFetched, ReceivedFile};
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::rows::{
    FileKind, Reaction, RoomKey, RowFile, RowImage, RowKey, RowPool, Shield, TimelineRow,
};
use kyubi_matrix::account::streams::Streamed;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::media::actions::{Open, Save};
use super::super::media_viewer::actions as viewer;
use super::super::open_by_mouse_tests::{BACK, FORWARD, side_button};
use super::super::stage_tests::Config;
use super::super::status::StatusLine;
use super::super::{OpenKind, PanelKind, media::SaveFolder};
use super::rich::{draw, html_row, rich, shown_with, status};
use crate::actions::palette;
use crate::settings::SettingsGlobal;
use crate::snapshot::ViewerSnap;

/// What the actor was asked for and has not answered.
#[derive(Default)]
struct Asked {
    files: Vec<(FileKey, oneshot::Sender<Result<ReceivedFile, NotFetched>>)>,
    images: Vec<(FileKey, oneshot::Sender<PreviewAnswer>)>,
    plays: Vec<(FileKey, oneshot::Sender<Result<Streamed, NotFetched>>)>,
    links: Vec<LinkCommand>,
    /// The rows reacted to, with what, and whether that was confirmed.
    reactions: Vec<(u64, String, bool)>,
}

/// An actor that keeps what it is asked for, to be answered by the test.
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
            Command::FetchFile { file, done, .. } => asked.files.push((file, done)),
            Command::PlayFile { file, done, .. } => asked.plays.push((file, done)),
            Command::Links(command) => asked.links.push(command),
            Command::ViewImage { file, done, .. } => asked.images.push((file, done)),
            Command::React {
                row,
                key,
                confirmed,
                ..
            } => asked.reactions.push((row.0, key, confirmed)),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A message with a file of `kind`, whose key is its row's.
pub(super) fn file_row(key: u64, name: &str, kind: FileKind) -> TimelineRow {
    let mut row = html_row(key, name, "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.file = Some(RowFile {
            file: FileKey(key),
            kind,
            name: Arc::from(name),
            bytes: Some(2_000_000),
            length: None,
            captioned: false,
            text: kyubi_core::text_file::TextClaim::Nothing,
            drawing: None,
        });
        source.image = (kind == FileKind::Image).then_some(RowImage {
            preview: PreviewKey(key),
            size: Some((400, 200)),
            bytes: Some(2_000_000),
            captioned: false,
            sticker: false,
            moves: None,
            kind: ImageKind::Other,
            drawing: false,
        });
    }
    row
}

/// Nothing is asked for that somebody waits for.
const NONE: [u64; 0] = [];

pub(super) struct Shown<'a> {
    pub(super) workspace: Entity<Workspace>,
    pub(super) cx: &'a mut VisualTestContext,
    pub(super) panel: u64,
    asked: Arc<Mutex<Asked>>,
}

/// Room 1 open with two images (rows 3 and 7), a file (row 4), a text (row
/// 5) and a text with a link (row 6), and row `selected` selected.
fn shown(cx: &mut TestAppContext, selected: u64) -> Shown<'_> {
    let rows = vec![
        file_row(3, "fox.png", FileKind::Image),
        file_row(4, "notes.txt", FileKind::File),
        html_row(5, "hello", "<p>hello</p>"),
        html_row(
            6,
            "a room",
            "<p><a href=\"https://matrix.to/#/#lake:example.org\">a room</a></p>",
        ),
        file_row(7, "lake.png", FileKind::Image),
    ];
    shown_rows(cx, rows, selected)
}

/// Room 1 open with `rows`, and row `selected` selected.
pub(super) fn shown_rows(
    cx: &mut TestAppContext,
    rows: Vec<TimelineRow>,
    selected: u64,
) -> Shown<'_> {
    let asked = Arc::<Mutex<Asked>>::default();
    let handle = Arc::new(Holding {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    cx.update(|cx| cx.set_global(SaveFolder(PathBuf::from("downloads"))));
    let (workspace, cx, panel) = shown_with(cx, handle, rows, selected);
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
    pub(super) fn settle(&mut self) {
        draw(self.cx);
        self.cx.run_until_parked();
        draw(self.cx);
    }

    pub(super) fn run(&mut self, action: impl gpui::Action) {
        self.cx.dispatch_action(action);
        self.settle();
    }

    pub(super) fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    /// Has Vim's keys over the preset.
    fn vim_keys(&mut self) {
        self.cx.update(|_, cx| {
            cx.clear_key_bindings();
            crate::keymap::bind_preset(cx, KeymapPreset::Vim);
        });
    }

    pub(super) fn status(&mut self) -> Option<String> {
        status(&self.workspace, self.cx)
    }

    /// The files asked for that somebody still waits for.
    fn files(&self) -> Vec<u64> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = asked.files.iter().filter(|(_, done)| !done.is_closed());
        waited.map(|(file, _)| file.0).collect()
    }

    fn images(&self) -> Vec<u64> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = asked.images.iter().filter(|(_, done)| !done.is_closed());
        waited.map(|(file, _)| file.0).collect()
    }

    /// What was sent since this was last asked.
    fn reacted(&self) -> Vec<(u64, String, bool)> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut asked.reactions)
    }

    /// Changes row `key` of the room.
    fn change(&mut self, key: u64, change: impl FnOnce(&mut TimelineRow)) {
        self.workspace.update(self.cx, |ws, cx| {
            let row = ws
                .accounts
                .get_mut(0)
                .and_then(|m| m.timelines.get_mut(&RoomKey(1)))
                .and_then(|rows| rows.iter_mut().find(|row| row.key.0 == key));
            change(row.expect("the row is loaded"));
            cx.notify();
        });
        self.settle();
    }

    /// The timeline's selected row, and the one its composer answers.
    fn answering(&self) -> (Option<u64>, Option<u64>) {
        self.workspace.read_with(self.cx, |ws, _| {
            let ui = ws.timeline_ui.get(&self.panel);
            (
                ui.and_then(|ui| ui.selected).map(|row| row.0),
                ui.and_then(|ui| ui.reply_to.as_ref()).map(|to| to.row.0),
            )
        })
    }

    /// Whether the keys go to the room's composer.
    fn writes(&mut self) -> bool {
        let (workspace, panel) = (self.workspace.clone(), self.panel);
        self.cx.update(|window, cx| {
            let composer = workspace.read(cx).composers.get(&panel);
            composer.is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    /// Clicks the middle of what is drawn as `selector`.
    pub(super) fn click(&mut self, selector: &'static str) {
        let at = self.cx.debug_bounds(selector);
        assert!(at.is_some(), "{selector} is not drawn");
        if let Some(at) = at {
            self.cx.simulate_click(at.center(), Modifiers::default());
        }
        self.settle();
    }

    /// Answers the last file asked for.
    fn file(&mut self, answer: Result<ReceivedFile, NotFetched>) {
        let last = {
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.files.pop()
        };
        let (_, done) = last.expect("a file was asked for");
        done.send(answer).expect("the save waits");
        self.settle();
    }

    /// The files asked for to be played that somebody still waits for.
    pub(super) fn plays(&self) -> Vec<u64> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = asked.plays.iter().filter(|(_, done)| !done.is_closed());
        waited.map(|(file, _)| file.0).collect()
    }

    /// Answers the last file asked for to be played.
    pub(super) fn stream(&mut self, answer: Result<Streamed, NotFetched>) {
        let last = {
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.plays.pop()
        };
        let (_, done) = last.expect("a file was asked for");
        let _waits = done.send(answer);
        self.settle();
    }

    /// Answers the last image asked for.
    fn image(&mut self, answer: PreviewAnswer) {
        let last = {
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.images.pop()
        };
        let (_, done) = last.expect("an image was asked for");
        done.send(answer).expect("the viewer waits");
        self.settle();
    }

    /// Where the save of row `key`'s file is.
    pub(super) fn saving(&mut self, key: u64) -> Option<&'static str> {
        rich(&self.workspace, self.cx, key).and_then(|rich| rich.file)
    }

    pub(super) fn viewer(&mut self) -> Option<ViewerSnap> {
        let workspace = self.workspace.clone();
        self.cx
            .update(|_, cx| workspace.read(cx).snapshot(cx).viewer)
    }
}

fn pixels(width: u32, height: u32) -> PreviewAnswer {
    let bytes = usize::try_from(width * height * 4).expect("a small image");
    PreviewAnswer::Loaded(PreviewPixels {
        width,
        height,
        rgba: vec![200; bytes],
        moves: None,
    })
}

/// A folder of this test's own, which does not exist yet.
fn folder() -> PathBuf {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let nth = MADE.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("kyubi-media-{}-{nth}", std::process::id()))
}

/// `media::Save` fetches the file, and only then asks where it goes, in the
/// downloads folder first and in the folder saved to last after that. What
/// the user chooses holds the file.
#[gpui::test]
fn a_file_is_fetched_and_then_asked_about(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    let folder = folder();
    std::fs::create_dir(&folder).expect("a new folder");
    assert_eq!(shown.saving(4), Some("here"));
    assert_eq!(shown.saving(5), None, "a text has no file");

    for first in [true, false] {
        shown.keys("s");
        assert_eq!(shown.files(), [4]);
        assert_eq!(shown.saving(4), Some("fetching"));
        assert!(!shown.cx.did_prompt_for_new_path());

        let bytes = if first { "one" } else { "two" };
        shown.file(Ok(ReceivedFile::new(bytes.into(), "notes.txt")));
        assert_eq!(shown.saving(4), Some("asking"));
        // A second press neither fetches nor asks again.
        shown.keys("s");
        assert_eq!(shown.files(), NONE);
        assert_eq!(
            shown.status().as_deref(),
            Some("Refused: the file is being saved already")
        );
        let from = if first {
            PathBuf::from("downloads")
        } else {
            folder.clone()
        };
        let target = folder.join("kept.txt");
        shown.cx.simulate_new_path_selection(|asked| {
            assert_eq!(asked, from);
            Some(target.clone())
        });
        shown.settle();
        assert_eq!(shown.status().as_deref(), Some("File saved"));
        assert_eq!(shown.saving(4), Some("here"));
        // The dialog asked before it gave a name that was taken.
        assert_eq!(std::fs::read(&target).expect("the file"), bytes.as_bytes());
    }
    std::fs::remove_dir_all(&folder).expect("the folder goes");
}

/// The dialog closed without a name saves nothing and says nothing.
#[gpui::test]
fn a_closed_dialog_saves_nothing(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.run(Save::default());
    shown.file(Ok(ReceivedFile::new(b"one".to_vec(), "notes.txt")));
    shown.cx.simulate_new_path_selection(|_| None);
    shown.settle();
    assert_eq!((shown.status(), shown.saving(4)), (None, Some("here")));
}

/// `media::Save` while the file is being fetched gives it up: nobody waits
/// for the actor's answer any more, which ends the fetch.
#[gpui::test]
fn a_second_press_gives_the_file_up(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.keys("s");
    assert_eq!(shown.files(), [4]);
    shown.keys("s");
    assert_eq!(shown.files(), NONE);
    assert_eq!(shown.saving(4), Some("here"));
    assert!(!shown.cx.did_prompt_for_new_path());
}

/// A file that is not fetched, and one that cannot be written, say why. A
/// path given with the action is not asked about, and never replaces a file.
#[gpui::test]
fn a_file_that_is_not_saved_says_why(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 5);
    shown.run(Save::default());
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: the message has no file")
    );
    let folder = folder();
    let save = |name: &str| Save {
        panel: None,
        row: Some(4),
        path: Some(folder.join(name).to_string_lossy().into_owned()),
    };
    let file = || Ok(ReceivedFile::new(b"one".to_vec(), "notes.txt"));

    shown.run(save("a.txt"));
    shown.file(Err(NotFetched::Failed));
    assert_eq!(
        shown.status().as_deref(),
        Some("The file was not saved: the file could not be fetched")
    );
    shown.run(save("a.txt"));
    shown.file(file());
    assert_eq!(
        shown.status().as_deref(),
        Some("The file was not saved: the folder does not exist")
    );
    std::fs::create_dir(&folder).expect("a new folder");
    for said in [
        "File saved",
        "The file was not saved: a file of that name exists",
    ] {
        shown.run(save("a.txt"));
        shown.file(file());
        assert_eq!(shown.status().as_deref(), Some(said));
    }
    assert!(!shown.cx.did_prompt_for_new_path());
    std::fs::remove_dir_all(&folder).expect("the folder goes");
}

/// A file that is fetched to be saved comes on the list of tasks once it
/// takes long, unless it is smaller than the user wants to see there.
#[gpui::test]
fn a_small_file_is_not_listed(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let mut shown = shown(cx, 4);
    shown.run(Save::default());
    for (from, listed) in [(3, 0), (2, 1)] {
        let text = format!(r#"{{ "interface.tasks.list_files_from_mb": {from} }}"#);
        config.write("settings.jsonc", &text);
        let settings = config.load();
        shown
            .cx
            .update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        shown.cx.executor().advance_clock(Duration::from_secs(6));
        shown.settle();
        let snap = shown.workspace.read_with(shown.cx, |ws, _| ws.tasks_snap());
        // The room's images load too.
        let tasks = snap.tasks.iter().filter(|t| t.kind == "save").count();
        assert_eq!(tasks, listed, "2 MB, listed from {from} MB");
    }
}

/// `media::Open` saves a file, opens a link and shows an image, by the key
/// and by its name, and says so where a message holds none of them.
#[gpui::test]
fn opening_a_message_does_what_it_holds(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    shown.keys("o");
    assert_eq!(shown.files(), [4]);
    shown.run(Open {
        panel: None,
        row: Some(5),
        drawing: None,
    });
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: the message has nothing to open")
    );
    shown.run(Open {
        panel: Some(shown.panel),
        row: Some(6),
        drawing: None,
    });
    let links = shown.asked.lock().map_or(0, |asked| asked.links.len());
    assert_eq!((shown.status(), links), (None, 1), "the account is asked");
    assert_eq!(shown.viewer(), None);
    shown.run(Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    assert_eq!(shown.images(), [3]);
    assert!(shown.viewer().is_some());
}

/// The viewer asks for the image it shows and for no other, steps through
/// the panel's images and stays at either end, and gives the image up when
/// it goes on. It closes by its keys, and the timeline has them again.
#[gpui::test]
fn the_viewer_steps_through_the_images(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.keys("o");
    let first = ViewerSnap {
        panel: shown.panel,
        row: Some(3),
        image: "loading",
        motion: "still",
        scale: None,
        text: None,
        line: None,
        nth: Some(1),
        count: 2,
        time: None,
        volume: None,
    };
    assert_eq!(shown.viewer(), Some(first.clone()));
    assert_eq!(shown.images(), [3], "the neighbour is not asked for");
    shown.image(pixels(400, 200));
    assert_eq!(
        shown.viewer(),
        Some(ViewerSnap {
            image: "shown",
            ..first
        })
    );
    shown.keys("h");
    assert_eq!(shown.images(), NONE, "it stays at the first");

    shown.keys("right");
    let at = |shown: &mut Shown<'_>| shown.viewer().map(|v| (v.row, v.image, v.nth));
    assert_eq!(at(&mut shown), Some((Some(7), "loading", Some(2))));
    assert_eq!(shown.images(), [7]);
    shown.keys("l");
    assert_eq!(at(&mut shown), Some((Some(7), "loading", Some(2))));
    shown.keys("left");
    assert_eq!(at(&mut shown), Some((Some(3), "loading", Some(1))));
    assert_eq!(shown.images(), [3], "nobody waits for the other any more");

    shown.image(PreviewAnswer::Failed);
    assert_eq!(at(&mut shown), Some((Some(3), "failed", Some(1))));
    shown.keys("f5");
    assert_eq!(at(&mut shown), Some((Some(3), "loading", Some(1))));
    shown.image(PreviewAnswer::TooLarge);
    assert_eq!(at(&mut shown), Some((Some(3), "too_large", Some(1))));

    shown.keys("escape");
    assert_eq!(shown.viewer(), None);
    // The timeline's own keys work again: `j` selects the next message.
    shown.keys("j");
    let selected = shown.workspace.read_with(shown.cx, |ws, _| {
        ws.timeline_ui.get(&shown.panel).and_then(|ui| ui.selected)
    });
    assert_eq!(selected.map(|key| key.0), Some(4));
}

/// A pointer thrown at an edge of the window is on what the viewer has
/// there: the neighbour at the sides, the head's buttons at the top, the
/// answers at the bottom, and the button that closes it in the corner
/// (D812).
#[gpui::test]
fn the_viewer_is_worked_from_the_windows_edges(cx: &mut TestAppContext) {
    let half = px(0.5);
    let mut shown = shown(cx, 3);
    shown.keys("o");
    shown.image(pixels(400, 200));
    let size = shown.cx.update(|window, _| window.viewport_size());
    let (right, bottom) = (size.width - half, size.height - half);
    let click = |shown: &mut Shown<'_>, x, y| {
        shown.cx.simulate_click(point(x, y), Modifiers::default());
        shown.settle();
    };
    let row = |shown: &mut Shown<'_>| shown.viewer().and_then(|v| v.row);
    click(&mut shown, right, size.height / 2.);
    assert_eq!(row(&mut shown), Some(7));
    click(&mut shown, half, size.height / 2.);
    assert_eq!(row(&mut shown), Some(3));

    shown.image(pixels(400, 200));
    let middle = |shown: &mut Shown<'_>, selector| {
        let at = shown.cx.debug_bounds(selector).expect("it is drawn");
        at.center().x
    };
    let scale = |shown: &mut Shown<'_>| shown.viewer().and_then(|v| v.scale);
    let before = scale(&mut shown);
    let closer = middle(&mut shown, "media-viewer-zoom_in");
    click(&mut shown, closer, half);
    assert!(scale(&mut shown) > before);

    click(&mut shown, right, half);
    assert_eq!(shown.viewer(), None, "the corner closes it");

    shown.keys("o");
    let reply = middle(&mut shown, "media-viewer-reply");
    click(&mut shown, reply, bottom);
    assert_eq!(shown.viewer(), None);
    assert_eq!(shown.answering().1, Some(3));
}

/// Keys and the wheel step the zoom, `0` fits the image again and `1` shows
/// its own pixels, and a click on it goes between the two. A click beside it
/// closes the viewer, and a drag does not.
#[gpui::test]
fn the_viewer_zooms_and_moves(cx: &mut TestAppContext) {
    // What the open viewer was zoomed to; none while it fits the image.
    let scale = |shown: &mut Shown<'_>| shown.viewer().expect("the viewer is open").scale;
    // The interface's zoom is kept in a settings file.
    let settings = super::super::walk_tests::settings(301);
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let mut shown = shown(cx, 3);
    shown.keys("o +");
    assert_eq!(scale(&mut shown), None, "nothing to zoom yet");
    shown.image(pixels(16, 4096));
    assert_eq!(scale(&mut shown), None);
    let fitted_step = {
        shown.keys("+");
        scale(&mut shown).expect("a scale")
    };
    assert!((50..1000).contains(&fitted_step), "{fitted_step}");
    shown.keys("1");
    assert_eq!(scale(&mut shown), Some(1000));
    shown.keys("up");
    assert_eq!(scale(&mut shown), Some(1500));
    shown.keys("- -");
    assert_eq!(scale(&mut shown), Some(670));
    shown.keys("0");
    assert_eq!(scale(&mut shown), None);

    let stage = shown
        .cx
        .debug_bounds("media-viewer-stage")
        .expect("the stage is drawn");
    let middle = stage.center();
    let none = Modifiers::default();
    // A notch is a step at once, also with motion (D1040).
    shown
        .cx
        .update(|_, cx| crate::os_window::pretend_less_motion(false, cx));
    shown.cx.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..ScrollEvent::default()
    });
    assert_eq!(scale(&mut shown), Some(fitted_step));
    // With the modifier of the interface's zoom it zooms that, here too
    // (D862).
    let zoom = |shown: &mut Shown<'_>| shown.workspace.read_with(shown.cx, |ws, _| ws.zoom.get());
    let modifiers = shown.cx.update(|_, cx| Modifiers::secondary_key(cx));
    for (way, zoomed) in [(1., 110), (-1., 100)] {
        shown.cx.simulate_event(ScrollEvent {
            position: middle,
            delta: ScrollDelta::Lines(point(0., way)),
            modifiers,
            ..ScrollEvent::default()
        });
        assert_eq!(zoom(&mut shown), zoomed);
        assert_eq!(scale(&mut shown), Some(fitted_step), "the image is left");
    }
    shown.cx.simulate_click(middle, none);
    assert_eq!(scale(&mut shown), None, "from any scale to the fit");
    shown.cx.simulate_click(middle, none);
    assert_eq!(scale(&mut shown), Some(1000));

    let to = middle + point(px(60.), px(0.));
    shown
        .cx
        .simulate_mouse_down(middle, MouseButton::Left, none);
    shown.cx.simulate_mouse_move(to, MouseButton::Left, none);
    shown.cx.simulate_mouse_up(to, MouseButton::Left, none);
    assert_eq!(scale(&mut shown), Some(1000), "a drag is no click");

    shown.keys("0");
    let corner = stage.origin + point(px(3.), px(3.));
    shown.cx.simulate_click(corner, none);
    shown.settle();
    // A tall image leaves room at the sides.
    assert_eq!(shown.viewer(), None);
}

/// A click on a row's image opens the viewer, `s` in it saves the image
/// shown and not the selected message's file, and the palette takes its
/// place.
#[gpui::test]
fn a_click_on_an_image_opens_it(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    let event = kyubi_matrix::account::actor::AccountEvent::Preview {
        preview: PreviewKey(3),
        room: RoomKey(1),
        answer: pixels(400, 200),
    };
    shown.workspace.update(shown.cx, |ws, cx| {
        ws.account_event(0, event, cx);
        cx.notify();
    });
    shown.settle();
    let selector: &'static str = Box::leak(format!("preview-{}-3", shown.panel).into_boxed_str());
    let image = shown
        .cx
        .debug_bounds(selector)
        .expect("the preview is drawn");
    shown
        .cx
        .simulate_click(image.center(), Modifiers::default());
    shown.settle();
    assert_eq!(shown.viewer().and_then(|v| v.row), Some(3));
    shown.keys("s");
    assert_eq!(shown.files(), [3]);
    shown.run(viewer::Save);
    assert_eq!(shown.files(), NONE, "given up");
    shown.run(palette::Open);
    assert_eq!(shown.viewer(), None);
}

/// The viewer closes with the message's image: when it is deleted, and when
/// the focus goes to another panel.
#[gpui::test]
fn the_viewer_closes_with_its_image(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.keys("o");
    assert!(shown.viewer().is_some());
    shown.workspace.update(shown.cx, |ws, cx| {
        let rows = ws
            .accounts
            .get_mut(0)
            .and_then(|m| m.timelines.get_mut(&RoomKey(1)))
            .expect("the rows");
        rows.set(0, html_row(3, "", ""));
        cx.notify();
    });
    shown.settle();
    assert_eq!(shown.viewer(), None);

    shown.run(Open {
        panel: None,
        row: Some(7),
        drawing: None,
    });
    assert!(shown.viewer().is_some());
    shown.run(crate::actions::SplitRight);
    assert_eq!(shown.viewer(), None);
    let kind = shown
        .workspace
        .read_with(shown.cx, |ws, _| ws.panel_kind(ws.layout.focused_panel()));
    assert!(!matches!(kind, PanelKind::Timeline(..)), "a new tab");
}

/// A menu's key does nothing under the viewer, hint mode labels its elements
/// and no other, and once
/// something the viewer covers has the focus it closes: no key goes to what
/// is not seen.
#[gpui::test]
fn nothing_under_the_viewer_takes_the_keys(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    let open = Open {
        panel: None,
        row: Some(3),
        drawing: None,
    };
    shown.run(open.clone());
    shown.keys("shift-f10");
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: the media viewer is open")
    );
    assert!(shown.viewer().is_some());
    let no_menu = |ws: &Workspace, _: &gpui::App| ws.menu.is_none();
    assert!(shown.workspace.read_with(shown.cx, no_menu));

    shown.keys("secondary-j");
    let workspace = shown.workspace.clone();
    let hints = shown
        .cx
        .update(|_, cx| workspace.read(cx).snapshot(cx).hints);
    assert!(!hints.is_empty());
    for hint in &hints {
        let of = &hint.target;
        assert!(of.starts_with("kyubi.media_viewer."), "{of}");
    }
    shown.keys("escape");
    assert!(shown.viewer().is_some(), "the keys are the viewer's again");
    // Its own keys still work.
    shown.keys("right");
    assert_eq!(shown.viewer().and_then(|v| v.row), Some(7));

    shown.run(crate::accounts::FocusComposer);
    assert_eq!(shown.viewer(), None);
}

/// The mouse's side buttons lead nowhere under the viewer, which has the
/// keys (D205).
#[gpui::test]
fn a_jump_by_mouse_waits_for_the_viewer(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.workspace.update_in(shown.cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(2), OpenKind::Target, window, cx);
    });
    shown.settle();
    side_button(shown.cx, BACK);
    let focused = |shown: &mut Shown<'_>| {
        shown
            .workspace
            .read_with(shown.cx, |ws, _| ws.layout.focused_panel().raw())
    };
    assert_eq!(focused(&mut shown), shown.panel, "back in the room");
    shown.run(Open {
        panel: None,
        row: Some(3),
        drawing: None,
    });
    side_button(shown.cx, FORWARD);
    assert!(shown.viewer().is_some());
    assert_eq!(focused(&mut shown), shown.panel);
    shown.keys("escape");
    assert_eq!(shown.viewer(), None);
    side_button(shown.cx, FORWARD);
    assert_ne!(
        focused(&mut shown),
        shown.panel,
        "and jumps once it is gone"
    );
}

/// Gives row `key` a preview of `width` by `height` pixels.
fn preview(shown: &mut Shown<'_>, key: u64, width: u32, height: u32) {
    shown.workspace.update(shown.cx, |ws, cx| {
        let place = (0, RoomKey(1), PreviewKey(key));
        ws.previews.answered(place, pixels(width, height), false, 0);
        cx.notify();
    });
}

/// From the first frame of the viewer on, an image stands in its place: the
/// preview until the image itself can be drawn, over the same part of the
/// window, and no frame without either (B246). So it is when the viewer goes
/// on to another image, whose preview no row has drawn.
#[gpui::test]
fn no_frame_is_without_an_image(cx: &mut TestAppContext) {
    use crate::picture::painted;
    /// The viewer's image in the frame drawn now.
    fn frame(shown: &mut Shown<'_>) -> (Bounds<Pixels>, i32) {
        painted::take();
        draw(shown.cx);
        let stage = shown
            .cx
            .debug_bounds("media-viewer-stage")
            .expect("the stage is drawn");
        // The rows' own previews are painted too, under the viewer.
        let (at, size) = painted::take()
            .pop()
            .expect("the frame has an image in the viewer");
        assert!((at.center().x - stage.center().x).abs() <= px(1.));
        assert!((at.center().y - stage.center().y).abs() <= px(1.));
        (at, size.width.0)
    }

    let mut shown = shown(cx, 3);
    preview(&mut shown, 3, 40, 20);
    preview(&mut shown, 7, 40, 20);
    shown.settle();
    for key in ["o", "right"] {
        shown.cx.simulate_keystrokes(key);
        let (place, wide) = frame(&mut shown);
        assert_eq!(wide, 40, "the preview, in its own pixels");
        // The test window has two device pixels for each of its own.
        assert_eq!(place.size, size(px(200.), px(100.)), "as it was declared");
        let (_, done) = {
            let mut asked = shown.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.images.pop().expect("an image was asked for")
        };
        done.send(pixels(400, 200)).expect("the viewer waits");
        // One task at a time, as frames may fall between any two.
        let mut widths = Vec::new();
        while shown.cx.executor().tick() {
            let (at, wide) = frame(&mut shown);
            assert_eq!(at, place, "nothing moves");
            widths.push(wide);
        }
        assert_eq!(widths.last(), Some(&400), "the image itself: {widths:?}");
        assert!(widths.is_sorted(), "{widths:?}");
    }
}

/// A click on the preview that stands in for the image does nothing, and
/// neither does the second of the double click that opened the viewer.
#[gpui::test]
fn a_click_while_it_loads_keeps_the_viewer(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    preview(&mut shown, 3, 40, 20);
    shown.keys("o");
    let stage = shown
        .cx
        .debug_bounds("media-viewer-stage")
        .expect("the stage is drawn");
    let corner = stage.origin + point(px(60.), px(20.));
    // The second click of a double click, whose first the viewer never saw.
    for event in [
        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
            position: corner,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        }),
        gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
            position: corner,
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        }),
    ] {
        shown
            .cx
            .update(|window, cx| window.dispatch_event(event, cx));
    }
    shown.settle();
    assert!(shown.viewer().is_some(), "the rest of a double click");
    shown
        .cx
        .simulate_click(stage.center(), Modifiers::default());
    shown.settle();
    assert!(shown.viewer().is_some(), "a click on what stands in");
    shown.cx.simulate_click(corner, Modifiers::default());
    shown.settle();
    assert_eq!(shown.viewer(), None, "a click beside it");
}

/// The timeline's keys for a reply work in the viewer, as its button does, on
/// the message of the image shown and not on the one selected under it: the
/// viewer closes, and the composer answers that message (D303).
#[gpui::test]
fn the_viewer_answers_the_message_it_shows(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.keys("o right");
    assert_eq!(shown.answering(), (Some(3), None));
    shown.keys("enter");
    assert_eq!(shown.viewer(), None);
    assert_eq!(shown.answering(), (Some(7), Some(7)));
    assert!(shown.writes());

    // The first drops the reply, the second leaves the composer.
    shown.keys("escape escape");
    shown.workspace.update(shown.cx, |ws, _| {
        ws.timeline_ui.entry(shown.panel).or_default().selected = Some(RowKey(3));
    });
    shown.keys("o");
    shown.click("media-viewer-reply");
    assert_eq!(shown.viewer(), None);
    assert_eq!(shown.answering(), (Some(3), Some(3)));
    assert!(shown.writes());
}

/// Vim's keys answer with their own, and step with `h` and `l`.
#[gpui::test]
fn the_viewer_has_vims_keys(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.vim_keys();
    shown.keys("o l r");
    assert!(shown.cx.debug_bounds("emoji-picker").is_some());
    shown.keys("enter");
    assert_eq!(shown.reacted().first().map(|sent| sent.0), Some(7));
    shown.keys("h shift-r");
    assert_eq!(shown.viewer(), None);
    assert_eq!(shown.answering(), (Some(3), Some(3)));
}

/// So do its keys for reactions, and a button for each that the message has
/// or is quick to give. The viewer stays, and so does the selection (D303).
#[gpui::test]
fn the_viewer_reacts_to_the_message_it_shows(cx: &mut TestAppContext) {
    let sent = |row: u64, key: &str| vec![(row, key.to_owned(), false)];
    let mut shown = shown(cx, 3);
    shown.keys("o right");
    for (keys, reaction) in [
        ("l", "\u{1f44d}"),
        ("h", "\u{2764}\u{fe0f}"),
        ("d", "\u{1f44e}"),
    ] {
        shown.keys(keys);
        assert_eq!(shown.reacted(), sent(7, reaction), "{keys}");
    }
    shown.click("media-viewer-quick.2");
    assert_eq!(shown.reacted(), sent(7, "\u{2764}\u{fe0f}"));

    // Somebody's heart takes the quick one's place. The account gives every
    // form of it by the emoji the picker sends (D513).
    shown.change(7, |row| {
        row.reactions = vec![Reaction {
            image: None,
            key: "\u{2764}\u{fe0f}".to_owned(),
            count: 2,
            own: false,
            people: Vec::new(),
        }];
    });
    assert!(shown.cx.debug_bounds("media-viewer-quick.2").is_none());
    assert!(shown.cx.debug_bounds("media-viewer-quick.1").is_some());
    shown.click("media-viewer-reaction-1");
    assert_eq!(shown.reacted(), sent(7, "\u{2764}\u{fe0f}"));
    assert_eq!(shown.viewer().and_then(|v| v.row), Some(7));
    assert_eq!(shown.answering(), (Some(3), None));
}

/// The emoji picker opens over the viewer and has the keys, the viewer's own
/// letters among them. What it picks goes to the message shown, and then, or
/// when it is closed, the viewer has the keys again (D303).
#[gpui::test]
fn the_viewer_picks_a_reaction(cx: &mut TestAppContext) {
    let picks = |shown: &mut Shown<'_>| shown.cx.debug_bounds("emoji-picker").is_some();
    let mut shown = shown(cx, 3);
    shown.keys("o right r");
    assert!(picks(&mut shown));
    // Every one of these is a key of the viewer.
    shown.keys("s q u i d");
    assert!(picks(&mut shown));
    shown.keys("enter");
    assert!(!picks(&mut shown));
    assert_eq!(
        shown.reacted(),
        [(7, "\u{1f991}".to_owned(), false)],
        "a squid"
    );
    shown.keys("left");
    assert_eq!(shown.viewer().and_then(|v| v.row), Some(3));

    // A press beside the picker closes the picker alone.
    let button = shown.cx.debug_bounds("media-viewer-react");
    shown.click("media-viewer-react");
    assert!(picks(&mut shown));
    let under = shown.cx.debug_bounds("media-viewer-react");
    assert_eq!(under, button, "the open picker moves no button");
    let stage = shown.cx.debug_bounds("media-viewer-stage");
    let corner = stage.expect("the stage is drawn").origin + point(px(3.), px(3.));
    shown.cx.simulate_click(corner, Modifiers::default());
    shown.settle();
    assert!(!picks(&mut shown));
    assert!(shown.viewer().is_some());
    shown.keys("r");
    assert!(picks(&mut shown));
    shown.keys("escape");
    assert!(!picks(&mut shown));
    assert_eq!(shown.reacted(), []);
    shown.keys("escape");
    assert_eq!(shown.viewer(), None);
    // The picker goes with a viewer that closes by itself.
    shown.keys("o r");
    shown.change(3, |row| row.source = None);
    assert_eq!(shown.viewer(), None);
    assert!(!picks(&mut shown));
}

/// A message comes, goes by itself and is dismissed over the image, which
/// stays where it is and as large as it is (B247).
#[gpui::test]
fn a_message_moves_nothing_in_the_viewer(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.cx.update(|window, _| window.activate_window());
    shown.keys("o");
    shown.image(pixels(800, 600));
    let stage = |shown: &mut Shown<'_>| shown.cx.debug_bounds("media-viewer-stage");
    let drawn = |shown: &mut Shown<'_>| shown.cx.debug_bounds("media-viewer-message").is_some();
    let say = |shown: &mut Shown<'_>, text: &str| {
        let line = StatusLine::from(text.to_owned());
        shown.workspace.update(shown.cx, |ws, cx| {
            ws.notice = None;
            ws.status = Some(line);
            cx.notify();
        });
        shown.settle();
    };
    say(&mut shown, "File saved");
    assert!(drawn(&mut shown));
    let with = stage(&mut shown);
    let wait = Duration::from_secs(21);
    shown.cx.executor().advance_clock(wait);
    shown.settle();
    assert!(!drawn(&mut shown), "it leaves by itself");
    let without = stage(&mut shown);
    assert!(without.is_some());
    assert_eq!(with, without);

    say(&mut shown, &"a long message ".repeat(40));
    assert_eq!(stage(&mut shown), without);
    shown.click("kyubi.status.dismiss");
    assert!(!drawn(&mut shown), "a click dismisses it");
    assert!(shown.viewer().is_some(), "and does no more");
}

/// A reaction that has to be confirmed closes the viewer, so that the
/// question can be seen and answered, and is sent once it is (D46, D303).
#[gpui::test]
fn a_question_about_a_reaction_closes_the_viewer(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 3);
    shown.change(7, |row| {
        row.pool = Some(RowPool::Shown {
            by: AcctId::new_random(),
            room: RoomKey(1),
            shield: Shield::None,
        });
    });
    shown.keys("o right l");
    assert_eq!(shown.viewer(), None);
    assert_eq!(shown.reacted(), []);
    shown.keys("enter");
    assert_eq!(shown.reacted(), [(7, "\u{1f44d}".to_owned(), true)]);
}

/// A file that comes to the chosen name after the dialog's answer is not
/// replaced, and neither is one another save is writing. `o` again does not
/// give a fetch up, and a window saves so many files at once.
#[gpui::test]
fn a_save_replaces_only_what_was_asked_about(cx: &mut TestAppContext) {
    let mut shown = shown(cx, 4);
    let folder = folder();
    std::fs::create_dir(&folder).expect("a new folder");
    let target = folder.join("same.txt");
    shown.keys("o");
    shown.keys("o");
    assert_eq!(shown.files(), [4]);
    assert_eq!(
        shown.status().as_deref(),
        Some("The file is being fetched already")
    );
    shown.file(Ok(ReceivedFile::new(b"four".to_vec(), "same.txt")));
    // Another save writes there while the dialog is open.
    shown.workspace.update(shown.cx, |ws, _| {
        ws.media
            .writing_for_test((0, RoomKey(1), FileKey(9)), &target);
    });
    shown
        .cx
        .simulate_new_path_selection(|_| Some(target.clone()));
    shown.settle();
    assert_eq!(
        shown.status().as_deref(),
        Some("The file was not saved: a file of that name exists")
    );
    assert!(!target.exists());

    shown.workspace.update(shown.cx, |ws, _| {
        for file in 10..17 {
            ws.media
                .writing_for_test((0, RoomKey(1), FileKey(file)), &target);
        }
    });
    shown.keys("s");
    assert_eq!(shown.files(), NONE);
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: 8 files are being saved already")
    );
    std::fs::remove_dir_all(&folder).expect("the folder goes");
}
