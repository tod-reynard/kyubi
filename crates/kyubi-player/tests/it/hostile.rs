// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A process that its file took over, or that falls over, costs its file and
//! nothing else.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use kyubi_player::wire::Size;
use kyubi_player::{Bytes, Given, Next, NotPlayed, Players};

const FIT: Size = Size {
    width: 4096,
    height: 4096,
};

/// Gives what it holds to every question.
struct Always(fn() -> Given);

impl Bytes for Always {
    fn give(&mut self, _at: u64, _most: u32) -> Given {
        (self.0)()
    }
}

fn players(mode: &str) -> Players {
    Players::at(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player-hostile"))).with_arg(mode)
}

fn first(players: &Players, bytes: fn() -> Given) -> Result<Next, NotPlayed> {
    let (mut player, _) = players.open(Box::new(Always(bytes)), None)?;
    let next = player.next(FIT);
    if next.is_err() {
        // It is gone, and stays gone.
        assert_eq!(player.next(FIT), Err(NotPlayed::Refused));
        assert_eq!(player.seek(0), Err(NotPlayed::Refused));
    }
    next
}

#[test]
fn an_honest_stand_in_is_believed() {
    let next = first(&players("honest"), || Given::NoMore).expect("a picture");
    let Next::Picture(picture) = next else {
        panic!("a picture");
    };
    assert_eq!(picture.pixels, [1, 2, 3, 4]);
}

#[test]
fn what_does_not_answer_the_question_ends_it() {
    for mode in [
        "picture-first",
        "babbles",
        "ends",
        "wide",
        "endless",
        "empty",
        "short",
        "long-sound",
        "opens-twice",
        "stops",
        "asks-for-none",
    ] {
        let players = players(mode).with_limit(Duration::from_secs(2));
        let from = Instant::now();
        let next = first(&players, || Given::NoMore);
        assert_eq!(next, Err(NotPlayed::Refused), "{mode}");
        // Only one that still owes a byte is waited for.
        let waits = mode == "short";
        assert_eq!(from.elapsed() > Duration::from_secs(1), waits, "{mode}");
    }
}

/// Told that nobody waits, it may say only that it stopped.
#[test]
fn one_that_asks_again_after_that_is_ended() {
    let next = first(&players("deaf"), || Given::Interrupted);
    assert_eq!(next, Err(NotPlayed::Refused));
}

#[test]
fn a_speaker_gets_numbers_it_can_take() {
    let next = first(&players("loud"), || Given::NoMore).expect("a sound");
    let Next::Sound(sound) = next else {
        panic!("a sound");
    };
    assert_eq!(sound.samples, [0.0, 1.0, -1.0, 0.5]);
}

/// One that works for ever is ended, whether it is silent or asks for more
/// and more, and not for the time it waited for bytes.
#[test]
fn one_that_takes_too_long_is_ended() {
    let limit = Duration::from_millis(400);
    for mode in ["hangs", "greedy"] {
        let from = Instant::now();
        let next = first(&players(mode).with_limit(limit), || Given::NoMore);
        assert_eq!(next, Err(NotPlayed::Refused), "{mode}");
        assert!(from.elapsed() >= limit, "{mode}");
        assert!(from.elapsed() < Duration::from_secs(8), "{mode}");
    }
}

#[test]
fn one_that_is_not_confined_is_asked_nothing() {
    let players = players("reaches");
    let opened = first(&players, || Given::NoMore);
    assert_eq!(opened, Err(NotPlayed::Unavailable));
    let players = Players::at(PathBuf::from("no-such-program"));
    let opened = first(&players, || Given::NoMore);
    assert_eq!(opened, Err(NotPlayed::Unavailable));
}
