// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Files that play in time through the real program, with a sound card made
//! here, in every build that holds FFmpeg. What plays is a second of red, a
//! second of blue, and a tone (tests/files/README.md).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use kyubi_core::playing::Share;
use kyubi_core::playing::arriving::{Arriving, Loading, Taken};
use kyubi_player::wire::Size;
use kyubi_player::{
    Feed, NotPlayed, Part, Picture, Playback, Players, Shown, Source, Speakers, Standing,
};

const FIT: Size = Size {
    width: 96,
    height: 64,
};

#[expect(
    clippy::disallowed_methods,
    reason = "a test's own thread, with no executor"
)]
fn sleep(time: Duration) {
    std::thread::sleep(time);
}

/// A file that arrives as the test says.
struct Arrives {
    file: Vec<u8>,
    state: Mutex<Arriving>,
    more: Condvar,
}

impl Arrives {
    fn none(name: &str) -> Arc<Self> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/files")
            .join(name);
        Arc::new(Self {
            file: std::fs::read(path).expect("the test's file"),
            state: Mutex::new(Arriving::new(true, None)),
            more: Condvar::new(),
        })
    }

    fn all(name: &str) -> Arc<Self> {
        let file = Self::none(name);
        file.came(file.file.len());
        file.tell(|state| state.ended(true));
        file
    }

    fn came(&self, len: usize) {
        self.tell(|state| {
            let Taken { skip, take } = state.came(len);
            assert_eq!((skip, take), (0, len));
        });
    }

    fn tell(&self, news: impl FnOnce(&mut Arriving)) {
        news(&mut self.state.lock().expect("no test panics with it"));
        self.more.notify_all();
    }
}

impl Source for Arrives {
    fn size(&self) -> Option<u64> {
        Some(self.file.len() as u64)
    }

    fn part(&self, at: u64, most: u32) -> Part {
        let share = self
            .state
            .lock()
            .expect("no test panics with it")
            .share(at, most);
        match share {
            Some(Share::Bytes { len }) => {
                let at = usize::try_from(at).expect("within the file");
                Part::Bytes(self.file[at..at + len as usize].to_vec())
            }
            Some(Share::NoMore) => Part::NoMore,
            Some(Share::Wait) => Part::Later,
            None => Part::Never,
        }
    }

    fn standing(&self) -> Standing {
        match self.state.lock().expect("no test panics with it").state() {
            Loading::Altered => Standing::Refused(NotPlayed::Altered),
            Loading::TooLarge => Standing::Refused(NotPlayed::TooLarge),
            Loading::Coming => Standing::Coming,
            Loading::Whole => Standing::Whole,
            Loading::Lost => Standing::Lost,
        }
    }

    fn wait(&self, most: Duration) {
        let state = self.state.lock().expect("no test panics with it");
        drop(self.more.wait_timeout(state, most));
    }
}

/// A card that takes ten milliseconds of sound every ten milliseconds, and
/// counts the moments in which it heard something.
struct Card(Arc<AtomicBool>);

impl Drop for Card {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn card(loud: &Arc<AtomicU64>) -> Speakers {
    card_behind(loud, 10)
}

/// The same that is heard `behind` milliseconds after it was given something.
fn card_behind(loud: &Arc<AtomicU64>, behind: u64) -> Speakers {
    let loud = Arc::clone(loud);
    Box::new(move |feed: Feed| {
        let ended = Arc::new(AtomicBool::new(false));
        let card = Card(Arc::clone(&ended));
        std::thread::spawn(move || {
            let mut next = Instant::now();
            while !ended.load(Ordering::Relaxed) {
                let mut out = [0.0; 960];
                feed.fill(&mut out, Duration::from_millis(behind));
                if out.iter().any(|s| s.abs() > 0.01) {
                    loud.fetch_add(1, Ordering::Relaxed);
                }
                next += Duration::from_millis(10);
                sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        Some(Box::new(card))
    })
}

fn none() -> Speakers {
    Box::new(|_feed| None)
}

fn start(source: Arc<Arrives>, speakers: Speakers) -> Playback {
    start_in(FIT, source, speakers)
}

/// The same with room for larger pictures.
fn start_in(fit: Size, source: Arc<Arrives>, speakers: Speakers) -> Playback {
    let players = Players::at(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player")));
    Playback::start(players, source, fit, speakers, || {}).expect("it has a thread")
}

/// Looks at `playback` until `enough` says so.
fn until(playback: &Playback, what: &str, enough: impl Fn(&Shown) -> bool) -> Shown {
    let from = Instant::now();
    loop {
        let shown = playback.shown();
        if enough(&shown) {
            return shown;
        }
        assert!(
            from.elapsed() < Duration::from_secs(30),
            "{what}: still at {} of {:?}, done {}, {:?}",
            shown.position,
            shown.about,
            shown.done,
            shown.failed
        );
        sleep(Duration::from_millis(5));
    }
}

/// Whether a picture is more blue than red.
fn blue(picture: &Picture) -> bool {
    picture.pixels[0] > picture.pixels[2]
}

fn is_blue(shown: &Shown) -> bool {
    shown.picture.as_ref().is_some_and(blue)
}

fn is_red(shown: &Shown) -> bool {
    shown.picture.as_ref().is_some_and(|picture| !blue(picture))
}

#[test]
fn a_video_plays_in_time_with_its_sound() {
    let loud = Arc::default();
    let playback = start(Arrives::all("index-first.mp4"), card(&loud));
    let red = until(&playback, "the first", |s| s.picture.is_some());
    assert!(!is_blue(&red));
    let from = Instant::now();
    until(&playback, "the second half", is_blue);
    let took = from.elapsed();
    assert!(took >= Duration::from_millis(500), "too early: {took:?}");
    let end = until(&playback, "the end", |s| s.done);
    assert!((1_800_000..=2_200_000).contains(&end.position), "{end:?}");
    assert!(end.failed.is_none());
    // Two seconds of a tone.
    let loud = loud.load(Ordering::Relaxed);
    assert!((150..=215).contains(&loud), "{loud}");
    // It starts anew.
    playback.play(true);
    until(&playback, "the start again", |s| {
        is_red(s) && s.position < 1_000_000
    });
}

#[test]
fn a_jump_shows_the_place_at_once_also_while_it_stands() {
    let playback = start(Arrives::all("vp9.webm"), none());
    until(&playback, "the first", |s| s.picture.is_some());
    playback.play(false);
    playback.jump(1_500_000);
    let there = until(&playback, "the second half", is_blue);
    assert!((1_500_000..=1_700_000).contains(&there.position));
    assert!(!there.plays);
    playback.jump(-10_000_000);
    let back = until(&playback, "the start", is_red);
    assert_eq!(back.position, 0);
    playback.tenth(7);
    until(&playback, "seven tenths", is_blue);
}

/// One picture on, and one back, from a place it jumped to, of a file with ten
/// a second.
#[test]
fn a_step_leads_to_the_next_picture_and_to_the_one_before() {
    let playback = start(Arrives::all("vp9.webm"), none());
    until(&playback, "the first", |s| s.picture.is_some());
    playback.play(false);
    playback.jump_to(1_000_000);
    let there = until(&playback, "the middle", |s| s.picture.is_some());
    let there = there.picture.map_or(0, |p| p.at);
    until(&playback, "the ones after", |s| !s.waits);
    playback.step(true);
    let next = until(&playback, "the next", |s| s.picture.is_some());
    let next = next.picture.map_or(0, |p| p.at);
    assert!(
        (there + 1..there + 110_000).contains(&next),
        "{there} {next}"
    );
    playback.step(false);
    let back = until(&playback, "the one before", |s| s.picture.is_some());
    assert!(back.picture.is_some_and(|p| p.at < next) && !back.plays);
}

/// A file of which half is there plays that half, stands, and goes on when the
/// rest comes.
#[test]
fn a_file_plays_while_it_loads() {
    let file = Arrives::none("index-first.mp4");
    let half = file.file.len() / 2;
    let playback = start(Arc::clone(&file), none());
    sleep(Duration::from_millis(100));
    assert!(playback.shown().about.is_none());
    file.came(half);
    until(&playback, "the first half", |s| s.picture.is_some());
    file.came(file.file.len() - half);
    file.tell(|state| state.ended(true));
    let end = until(&playback, "the end", |s| s.done);
    assert!(end.failed.is_none());
    assert!((1_800_000..=2_200_000).contains(&end.position), "{end:?}");
}

/// A file that turns out to be altered stops: the process gets nothing more.
#[test]
fn an_altered_file_stops() {
    let file = Arrives::none("index-first.mp4");
    let half = file.file.len() / 2;
    let playback = start(Arc::clone(&file), none());
    file.came(half);
    until(&playback, "the first half", |s| s.picture.is_some());
    file.came(file.file.len() - half);
    file.tell(|state| state.ended(false));
    let end = until(&playback, "the end", |s| s.failed.is_some());
    assert_eq!(end.failed, Some(NotPlayed::Altered));
    assert!(end.done, "nothing more of it is shown");
}

/// So does one that stands, of which the process wants nothing.
#[test]
fn an_altered_file_goes_also_while_it_stands() {
    let file = Arrives::none("index-first.mp4");
    let playback = start(Arc::clone(&file), none());
    file.came(file.file.len());
    until(&playback, "the first", |s| s.picture.is_some());
    playback.play(false);
    sleep(Duration::from_millis(200));
    assert!(playback.shown().failed.is_none());
    file.tell(|state| state.ended(false));
    let end = until(&playback, "the end", |s| s.failed.is_some());
    assert_eq!(end.failed, Some(NotPlayed::Altered));
}

/// Closing it while its first bytes are still on their way leaves nothing
/// behind.
#[test]
fn a_file_that_is_closed_lets_go_of_its_bytes() {
    let file = Arrives::none("index-first.mp4");
    let playback = start(Arc::clone(&file), none());
    sleep(Duration::from_millis(50));
    drop(playback);
    let from = Instant::now();
    while Arc::strong_count(&file) > 1 {
        assert!(from.elapsed() < Duration::from_secs(10), "it is still held");
        sleep(Duration::from_millis(5));
    }
}

/// A file whose sound ends before its last picture comes to its end and plays
/// again from its start, with a card that is far behind and without one
/// (B1681).
#[test]
fn a_finished_video_starts_again() {
    for speakers in [card_behind(&Arc::default(), 60), none()] {
        let playback = start(Arrives::all("sound-ends-first.mp4"), speakers);
        let end = until(&playback, "the end", |s| s.done);
        assert!((1_900_000..2_200_000).contains(&end.position), "{end:?}");
        playback.play(true);
        until(&playback, "the start again", |s| {
            is_red(s) && !s.done && s.position < 1_000_000
        });
        until(&playback, "the second half again", is_blue);
        until(&playback, "the end again", |s| s.done);
    }
}

/// A video of 3840 by 2160 with 60 pictures a second comes to its end though its
/// sound ends before, with a card that is behind for longer than the few pictures
/// last that may wait (B1683).
#[test]
fn a_very_large_video_ends_with_a_slow_card() {
    let fit = Size {
        width: 3840,
        height: 2160,
    };
    for behind in [200, 400] {
        let loud = Arc::default();
        let file = Arrives::all("large-pictures.mp4");
        let playback = start_in(fit, file, card_behind(&loud, behind));
        let first = until(&playback, "the first", |s| s.picture.is_some());
        assert_eq!(first.picture.expect("just seen").size, fit);
        until(&playback, "the second half", is_blue);
        let end = until(&playback, "the end", |s| s.done);
        assert!((950_000..1_100_000).contains(&end.position), "{end:?}");
        // The tone lasts 30 times as long as what the card takes at once.
        assert!(loud.load(Ordering::Relaxed) >= 25, "its sound was left out");
    }
}
