// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a [`Playback`] does with a process that its file took over, with a file
//! that turns out altered, and with speakers that misbehave. No build needs
//! FFmpeg for these.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kyubi_player::wire::Size;
use kyubi_player::{Feed, NotPlayed, Part, Playback, Players, Shown, Source, Speakers, Standing};

const FIT: Size = Size {
    width: 64,
    height: 64,
};

#[expect(
    clippy::disallowed_methods,
    reason = "a test's own thread, with no executor"
)]
fn sleep(time: Duration) {
    std::thread::sleep(time);
}

/// A file of which nothing is there and more may come, until it is altered.
#[derive(Default)]
struct Coming {
    altered: AtomicBool,
}

impl Source for Coming {
    fn size(&self) -> Option<u64> {
        None
    }

    fn part(&self, _at: u64, _most: u32) -> Part {
        Part::Later
    }

    fn standing(&self) -> Standing {
        if self.altered.load(Ordering::Relaxed) {
            Standing::Refused(NotPlayed::Altered)
        } else {
            Standing::Coming
        }
    }

    fn wait(&self, _most: Duration) {
        sleep(Duration::from_millis(5));
    }
}

fn start(mode: &str, source: &Arc<Coming>, speakers: Speakers) -> Playback {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player-hostile"));
    let players = Players::at(program).with_arg(mode);
    let source = Arc::clone(source);
    Playback::start(players, source, FIT, speakers, || {}).expect("it has a thread")
}

fn none() -> Speakers {
    Box::new(|_feed| None)
}

/// Looks at `playback` until `enough` says so, for as long as `most`.
fn until(
    playback: &Playback,
    what: &str,
    most: Duration,
    mut enough: impl FnMut(&Shown) -> bool,
) -> Shown {
    let from = Instant::now();
    loop {
        let shown = playback.shown();
        if enough(&shown) {
            return shown;
        }
        assert!(from.elapsed() < most, "{what}: {shown:?}");
        sleep(Duration::from_millis(5));
    }
}

const SOON: Duration = Duration::from_secs(20);
/// Less than a process has for an answer.
const AT_ONCE: Duration = Duration::from_secs(3);

/// A card in a test's hand: what it is asked with, once it is open.
fn held(feed: &Arc<Mutex<Option<Feed>>>) -> Speakers {
    let held = Arc::clone(feed);
    Box::new(move |feed| {
        *held.lock().expect("no test panics with it") = Some(feed);
        Some(Box::new(()))
    })
}

/// Pictures of one pixel without end, of a file that claims sound and gives
/// none, are asked for only so often: then the file goes on in silence, which
/// it does nowhere else.
#[test]
fn tiny_pictures_without_end_are_not_all_taken() {
    let feed = Arc::default();
    let playback = start("tiny-pictures", &Arc::default(), held(&feed));
    until(&playback, "it opens", SOON, |s| s.about.is_some());
    let feed = feed.lock().expect("no test panics with it").take();
    let feed = feed.expect("the card is open");
    until(&playback, "it goes on", SOON, |s| {
        feed.fill(&mut [0.0; 960], Duration::ZERO);
        s.position > 0
    });
}

/// The system can let go of the card long after the file ended. That says
/// nothing of the file any more: the user is told that it was altered.
#[test]
fn a_card_that_goes_late_does_not_hide_that_the_file_was_altered() {
    struct Late(Option<Feed>);
    impl Drop for Late {
        fn drop(&mut self) {
            let feed = self.0.take().expect("dropped once");
            std::thread::spawn(move || {
                sleep(Duration::from_millis(100));
                feed.gone();
            });
        }
    }
    let file = Arc::<Coming>::default();
    let speakers = Box::new(|feed| -> Option<Box<dyn std::any::Any + Send>> {
        Some(Box::new(Late(Some(feed))))
    });
    let playback = start("sound-only", &file, speakers);
    until(&playback, "it opens", SOON, |s| s.about.is_some());
    file.altered.store(true, Ordering::Relaxed);
    until(&playback, "it stops", AT_ONCE, |s| s.failed.is_some());
    sleep(Duration::from_millis(400));
    assert_eq!(playback.shown().failed, Some(NotPlayed::Altered));
}

/// What is altered is neither seen nor heard from then on, though the process
/// is at work and doesn't know.
#[test]
fn an_altered_file_stops_while_its_process_works() {
    let file = Arc::<Coming>::default();
    let playback = start("works-on", &file, none());
    until(&playback, "the first", SOON, |s| s.picture.is_some());
    file.altered.store(true, Ordering::Relaxed);
    let end = playback.shown();
    assert_eq!(end.failed, Some(NotPlayed::Altered));
    assert!(end.picture.is_none() && end.done);
}

/// Closing it ends the process whatever it does, and does not wait until that
/// has taken too long.
#[test]
fn a_file_that_is_closed_ends_a_process_that_works() {
    let file = Arc::<Coming>::default();
    let playback = start("works-on", &file, none());
    until(&playback, "the first", SOON, |s| s.picture.is_some());
    drop(playback);
    let from = Instant::now();
    while Arc::strong_count(&file) > 1 {
        assert!(from.elapsed() < AT_ONCE, "its thread still runs");
        sleep(Duration::from_millis(5));
    }
}

/// A sound server that doesn't answer costs the sound and not the pictures.
#[test]
fn speakers_that_hang_do_not_keep_the_pictures_back() {
    let hang = Box::new(|_feed| -> Option<Box<dyn std::any::Any + Send>> {
        sleep(Duration::from_secs(60));
        None
    });
    let playback = start("works-on", &Arc::default(), hang);
    until(&playback, "the first", SOON, |s| s.picture.is_some());
}

/// A jump calls off a question that waits for bytes, after which the process
/// doesn't know where it is. Where it then can't go to the place either, the
/// file goes on from where it was, and is not called damaged.
#[test]
fn a_jump_that_fails_after_one_was_called_off_costs_nothing() {
    let playback = start("goes-nowhere", &Arc::default(), none());
    // The third picture waits for bytes.
    until(&playback, "it waits", SOON, |s| s.position == 40_000);
    sleep(Duration::from_millis(50));
    playback.jump_to(5_000_000);
    let on = until(&playback, "it goes on", SOON, |s| {
        s.failed.is_some() || s.picture.is_some()
    });
    assert_eq!(on.failed, None);
    // It was sent to two places: the one asked for, and back.
    assert!((120_000..5_000_000).contains(&on.position), "{on:?}");
    assert!(on.picture.is_some_and(|picture| picture.pixels[0] == 2));
}
