// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's side of the decoding process against one that lies, hangs or
//! falls over ([verification.md §153](../../../../docs/verification.md),
//! the shell's half of DC-1 to DC-10).

use std::time::{Duration, Instant};

use kyubi_core::media_limits::{MediaLimits, MediaNumbers};
use kyubi_decoder::{Decoder, Kind, NotDecoded, Palette, Program, Tuning};

/// A decoder whose process reports as `mode` says and does what each file
/// says.
fn hostile(mode: &str) -> Decoder {
    let program = Program::at(env!("CARGO_BIN_EXE_kyubi-decoder-hostile").into())
        .with_arg(mode)
        .with_limit(Duration::from_secs(3));
    Decoder::new(program)
}

fn ask(decoder: &Decoder, file: &'static str) -> Result<(u32, u32), NotDecoded> {
    decoder
        .picture(Kind::Preview, 64, file.as_bytes())
        .map(|decoded| decoded.image.dimensions())
}

/// A lie or an end is no picture, and the next file has its answer.
#[test]
fn a_process_that_lies_or_ends_costs_only_its_own_file() {
    let decoder = hostile("honest");
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)));
    for file in [
        "refuse", "end", "wide", "nothing", "endless", "short", "babble",
    ] {
        assert_eq!(ask(&decoder, file), Err(NotDecoded::Refused), "{file}");
        assert_eq!(ask(&decoder, "fine"), Ok((1, 1)), "after {file}");
    }
}

/// A drawing has exactly the size that was asked for (DS-2), and one that
/// ends or holds up its process is not tried again (DS-4).
#[test]
fn a_drawing_is_asked_for_once() {
    let decoder = hostile("honest");
    let draw = |file: &str| {
        let image = decoder.drawing(
            64,
            Palette::PAPER,
            &MediaLimits::defaults(),
            file.as_bytes(),
        );
        image.map(|drawn| drawn.image.dimensions())
    };
    assert_eq!(draw("drawn"), Ok((64, 1)));
    for file in [
        "narrow", "wide", "fine", "nothing", "short", "end", "refuse",
    ] {
        assert_eq!(draw(file), Err(NotDecoded::Refused), "{file}");
    }
    let from = Instant::now();
    assert_eq!(draw("hang"), Err(NotDecoded::Refused));
    let took = from.elapsed();
    assert!(took >= Duration::from_secs(3), "{took:?}");
    assert!(
        took < Duration::from_secs(6),
        "it was asked twice: {took:?}"
    );
    assert_eq!(
        Decoder::default().drawing(64, Palette::PAPER, &MediaLimits::defaults(), b"drawn"),
        Err(NotDecoded::Unavailable)
    );
}

/// Without a test's own limit a drawing has the core's two seconds (DS-3),
/// less than any picture.
#[test]
fn a_drawing_has_two_seconds() {
    let program = Program::at(env!("CARGO_BIN_EXE_kyubi-decoder-hostile").into());
    let decoder = Decoder::new(program.with_arg("honest"));
    assert_eq!(
        decoder
            .drawing(64, Palette::PAPER, &MediaLimits::defaults(), b"drawn")
            .map(|drawn| drawn.image.width()),
        Ok(64)
    );
    let from = Instant::now();
    assert_eq!(
        decoder.drawing(64, Palette::PAPER, &MediaLimits::defaults(), b"hang"),
        Err(NotDecoded::Refused)
    );
    let took = from.elapsed();
    assert!(took >= Duration::from_secs(2), "{took:?}");
    assert!(took < Duration::from_secs(6), "{took:?}");
}

/// The time a drawing has is the user's to set (D1202).
#[test]
fn a_drawing_has_the_time_that_is_set() {
    let program = Program::at(env!("CARGO_BIN_EXE_kyubi-decoder-hostile").into());
    let decoder = Decoder::new(program.with_arg("honest"));
    let limits = MediaLimits::of(MediaNumbers {
        auto_mb: 8,
        largest_mb: 64,
        svg_mb: 1,
        svg_seconds: 4,
        text_preview_kb: 256,
        text_mb: 4,
    });
    let from = Instant::now();
    assert_eq!(
        decoder.drawing(64, Palette::PAPER, &limits, b"hang"),
        Err(NotDecoded::Refused)
    );
    let took = from.elapsed();
    assert!(took >= Duration::from_secs(4), "{took:?}");
    assert!(took < Duration::from_secs(8), "{took:?}");
}

/// Three files are worked on at once, over all accounts, and no more: each
/// process may take 768 MiB (D850). The user may set another number (D1201).
#[test]
fn as_many_are_decoded_at_once_as_is_set() {
    assert_eq!(kyubi_core::decoding::MOST_IN_HAND, 3);
    let decoder = hostile("honest");
    let four = || {
        let from = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert_eq!(ask(&decoder, "slow"), Ok((1, 1))));
            }
        });
        from.elapsed()
    };
    // Each takes half a second, and the fourth waits for one of the others.
    assert!(four() >= Duration::from_secs(1));
    for (at_once, least) in [(1, 2_000), (0, 2_000), (2, 1_000)] {
        let usual = Tuning::default();
        decoder.tune(Tuning { at_once, ..usual });
        let took = four();
        assert!(took >= Duration::from_millis(least), "{at_once}: {took:?}");
    }
}

/// Whether as many processes wait for a file as `wanted`, within a while.
#[expect(
    clippy::disallowed_methods,
    reason = "a test without an executor waits for a process"
)]
fn waits(decoder: &Decoder, wanted: usize) -> bool {
    let from = Instant::now();
    while decoder.waiting() != wanted {
        if from.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Processes wait before the first picture and after each, and as many as is
/// set (D1201).
#[test]
fn processes_wait_for_the_next_file() {
    let usual = Tuning::default();
    assert_eq!((usual.ready, usual.ready_for), (3, None));
    let decoder = hostile("honest");
    assert_eq!(decoder.waiting(), 0, "nobody said that there are to be any");
    decoder.tune(usual);
    assert!(waits(&decoder, 3), "before the first");
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)));
    assert!(waits(&decoder, 3), "after it");
    for ready in [5, 1, 0] {
        decoder.tune(Tuning { ready, ..usual });
        assert!(waits(&decoder, ready as usize), "{ready}");
    }
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)), "without one");
    assert_eq!(decoder.waiting(), 0);
}

/// They end once nobody has asked for as long as is set, and the next
/// picture has them back.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "a test without an executor waits for a process"
)]
fn what_waits_ends_after_the_time_that_is_set() {
    let decoder = hostile("honest");
    let soon = Tuning {
        ready_for: Some(Duration::from_millis(700)),
        ..Tuning::default()
    };
    decoder.tune(soon);
    assert!(waits(&decoder, 3));
    assert!(waits(&decoder, 0), "nobody asked");
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)));
    assert!(waits(&decoder, 3), "somebody did");
    decoder.tune(Tuning::default());
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(decoder.waiting(), 3, "there is no time any more");
}

/// What a process writes after its answer reaches nobody.
#[test]
fn what_follows_an_answer_is_no_ones() {
    let decoder = hostile("honest");
    assert_eq!(ask(&decoder, "more"), Ok((1, 1)));
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)));
}

#[test]
fn a_process_that_hangs_is_ended() {
    let decoder = hostile("honest");
    let from = Instant::now();
    assert_eq!(ask(&decoder, "hang"), Err(NotDecoded::Refused));
    let took = from.elapsed();
    assert!(
        took >= Duration::from_secs(6),
        "it was asked twice: {took:?}"
    );
    assert!(took < Duration::from_secs(60), "{took:?}");
    assert_eq!(ask(&decoder, "fine"), Ok((1, 1)));
}

/// A good picture beside files that end their processes is shown all the
/// same: each has a process of its own (DC-10).
#[test]
fn a_good_picture_survives_its_neighbours() {
    let decoder = hostile("honest");
    std::thread::scope(|scope| {
        let good = scope.spawn(|| ask(&decoder, "slow"));
        let bad: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| ask(&decoder, "end")))
            .collect();
        assert_eq!(good.join().expect("it answers"), Ok((1, 1)));
        for bad in bad {
            assert_eq!(bad.join().expect("it answers"), Err(NotDecoded::Refused));
        }
    });
}

/// A process that does not report, or reports the wrong thing, is handed
/// nothing, and the next one is not started at once.
#[test]
fn a_process_that_is_not_confined_is_handed_nothing() {
    for mode in ["silent", "old", "reaches", "unknown"] {
        let decoder = hostile(mode);
        for _ in 0..3 {
            assert_eq!(
                ask(&decoder, "fine"),
                Err(NotDecoded::Unavailable),
                "{mode}"
            );
        }
        // Only one that says it is another version is taken for an update.
        assert_eq!(decoder.is_of_another_version(), mode == "old", "{mode}");
    }
}

#[test]
fn a_program_that_is_not_there_is_no_picture_yet() {
    let decoder = Decoder::new(Program::at("/no/such/kyubi-decoder".into()));
    assert_eq!(ask(&decoder, "fine"), Err(NotDecoded::Unavailable));
    assert_eq!(
        ask(&Decoder::default(), "fine"),
        Err(NotDecoded::Unavailable)
    );
}
