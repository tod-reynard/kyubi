// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of animated pictures (`motions.rs`, D750, D751): what the
//! pointer, the selection, the setting and a press do, what is asked of the
//! account and when, and what stops a picture. The frames come from a real
//! GIF through `kyubi-media`, whose thread is no thread of GPUI's: the tests
//! wait for it by the state the snapshot gives.

use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px};
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};
use kyubi_core::animation::ImageKind;
use kyubi_decoder::Decoder;
use kyubi_decoder::film::Opening;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::previews::{
    PlayAnswer, PlayWant, PreviewAnswer, PreviewKey, PreviewPixels,
};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowImage, RowKey, TimelineRow};
use kyubi_matrix::storage::AcctId;
use tokio::sync::oneshot;

use super::super::Workspace;
use super::super::media_viewer::actions as viewer;
use super::super::motions::actions::PlayImage;
use super::super::motions::{Motions, Spot};
use super::super::previews::PreviewsUi;
use super::rich::{draw, html_row, rich, shown_with, status};

type Done<T> = oneshot::Sender<T>;

/// What an actor was asked for and has not answered.
#[derive(Default)]
struct Asked {
    plays: Vec<(PlayWant, Done<PlayAnswer>)>,
    views: Vec<Done<PreviewAnswer>>,
}

struct Hearing {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

impl AccountHandle for Hearing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        match command {
            Command::PlayImage { want, done } => asked.plays.push((want, done)),
            Command::ViewImage { done, .. } => asked.views.push(done),
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A GIF of three frames of 50 ms, shown as often as `repeat` says.
fn gif(repeat: Option<Repeat>) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        if let Some(repeat) = repeat {
            encoder.set_repeat(repeat).expect("a GIF takes a count");
        }
        for shade in [40, 120, 200] {
            let image = RgbaImage::from_pixel(200, 100, Rgba([shade, 0, 0, 255]));
            let delay = Delay::from_numer_denom_ms(50, 1);
            encoder
                .encode_frame(Frame::from_parts(image, 0, 0, delay))
                .expect("a frame encodes");
        }
    }
    out
}

fn playing(repeat: Option<Repeat>) -> PlayAnswer {
    match Decoder::in_process().film(&gif(repeat)) {
        Ok(Opening::Plays(player)) => PlayAnswer::Playing(player),
        _ => panic!("a GIF plays"),
    }
}

/// The preview every image here shows.
const PREVIEW: PreviewKey = PreviewKey(7);

fn image_row(key: u64, moves: Option<bool>, kind: ImageKind) -> TimelineRow {
    let mut row = html_row(key, "fox.gif", "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.file = Some(RowFile {
            file: FileKey(key),
            kind: FileKind::Image,
            name: Arc::from("fox.gif"),
            bytes: Some(20_000),
            length: None,
            captioned: false,
            text: kyubi_core::text_file::TextClaim::Nothing,
            drawing: None,
        });
        source.image = Some(RowImage {
            preview: PREVIEW,
            size: Some((200, 100)),
            bytes: Some(20_000),
            captioned: false,
            sticker: false,
            drawing: false,
            moves,
            kind,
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

/// Room 1 open with a GIF (row 5), which is loaded, under a text (row 6),
/// which is selected, and `messages.media.animated_images` at `setting`.
fn shown<'a>(cx: &'a mut TestAppContext, setting: &str) -> Shown<'a> {
    shown_of(cx, setting, image_row(5, None, ImageKind::Gif), None)
}

fn shown_of<'a>(
    cx: &'a mut TestAppContext,
    setting: &str,
    row: TimelineRow,
    moves: Option<bool>,
) -> Shown<'a> {
    // Opening a window turns motion off, for the tests that are not about it.
    let less = cx.update(|cx| cx.reduce_motion());
    // The animation's own thread wakes GPUI's.
    cx.executor().allow_parking();
    // Without a module no room's settings are read.
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let asked = Arc::new(Mutex::new(Asked::default()));
    let handle = Arc::new(Hearing {
        acct: AcctId::new_random(),
        asked: Arc::clone(&asked),
    });
    let rows = vec![row, html_row(6, "hello", "<p>hello</p>")];
    let (workspace, cx, panel) = shown_with(cx, handle, rows, 6);
    let mut shown = Shown {
        workspace,
        cx,
        panel,
        asked,
    };
    shown.cx.update(|window, cx| {
        crate::os_window::pretend_less_motion(less, cx);
        window.activate_window();
        shown
            .workspace
            .update(cx, |ws, cx| ws.sync_focus(window, cx));
    });
    shown.set(setting);
    shown.loaded(moves);
    shown
}

/// Room 1's `messages.media.animated_images` arrives as `setting`, for its panels
/// and those of its threads.
pub(super) fn set(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, setting: &str) {
    let values = || {
        RoomSettingValues(vec![(
            "messages.media.animated_images".to_owned(),
            Some(setting.into()),
        )])
    };
    let event = AccountEvent::RoomSettings {
        room: RoomKey(1),
        values: values(),
        in_thread: values(),
    };
    workspace.update_in(cx, |ws, _, cx| {
        let handle = Arc::clone(&ws.accounts.first().expect("the account").handle);
        let syncing = AccountState::Syncing;
        ws.features
            .before_event(0, "acct-test", &handle, syncing, &event, cx);
        cx.notify();
    });
}

impl Shown<'_> {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn set(&mut self, setting: &str) {
        set(&self.workspace, self.cx, setting);
        self.settle();
    }

    /// The image's preview arrives, with whether its file moves where that
    /// was read.
    fn loaded(&mut self, moves: Option<bool>) {
        let event = AccountEvent::Preview {
            preview: PREVIEW,
            room: RoomKey(1),
            answer: still(moves),
        };
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        self.settle();
    }

    /// Moves the pointer onto the image, or far from it.
    fn point(&mut self, on: bool) {
        let at = if on {
            let selector: &'static str =
                Box::leak(format!("preview-{}-5", self.panel).into_boxed_str());
            let image = self.cx.debug_bounds(selector).expect("the image is drawn");
            image.center()
        } else {
            point(px(1.), px(1.))
        };
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
        self.settle();
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.settle();
    }

    /// Lets time pass until row 5's image does `what`.
    fn until(&mut self, what: &str) {
        for _ in 0..400 {
            if self.motion() == Some(what) {
                return;
            }
            std::thread::park_timeout(Duration::from_millis(5));
            self.wait(10);
        }
        panic!("the image does {:?} and not {what}", self.motion());
    }

    fn motion(&mut self) -> Option<&'static str> {
        rich(&self.workspace, self.cx, 5).and_then(|snap| snap.motion)
    }

    /// Takes the last play asked for.
    fn play(&mut self) -> Option<(PlayWant, Done<PlayAnswer>)> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.plays.pop()
    }

    /// Answers the last play asked for.
    fn answer(&mut self, answer: PlayAnswer) -> PlayWant {
        let (want, done) = self.play().expect("the image was asked for");
        drop(done.send(answer));
        self.settle();
        want
    }

    /// Whether the image has the button `name`.
    fn has(&mut self, name: &str) -> bool {
        self.button(name).is_some()
    }

    fn button(&mut self, name: &str) -> Option<gpui::Point<gpui::Pixels>> {
        draw(self.cx);
        let id = format!("kyubi.panel.timeline.{}.row.5.image.{name}", self.panel);
        let selector: &'static str = Box::leak(id.into_boxed_str());
        self.cx.debug_bounds(selector).map(|bounds| bounds.center())
    }

    fn press(&mut self, name: &str) {
        let at = self.button(name).expect("the button is drawn");
        self.cx.simulate_click(at, Modifiers::default());
        self.settle();
    }

    fn act(&mut self, action: PlayImage) {
        self.cx.dispatch_action(action);
        self.settle();
    }

    fn status(&mut self) -> Option<String> {
        status(&self.workspace, self.cx)
    }

    fn viewer(&mut self) -> &'static str {
        let workspace = self.workspace.clone();
        self.cx.update(|_, cx| {
            let viewer = workspace.read(cx).snapshot(cx).viewer;
            viewer.expect("the viewer is open").motion
        })
    }
}

fn still(moves: Option<bool>) -> PreviewAnswer {
    PreviewAnswer::Loaded(PreviewPixels {
        width: 200,
        height: 100,
        rgba: vec![200; 80_000],
        moves,
    })
}

const ROW: PlayImage = PlayImage {
    panel: None,
    row: Some(5),
};

/// The pointer on an image plays it, once it rested there: its file is asked
/// for then and not before, and as no press. Leaving it brings the still
/// picture back, and the next visit starts anew.
#[gpui::test]
fn the_pointer_plays_an_image(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    assert_eq!(shown.motion(), Some("still"));
    assert!(shown.has("play"), "the badge says that it moves");
    shown.wait(1000);
    assert!(shown.play().is_none(), "nothing is fetched unasked");

    shown.point(true);
    shown.wait(140);
    assert!(shown.play().is_none(), "the pointer has not rested");
    shown.wait(20);
    let want = shown.answer(playing(Some(Repeat::Infinite)));
    assert_eq!((want.preview, want.room), (PREVIEW, RoomKey(1)));
    assert!(!want.pressed && !want.by_itself);
    shown.until("plays");
    assert!(!shown.has("play"), "no badge while it plays");
    assert!(!shown.has("pause"), "it stops as the pointer leaves");

    shown.point(false);
    assert_eq!(shown.motion(), Some("still"));
    assert!(shown.has("play"));
    shown.point(true);
    shown.wait(200);
    assert!(shown.play().is_some(), "it is opened again");
}

/// A pointer that only passes over an image has nothing fetched, and one
/// that leaves gives up what was asked for.
#[gpui::test]
fn a_pointer_that_passes_asks_for_nothing(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    shown.point(true);
    shown.wait(100);
    shown.point(false);
    shown.wait(1000);
    assert!(shown.play().is_none());

    shown.point(true);
    shown.wait(200);
    let (_, done) = shown.play().expect("it rested");
    shown.point(false);
    assert!(done.is_closed(), "the ask is given up");
}

/// The selected message plays while its list has the keys, as the one under
/// the pointer does.
#[gpui::test]
fn the_selected_message_plays(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    shown.cx.simulate_keystrokes("k");
    shown.settle();
    shown.wait(200);
    let want = shown.answer(playing(Some(Repeat::Infinite)));
    assert!(!want.pressed && !want.by_itself);
    shown.until("plays");
    shown.cx.simulate_keystrokes("j");
    shown.settle();
    assert_eq!(shown.motion(), Some("still"));
}

/// `always` plays at once and says that nobody did anything; the pointer
/// then finds a button that pauses it, and the pause holds until play is
/// pressed.
#[gpui::test]
fn always_plays_and_can_be_paused(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "always");
    let want = shown.answer(playing(Some(Repeat::Infinite)));
    assert!(want.by_itself && !want.pressed);
    shown.until("plays");
    assert!(!shown.has("pause"));
    shown.point(true);
    assert!(shown.has("pause"));
    shown.press("pause");
    assert_eq!(shown.motion(), Some("holds"));
    shown.point(false);
    shown.wait(1000);
    assert_eq!(shown.motion(), Some("holds"));
    shown.press("play");
    shown.until("plays");
    assert!(shown.play().is_none(), "the file was still open");
}

/// With `never` neither the pointer nor the selection plays an image; the
/// badge and the key do, and say that it was pressed.
#[gpui::test]
fn never_waits_for_a_press(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "never");
    shown.point(true);
    shown.cx.simulate_keystrokes("k");
    shown.settle();
    shown.wait(1000);
    assert!(shown.play().is_none());
    shown.press("play");
    let want = shown.answer(playing(Some(Repeat::Infinite)));
    assert!(want.pressed);
    shown.until("plays");
    shown.cx.simulate_keystrokes("g shift-p");
    shown.settle();
    assert_eq!(shown.motion(), Some("holds"));
    shown.cx.simulate_keystrokes("g shift-p");
    shown.settle();
    shown.until("plays");
}

/// While the room's settings have not been read nothing moves unasked.
#[gpui::test]
fn unread_settings_play_nothing(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "no such value");
    shown.point(true);
    shown.wait(1000);
    assert!(shown.play().is_none());
}

/// A system that asks for less motion has nothing play until it is pressed.
#[gpui::test]
fn less_motion_waits_for_a_press(cx: &mut TestAppContext) {
    cx.update(|cx| crate::os_window::pretend_less_motion(true, cx));
    let mut shown = shown(cx, "always");
    shown.point(true);
    shown.wait(1000);
    assert!(shown.play().is_none());
    shown.act(ROW);
    assert!(shown.answer(playing(None)).pressed);
    shown.until("plays");
}

/// An image stops at its frame while its window is not the active one, and
/// goes on once it is.
#[gpui::test]
fn a_window_in_the_back_stops_it(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "always");
    shown.answer(playing(Some(Repeat::Infinite)));
    shown.until("plays");
    shown.cx.deactivate_window();
    shown.settle();
    assert_eq!(shown.motion(), Some("holds"));
    shown.cx.update(|window, _| window.activate_window());
    shown.settle();
    assert_eq!(shown.motion(), Some("plays"));
}

/// A file that names its rounds ends after them, at its last frame, with the
/// badge again, which plays it anew.
#[gpui::test]
fn a_file_ends_and_plays_again(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "always");
    shown.answer(playing(Some(Repeat::Finite(1))));
    shown.until("ended");
    assert!(shown.has("play"));
    shown.wait(1000);
    assert!(shown.play().is_none(), "it does not start by itself");
    shown.press("play");
    assert!(shown.answer(playing(Some(Repeat::Finite(1)))).pressed);
    shown.until("plays");
}

/// A file that proved to stand still has no badge from then on, is not asked
/// for again, and a press says so.
#[gpui::test]
fn a_still_file_is_remembered(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    shown.point(true);
    shown.wait(200);
    shown.answer(PlayAnswer::Still);
    assert!(!shown.has("play"));
    shown.point(false);
    shown.point(true);
    shown.wait(1000);
    assert!(shown.play().is_none());
    shown.act(ROW);
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: this picture does not move")
    );
}

/// What a press cannot bring is said, and what the pointer cannot is not.
#[gpui::test]
fn a_press_that_brings_nothing_says_why(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    shown.point(true);
    shown.wait(200);
    shown.answer(PlayAnswer::Held);
    assert_eq!(shown.status(), None);
    assert!(shown.has("play"), "the badge plays what the settings hold");
    shown.press("play");
    assert!(shown.answer(PlayAnswer::TooLarge).pressed);
    assert_eq!(
        shown.status().as_deref(),
        Some("This animation is too large to play")
    );
    shown.act(ROW);
    shown.answer(PlayAnswer::Failed);
    assert_eq!(
        shown.status().as_deref(),
        Some("The animation could not be loaded")
    );
}

/// A press while the image is asked for without one is not lost: what the
/// settings held back is asked for again, and the rest is said.
#[gpui::test]
fn a_press_counts_while_the_pointer_asks(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "hover");
    shown.point(true);
    shown.wait(200);
    shown.press("play");
    assert!(!shown.answer(PlayAnswer::Held).pressed);
    assert!(shown.answer(PlayAnswer::Held).pressed);
    assert_eq!(
        shown.status().as_deref(),
        Some("The settings hold this animation back")
    );
    shown.point(false);
    shown.act(ROW);
    shown.play().expect("a press asks at once");

    let mut shown = self::shown(cx, "hover");
    shown.point(true);
    shown.wait(200);
    shown.press("play");
    assert!(!shown.answer(PlayAnswer::Still).pressed);
    assert_eq!(
        shown.status().as_deref(),
        Some("This picture does not move")
    );
}

/// A workspace the window shows no more plays nothing, though it is not
/// drawn again; and one that goes away takes its animations with it.
#[gpui::test]
fn a_workspace_not_shown_plays_nothing(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "always");
    shown.answer(playing(Some(Repeat::Infinite)));
    shown.until("plays");
    let workspace = shown.workspace.clone();
    let state = shown.cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| {
            ws.step_back(window, cx);
            ws.motions.state(&Spot::Row(shown.panel, RowKey(5)))
        })
    });
    assert_eq!(state, "still");

    shown.settle();
    shown.answer(playing(Some(Repeat::Infinite)));
    shown.until("plays");
    let gone = workspace.update(shown.cx, |ws, cx| {
        let other = Motions::new(cx);
        ws.previews = PreviewsUi::new(Rc::clone(&other), cx);
        let motions = std::mem::replace(&mut ws.motions, other);
        cx.notify();
        Rc::downgrade(&motions)
    });
    // Two frames, since a window keeps the last one it drew.
    shown.settle();
    shown.settle();
    assert_eq!(gone.strong_count(), 0, "its own task keeps it");
}

/// Only an image that is said to move, or proved to, has the badge; a WebP of
/// which nothing is said is tried under the pointer all the same.
#[gpui::test]
fn the_badge_is_on_what_moves(cx: &mut TestAppContext) {
    for (stated, kind, learned, badge, tried) in [
        (None, ImageKind::Gif, None, true, true),
        (None, ImageKind::WebP, None, false, true),
        (Some(true), ImageKind::WebP, None, true, true),
        (Some(false), ImageKind::Gif, None, false, false),
        (None, ImageKind::Png, None, false, false),
        (None, ImageKind::Png, Some(true), true, true),
        (Some(true), ImageKind::Gif, Some(false), false, false),
        (None, ImageKind::Jpeg, None, false, false),
    ] {
        let row = image_row(5, stated, kind);
        let mut shown = shown_of(cx, "hover", row, learned);
        assert_eq!(shown.has("play"), badge);
        shown.point(true);
        shown.wait(200);
        assert_eq!(shown.play().is_some(), tried);
    }
}

/// The viewer plays whatever the setting says, its key pauses it, and what
/// was pressed in the timeline is not what counts there. The image under it
/// stops.
#[gpui::test]
fn the_viewer_always_plays(cx: &mut TestAppContext) {
    let mut shown = shown(cx, "never");
    shown.act(ROW);
    shown.answer(playing(Some(Repeat::Infinite)));
    shown.until("plays");
    shown.act(ROW);
    assert_eq!(shown.motion(), Some("holds"));
    shown.act(ROW);
    shown.until("plays");

    shown.cx.simulate_keystrokes("k o");
    shown.settle();
    let view = {
        let mut asked = shown.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.views.pop().expect("the viewer asks for the image")
    };
    assert!(view.send(still(Some(true))).is_ok(), "the viewer waits");
    shown.settle();
    assert_eq!(shown.motion(), Some("holds"), "it lies under the viewer");
    assert!(shown.answer(playing(Some(Repeat::Infinite))).pressed);
    for _ in 0..400 {
        if shown.viewer() == "plays" {
            break;
        }
        std::thread::park_timeout(Duration::from_millis(5));
        shown.wait(10);
    }
    assert_eq!(shown.viewer(), "plays");
    shown.cx.simulate_keystrokes("p");
    shown.settle();
    assert_eq!(shown.viewer(), "holds");
    shown.cx.dispatch_action(viewer::PlayPause);
    shown.settle();
    assert_eq!(shown.viewer(), "plays");
}
