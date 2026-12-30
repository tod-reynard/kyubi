// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of playing a file (`player_page.rs`, `sounds.rs`, D851): when it
//! is asked for, what the keys and the mouse do, and what is said where it
//! can't be played. The player is a script: no process runs.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use kyubi_core::animation::ImageKind;
use kyubi_matrix::account::downloads::NotFetched;
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowImage, TimelineRow};
use kyubi_matrix::account::streams::Streamed;
use kyubi_player::wire::{About, Size};
use kyubi_player::{NotPlayed, Picture, Playback, Standing};

use super::super::Plays;
use super::super::media::actions::{JumpInSound, Open};
use super::media::{Shown, file_row, shown_rows};
use super::rich::draw;
use crate::picture::painted;

/// Nothing is asked for that somebody waits for.
const NONE: [u64; 0] = [];
/// The pictures of the scripted file are half a second apart.
const APART: i64 = 500_000;

/// A file of ten seconds, of which the first two are there.
fn script() -> Playback {
    scripted(4, Standing::Whole)
}

/// The same with so many pictures.
fn scripted(pictures: i64, standing: Standing) -> Playback {
    let size = Size {
        width: 4,
        height: 2,
    };
    let about = About {
        duration: Some(10_000_000),
        picture: Some(size),
        sound: true,
    };
    let picture = |nth: i64| Picture {
        at: nth * APART,
        size,
        pixels: vec![200; 32],
    };
    Playback::scripted_part(about, (0..pictures).map(picture).collect(), standing)
}

/// Room 1 with an image (row 3), a video with a picture (row 4), one without
/// (row 5), a sound (row 6) and a video sent as a file (row 7), and how many
/// files were started. Every file ends with `why`, if that is given.
fn player(
    cx: &mut TestAppContext,
    selected: u64,
    why: Option<NotPlayed>,
) -> (Shown<'_>, Rc<Cell<u32>>) {
    let started = Rc::new(Cell::new(0));
    let count = Rc::clone(&started);
    cx.update(|cx| {
        cx.set_global(Plays::new(move |_, _, _| {
            count.set(count.get() + 1);
            Ok(why.map_or_else(script, Playback::scripted_failure))
        }));
    });
    let mut poster = file_row(4, "fox.mp4", FileKind::Video);
    with_file(&mut poster, |source| {
        source.image = Some(RowImage {
            preview: PreviewKey(4),
            size: Some((400, 200)),
            bytes: Some(9_000),
            captioned: false,
            sticker: false,
            moves: Some(false),
            kind: ImageKind::Jpeg,
            drawing: false,
        });
    });
    let rows = vec![
        file_row(3, "fox.png", FileKind::Image),
        poster,
        file_row(5, "lake.mkv", FileKind::Video),
        file_row(6, "rain.flac", FileKind::Audio),
        file_row(7, "notes.txt", FileKind::File),
    ];
    (shown_rows(cx, rows, selected), started)
}

fn with_file(
    row: &mut TimelineRow,
    change: impl FnOnce(&mut kyubi_matrix::account::rows::RowSource),
) {
    let source = row.source.as_mut().and_then(Arc::get_mut);
    change(source.expect("the row has its source"));
}

fn whole() -> Streamed {
    Streamed::whole(vec![1; 64])
}

/// The selector of what the panel draws as `what` for row `key`.
fn drawn(shown: &Shown<'_>, what: &str, key: u64) -> &'static str {
    Box::leak(format!("{what}-{}-{key}", shown.panel).into_boxed_str())
}

fn state(shown: &mut Shown<'_>) -> Option<&'static str> {
    shown.viewer().map(|viewer| viewer.image)
}

fn time(shown: &mut Shown<'_>) -> Option<u64> {
    shown.viewer().and_then(|viewer| viewer.time).map(|t| t.0)
}

fn volume(shown: &mut Shown<'_>) -> Option<(u8, bool)> {
    shown.viewer().and_then(|viewer| viewer.volume)
}

/// A video that is opened is asked for once and plays; one that is only
/// stepped to waits until it is played, and nothing of it is fetched.
#[gpui::test]
fn a_video_plays_when_it_is_opened_and_not_when_it_is_stepped_to(cx: &mut TestAppContext) {
    let (mut shown, started) = player(cx, 4, None);
    shown.keys("o");
    assert_eq!(
        (shown.plays(), state(&mut shown)),
        (vec![4], Some("loading"))
    );
    shown.stream(Ok(whole()));
    assert_eq!((started.get(), state(&mut shown)), (1, Some("playing")));
    assert_eq!(shown.plays(), NONE);

    shown.keys("shift-right");
    let viewer = shown.viewer().expect("the viewer is open");
    assert_eq!((viewer.row, viewer.image), (Some(5), "ready"));
    assert_eq!((viewer.nth, viewer.count), (Some(3), 3));
    assert_eq!(shown.plays(), NONE, "nothing is fetched yet");
    shown.keys("space");
    assert_eq!(shown.plays(), [5]);
    shown.stream(Ok(whole()));
    assert_eq!((started.get(), state(&mut shown)), (2, Some("playing")));

    shown.keys("shift-left shift-left");
    let viewer = shown.viewer().expect("the viewer is open");
    assert_eq!((viewer.row, viewer.image), (Some(3), "loading"));
    shown.keys("q");
    assert_eq!(shown.viewer(), None);
}

/// Every key of a video, in a preset with Vim's keys and one without.
#[gpui::test]
fn a_video_has_the_keys_of_a_player(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 5, None);
    shown.keys("o");
    shown.stream(Ok(whole()));
    shown.keys("space");
    assert_eq!(state(&mut shown), Some("paused"));

    // One picture on, and one back.
    shown.keys("home");
    let before = time(&mut shown);
    assert_eq!(before, Some(0), "it goes to its start");

    assert_eq!(volume(&mut shown), Some((100, false)));
    shown.keys("down down");
    assert_eq!(volume(&mut shown), Some((80, false)));
    shown.keys("m");
    assert_eq!(volume(&mut shown), Some((80, true)));
    shown.keys("up");
    assert_eq!(volume(&mut shown), Some((90, false)), "a key is heard");

    shown.keys("5");
    assert_eq!(time(&mut shown), Some(5_000));
    shown.keys("right");
    assert_eq!(time(&mut shown), Some(10_000));
    shown.keys("left left");
    assert_eq!(time(&mut shown), Some(0));

    // The volume is kept for the next file.
    shown.keys("q");
    shown.keys("o");
    shown.stream(Ok(whole()));
    assert_eq!(volume(&mut shown), Some((90, false)));
}

/// A period shows the next picture, and stops a video that plays.
#[gpui::test]
fn a_period_shows_the_next_picture(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 5, None);
    shown.keys("o");
    shown.stream(Ok(whole()));
    shown.keys(".");
    assert_eq!(state(&mut shown), Some("paused"));
    let first = time(&mut shown).expect("a time");
    shown.keys(".");
    let second = time(&mut shown).expect("a time");
    assert_eq!(second, first + 500, "the next picture");
}

/// By the mouse: a press on the picture pauses, a press on the bar jumps, the
/// bar follows the mouse while the button is down and not after, and the
/// buttons do what their keys do.
#[gpui::test]
fn a_video_is_played_with_the_mouse(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 5, None);
    let card = drawn(&shown, "file", 5);
    shown.click(card);
    assert_eq!(shown.plays(), [5], "a press on its card opens it");
    shown.stream(Ok(whole()));
    shown.click("media-viewer-stage");
    assert_eq!(state(&mut shown), Some("paused"));

    let bar = shown
        .cx
        .debug_bounds("media-viewer-time")
        .expect("the bar is drawn");
    let at = |part: f32| point(bar.left() + bar.size.width * part, bar.center().y);
    let about = |shown: &mut Shown<'_>, wanted: u64| {
        let time = time(shown).expect("a time");
        assert!(time.abs_diff(wanted) < 60, "{time} is not {wanted}");
    };
    shown
        .cx
        .simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::default());
    about(&mut shown, 5_000);
    shown
        .cx
        .simulate_mouse_move(at(0.25), Some(MouseButton::Left), Modifiers::default());
    about(&mut shown, 2_500);
    // Past the end of the bar, above it.
    let past = point(bar.right() + px(5.), bar.top() - px(200.));
    shown
        .cx
        .simulate_mouse_move(past, Some(MouseButton::Left), Modifiers::default());
    about(&mut shown, 10_000);
    shown
        .cx
        .simulate_mouse_move(at(0.75), Some(MouseButton::Left), Modifiers::default());
    shown
        .cx
        .simulate_mouse_up(at(0.75), MouseButton::Left, Modifiers::default());
    shown
        .cx
        .simulate_mouse_move(at(0.1), None, Modifiers::default());
    about(&mut shown, 7_500);
    assert!(
        shown.viewer().is_some(),
        "letting go of the bar closes nothing"
    );

    shown.click("media-viewer-volume");
    let (level, muted) = volume(&mut shown).expect("a volume");
    assert!((45..=55).contains(&level) && !muted, "{level}");
}

/// A file that is not what was sent, one that nobody can play, and one that
/// is held back each say so, and the player's own keys do nothing then.
#[gpui::test]
fn what_cannot_be_played_says_why(cx: &mut TestAppContext) {
    let (mut shown, started) = player(cx, 5, Some(NotPlayed::Refused));
    shown.keys("o");
    shown.stream(Ok(whole()));
    assert_eq!((started.get(), state(&mut shown)), (1, Some("failed")));
    shown.keys("space right . 5");
    assert_eq!(state(&mut shown), Some("failed"));
    shown.keys("q o");
    shown.stream(Err(NotFetched::Altered));
    assert_eq!((started.get(), state(&mut shown)), (1, Some("failed")));
    shown.keys("q o");
    shown.stream(Err(NotFetched::Held));
    assert_eq!((started.get(), state(&mut shown)), (1, Some("held")));
}

/// The picture that came with a video stands in its message with a sign to
/// play it, and a press on it plays the video; until it is there, and where it
/// is held back, the card with the name does. In the viewer it stands in while
/// the video loads, and where the video waits to be played.
#[gpui::test]
fn the_picture_of_a_video_plays_it(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 6, None);
    let answered = |shown: &mut Shown<'_>, answer| {
        let workspace = shown.workspace.clone();
        workspace.update(shown.cx, |ws, cx| {
            ws.preview_answered(0, RoomKey(1), PreviewKey(4), answer, cx);
            cx.notify();
        });
        shown.settle();
    };
    let card = drawn(&shown, "file", 4);
    answered(&mut shown, PreviewAnswer::Held);
    assert!(shown.cx.debug_bounds(card).is_some(), "its card");
    answered(
        &mut shown,
        PreviewAnswer::Loaded(PreviewPixels {
            width: 40,
            height: 20,
            rgba: vec![200; 3_200],
            moves: None,
        }),
    );
    assert!(shown.cx.debug_bounds(card).is_none(), "its picture");
    // The size of the picture the viewer paints over the panel's own.
    let stands_in = |shown: &mut Shown<'_>| {
        painted::take();
        draw(shown.cx);
        let (place, size) = painted::take().pop()?;
        let stage = shown.cx.debug_bounds("media-viewer-stage")?;
        ((place.center().x - stage.center().x).abs() <= px(1.)).then_some(size.width.0)
    };
    let picture = drawn(&shown, "preview", 4);
    shown.click(picture);
    assert_eq!(shown.plays(), [4]);
    assert_eq!(state(&mut shown), Some("loading"));
    assert_eq!(stands_in(&mut shown), Some(40), "while it loads");
    shown.stream(Ok(whole()));
    shown.keys("shift-right shift-left");
    assert_eq!(state(&mut shown), Some("ready"));
    assert_eq!(stands_in(&mut shown), Some(40), "until it is played");
}

/// A sound plays in its message, without the viewer: the same key and the
/// same button pause it. It jumps by its keys and its bar.
#[gpui::test]
fn a_sound_plays_in_its_message(cx: &mut TestAppContext) {
    let (mut shown, started) = player(cx, 6, None);
    assert_eq!(shown.saving(6), Some("here"));
    shown.keys("o");
    assert_eq!((shown.plays(), shown.saving(6)), (vec![6], Some("waiting")));
    // A second press asks for nothing more: the sound is paused before it is
    // there, and goes on with a third.
    shown.keys("o");
    assert_eq!((shown.plays(), shown.saving(6)), (vec![6], Some("paused")));
    shown.keys("o");
    assert_eq!((shown.plays(), shown.saving(6)), (vec![6], Some("waiting")));
    shown.stream(Ok(whole()));
    assert_eq!((started.get(), shown.saving(6)), (1, Some("playing")));
    assert_eq!(shown.viewer(), None);
    let button = drawn(&shown, "sound", 6);
    shown.click(button);
    assert_eq!(shown.saving(6), Some("paused"));
    shown.keys("o");
    assert_eq!(shown.saving(6), Some("playing"));
    shown.keys("shift-right");
    shown.run(JumpInSound { seconds: -5 });
    assert_eq!(shown.status(), None);
    assert_eq!(started.get(), 1);

    // A video that is opened pauses it.
    shown.keys("o o");
    shown.run(Open {
        panel: None,
        row: Some(5),
        drawing: None,
    });
    assert_eq!(shown.plays(), [5]);
    assert_eq!(shown.saving(6), Some("paused"));
}

/// A sound that can't be played says so in the status bar, and can be tried
/// again.
#[gpui::test]
fn a_sound_that_cannot_be_played_says_why(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 6, Some(NotPlayed::NoSpeakers));
    shown.keys("shift-right");
    assert_eq!(
        shown.status().as_deref(),
        Some("Refused: no sound is being played")
    );
    shown.keys("o");
    shown.stream(Ok(whole()));
    assert_eq!(
        shown.status().as_deref(),
        Some("There is nothing to play this with")
    );
    assert_eq!(shown.saving(6), Some("here"));
    shown.keys("o");
    shown.stream(Err(NotFetched::Failed));
    assert_eq!(
        shown.status().as_deref(),
        Some("Not played: the file could not be fetched")
    );
    assert_eq!(shown.saving(6), Some("here"));
}

/// A sound that is still being fetched when a video is opened stands once it is
/// there: the two are never heard at once.
#[gpui::test]
fn a_sound_that_comes_after_a_video_was_opened_is_paused(cx: &mut TestAppContext) {
    let (mut shown, started) = player(cx, 6, None);
    shown.keys("o");
    // The video can't be had, so that only the sound's answer is open.
    shown.run(Open {
        panel: None,
        row: Some(5),
        drawing: None,
    });
    assert_eq!(shown.plays(), [6, 5]);
    shown.stream(Err(NotFetched::Held));
    assert_eq!(state(&mut shown), Some("held"));
    shown.stream(Ok(whole()));
    assert_eq!((started.get(), shown.saving(6)), (1, Some("paused")));
}

fn has_sound(shown: &Shown<'_>) -> bool {
    let read = |ws: &super::super::Workspace, _: &gpui::App| ws.has_sound();
    shown.workspace.read_with(shown.cx, read)
}

/// A sound goes with the room it is from, also one that is paused and of which
/// nothing more is heard that would say so.
#[gpui::test]
fn a_sound_goes_with_its_room(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 6, None);
    shown.keys("o");
    shown.stream(Ok(whole()));
    shown.keys("o");
    assert_eq!(shown.saving(6), Some("paused"));
    assert!(has_sound(&shown));
    shown.run(crate::actions::Close);
    assert!(!has_sound(&shown));
}

/// Nothing plays on in a profile that is not shown: its video closes and its
/// sound stands. One that is disconnected keeps neither.
#[gpui::test]
fn nothing_plays_in_a_profile_that_is_not_shown(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 6, None);
    shown.keys("o");
    shown.stream(Ok(whole()));
    assert_eq!(shown.saving(6), Some("playing"));
    let workspace = shown.workspace.clone();
    shown.cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| ws.step_back(window, cx));
    });
    assert_eq!(shown.saving(6), Some("paused"));

    shown.run(Open {
        panel: None,
        row: Some(5),
        drawing: None,
    });
    shown.stream(Ok(whole()));
    assert_eq!(state(&mut shown), Some("playing"));
    shown.cx.update(|window, cx| {
        workspace.update(cx, |ws, cx| ws.step_back(window, cx));
    });
    assert_eq!(shown.viewer(), None);
    let _stopped = workspace.update(shown.cx, super::super::Workspace::retire);
    assert!(!has_sound(&shown));
}

/// A file of which the rest doesn't come says so at the end of what is here,
/// and does not count as played. Playing it fetches it again and goes on where
/// it ended.
#[gpui::test]
fn a_file_that_ends_early_is_fetched_again(cx: &mut TestAppContext) {
    let (mut shown, _) = player(cx, 5, None);
    // What the next file is.
    let next = Rc::new(Cell::new((4, Standing::Lost)));
    let is_next = Rc::clone(&next);
    shown.cx.update(|_, cx| {
        cx.set_global(Plays::new(move |_, _, _| {
            let (pictures, standing) = is_next.get();
            Ok(scripted(pictures, standing))
        }));
    });
    shown.keys("o");
    shown.stream(Ok(whole()));
    shown.keys(". . . .");
    let ended = time(&mut shown);
    assert_eq!((state(&mut shown), ended), (Some("cut_short"), Some(1_500)));
    next.set((4, Standing::Whole));
    shown.keys("space");
    assert_eq!(shown.plays(), [5], "it is fetched again");
    shown.stream(Ok(whole()));
    assert_eq!(time(&mut shown), ended);

    // The same of a sound.
    next.set((0, Standing::Lost));
    shown.keys("q");
    shown.run(Open {
        panel: None,
        row: Some(6),
        drawing: None,
    });
    shown.stream(Ok(whole()));
    assert_eq!(shown.saving(6), Some("cut_short"));
    shown.keys("j o");
    assert_eq!(shown.plays(), [6]);
}
