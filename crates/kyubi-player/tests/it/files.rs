// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whole files through the real program, confined, in every build that holds
//! FFmpeg (build.rs). The files are synthetic: a second of red, a second of
//! blue, and a tone of 440 Hz (tests/files/README.md).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kyubi_core::playing::{Share, share};
use kyubi_player::wire::{About, Size};
use kyubi_player::{Bytes, Given, Jumped, Next, NotPlayed, Picture, Player, Players, Sound};

const FIT: Size = Size {
    width: 1920,
    height: 1080,
};

/// A file of which so much has arrived, and what was read of it.
#[derive(Clone)]
struct Held {
    file: Arc<Vec<u8>>,
    arrived: usize,
    whole: bool,
    read: Arc<AtomicU64>,
}

impl Held {
    fn whole(file: Vec<u8>) -> Self {
        Self {
            arrived: file.len(),
            file: Arc::new(file),
            whole: true,
            read: Arc::default(),
        }
    }
}

impl Bytes for Held {
    /// What has not arrived never does here: whoever waits is told so.
    fn give(&mut self, at: u64, most: u32) -> Given {
        match share(self.arrived as u64, self.whole, at, most) {
            Share::Bytes { len } => {
                self.read.fetch_add(u64::from(len), Ordering::Relaxed);
                let at = usize::try_from(at).expect("within the file");
                Given::Bytes(self.file[at..at + len as usize].to_vec())
            }
            Share::NoMore => Given::NoMore,
            Share::Wait => Given::Interrupted,
        }
    }
}

fn players() -> Players {
    Players::at(PathBuf::from(env!("CARGO_BIN_EXE_kyubi-player")))
}

fn file(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/files")
        .join(name);
    std::fs::read(path).expect("the test's file")
}

fn open(held: Held) -> Result<(Player, About), NotPlayed> {
    let size = Some(held.file.len() as u64);
    players().open(Box::new(held), size)
}

/// Everything until the end.
fn rest(player: &mut Player, fit: Size) -> (Vec<Picture>, Vec<Sound>) {
    let (mut pictures, mut sounds) = (Vec::new(), Vec::new());
    loop {
        match player.next(fit).expect("it plays") {
            Next::Picture(picture) => pictures.push(picture),
            Next::Sound(sound) => sounds.push(sound),
            Next::End => return (pictures, sounds),
            Next::Interrupted => unreachable!("nobody interrupted it"),
        }
    }
}

/// The colour of a pixel, as red, green and blue, each rounded to none or all.
fn colour(picture: &Picture, x: u32, y: u32) -> [bool; 3] {
    let at = ((y * picture.size.width + x) * 4) as usize;
    let pixel = &picture.pixels[at..at + 4];
    [pixel[2] > 127, pixel[1] > 127, pixel[0] > 127]
}

const RED: [bool; 3] = [true, false, false];
const BLUE: [bool; 3] = [false, false, true];

#[test]
fn a_video_plays_from_its_start_to_its_end() {
    for name in ["index-first.mp4", "index-last.mp4", "vp9.webm"] {
        let (mut player, about) = open(Held::whole(file(name))).expect(name);
        assert_eq!(
            about.picture,
            Some(Size {
                width: 96,
                height: 64
            })
        );
        assert!(about.sound, "{name}");
        let duration = about.duration.expect("it says so");
        assert!(
            (1_900_000..=2_200_000).contains(&duration),
            "{name}: {duration}"
        );
        let (pictures, sounds) = rest(&mut player, FIT);
        assert_eq!(pictures.len(), 20, "{name}");
        for (n, picture) in (0_i64..).zip(&pictures) {
            assert_eq!(picture.pixels.len(), 96 * 64 * 4);
            assert!(
                (picture.at - n * 100_000).abs() < 30_000,
                "{name}: {}",
                picture.at
            );
            let wanted = if n < 10 { RED } else { BLUE };
            assert_eq!(colour(picture, 50, 30), wanted, "{name}, picture {n}");
        }
        let samples: Vec<f32> = sounds.into_iter().flat_map(|sound| sound.samples).collect();
        let moments = samples.len() / 2;
        assert!((90_000..=100_000).contains(&moments), "{name}: {moments}");
        let pitch = pitch(&samples);
        assert!((438..=442).contains(&pitch), "{name}: {pitch}");
    }
}

/// How many times a second the left samples rise through nothing, in the
/// middle second.
fn pitch(samples: &[f32]) -> usize {
    let left: Vec<f32> = samples
        .iter()
        .step_by(2)
        .skip(24_000)
        .take(48_000)
        .copied()
        .collect();
    left.windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

#[test]
fn av1_and_a_sound_alone_play() {
    let (mut player, about) = open(Held::whole(file("av1.mkv"))).expect("AV1");
    assert!(!about.sound);
    let (pictures, _) = rest(&mut player, FIT);
    assert_eq!(pictures.len(), 5);
    assert_eq!(colour(&pictures[0], 10, 10), RED);

    let (mut player, about) = open(Held::whole(file("sound.mp3"))).expect("MP3");
    assert_eq!(about.picture, None);
    let (pictures, sounds) = rest(&mut player, FIT);
    assert_eq!(pictures, []);
    assert!(
        sounds
            .iter()
            .map(|sound| sound.samples.len())
            .sum::<usize>()
            > 80_000
    );
}

/// A phone held upright: red above, blue below.
#[test]
fn a_video_that_says_it_is_turned_is_shown_upright() {
    let (mut player, about) = open(Held::whole(file("turned.mp4"))).expect("it opens");
    let upright = Size {
        width: 32,
        height: 96,
    };
    assert_eq!(about.picture, Some(upright));
    let (pictures, _) = rest(&mut player, FIT);
    assert_eq!(pictures[0].size, upright);
    assert_eq!(colour(&pictures[0], 16, 20), RED);
    assert_eq!(colour(&pictures[0], 16, 80), BLUE);
}

#[test]
fn a_picture_is_no_larger_than_asked_for() {
    let (mut player, _) = open(Held::whole(file("index-first.mp4"))).expect("it opens");
    for (width, height, wanted) in [(48, 48, (48, 32)), (500, 16, (24, 16)), (96, 64, (96, 64))] {
        let Next::Picture(picture) =
            std::iter::from_fn(|| player.next(Size { width, height }).ok())
                .find(|next| matches!(next, Next::Picture(_)))
                .expect("a picture")
        else {
            panic!("a picture");
        };
        assert_eq!((picture.size.width, picture.size.height), wanted);
    }
}

/// A panel can be next to nothing while a window is resized.
#[test]
fn a_tiny_panel_stops_no_video() {
    for (width, height) in [(1, 360), (360, 0), (0, 0), (u32::MAX, 1)] {
        let (mut player, _) = open(Held::whole(file("vp9.webm"))).expect("it opens");
        let (pictures, _) = rest(&mut player, Size { width, height });
        assert_eq!(pictures.len(), 20, "{width} by {height}");
    }
}

/// A file that is over gives all of its pictures and its sound once more from
/// its start.
#[test]
fn a_file_gives_the_same_from_its_start_again() {
    for name in [
        "index-first.mp4",
        "index-last.mp4",
        "sound-ends-first.mp4",
        "vp9.webm",
        "av1.mkv",
        "sound.mp3",
    ] {
        let (mut player, _) = open(Held::whole(file(name))).expect(name);
        let moments = |(pictures, sounds): (Vec<Picture>, Vec<Sound>)| {
            let pictures: Vec<i64> = pictures.iter().map(|picture| picture.at).collect();
            let sounds: usize = sounds.iter().map(|sound| sound.samples.len()).sum();
            (pictures, sounds / 2)
        };
        let (pictures, sounds) = moments(rest(&mut player, FIT));
        assert_eq!(player.seek(0), Ok(Jumped::There), "{name}");
        let again = moments(rest(&mut player, FIT));
        assert_eq!(again.0, pictures, "{name}");
        // A decoder that starts anew may keep back its first moments.
        assert!(
            again.1.abs_diff(sounds) < 3_000,
            "{name}: {sounds}, then {}",
            again.1
        );
    }
}

#[test]
fn it_goes_on_from_where_it_is_sent() {
    for name in ["index-last.mp4", "vp9.webm"] {
        let (mut player, _) = open(Held::whole(file(name))).expect(name);
        for (to, pictures_left, first) in [(1_500_000, 5, BLUE), (300_000, 17, RED)] {
            assert_eq!(player.seek(to), Ok(Jumped::There), "{name}");
            let (pictures, sounds) = rest(&mut player, FIT);
            assert_eq!(pictures.len(), pictures_left, "{name} from {to}");
            assert_eq!(colour(&pictures[0], 5, 5), first);
            let sound = sounds.first().expect("sound too").at;
            assert!((sound - to.cast_signed()).abs() < 60_000, "{name}: {sound}");
        }
    }
}

/// A file that is still loading plays as far as it is there. What waits can be
/// called off, and the file then goes on from elsewhere.
#[test]
fn what_has_not_arrived_is_waited_for_and_can_be_called_off() {
    let whole = file("long.mp4");
    let held = Held {
        arrived: whole.len() * 3 / 4,
        whole: false,
        ..Held::whole(whole)
    };
    let (mut player, _) = open(held).expect("its index is there");
    let mut pictures = 0;
    loop {
        match player.next(FIT).expect("it plays") {
            Next::Picture(_) => pictures += 1,
            Next::Sound(_) => {}
            Next::Interrupted => break,
            Next::End => panic!("it does not end there"),
        }
    }
    assert!((40..115).contains(&pictures), "{pictures}");
    // Where it stopped is unknown, so nothing comes before a jump.
    assert_eq!(player.next(FIT), Ok(Next::Interrupted));
    assert_eq!(player.seek(0), Ok(Jumped::There));
    let first = std::iter::from_fn(|| player.next(FIT).ok())
        .take(50)
        .find_map(|next| match next {
            Next::Picture(picture) => Some(picture.at),
            _ => None,
        })
        .expect("a picture");
    assert_eq!(first, 0);
    // One whose index stands at its end can't open yet.
    let whole = file("index-last.mp4");
    let held = Held {
        arrived: whole.len() / 2,
        whole: false,
        ..Held::whole(whole)
    };
    open(held).expect_err("its index is not there");
}

/// A server need not say how long a file is, and a sender can lie.
#[test]
fn a_length_that_is_unknown_or_wrong_stops_no_file() {
    for size in [None, Some(10), Some(1 << 40)] {
        for name in ["index-first.mp4", "index-last.mp4", "vp9.webm"] {
            let held = Held::whole(file(name));
            let (mut player, _) = players().open(Box::new(held), size).expect(name);
            let (pictures, _) = rest(&mut player, FIT);
            assert_eq!(pictures.len(), 20, "{name}, {size:?}");
        }
    }
}

/// Damage costs what it hit, not the file or kyubi.
#[test]
fn a_damaged_file_plays_as_far_as_it_can() {
    let mut cut = file("index-first.mp4");
    cut.truncate(cut.len() * 3 / 4);
    let (mut player, _) = open(Held::whole(cut)).expect("it opens");
    let (pictures, _) = rest(&mut player, FIT);
    assert!(pictures.len() >= 5, "{}", pictures.len());

    let mut holes = file("vp9.webm");
    let len = holes.len();
    for at in (len / 2..len).step_by(97) {
        holes[at] ^= 0x55;
    }
    let (mut player, _) = open(Held::whole(holes)).expect("it opens");
    let (pictures, _) = rest(&mut player, FIT);
    assert!(pictures.len() >= 5, "{}", pictures.len());
}

#[test]
fn what_is_no_video_is_refused() {
    let noise: Vec<u8> = (0..40_000_u32)
        .map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes()[2])
        .collect();
    for file in [Vec::new(), b"no video".to_vec(), noise] {
        assert_eq!(open(Held::whole(file)).map(drop), Err(NotPlayed::Refused));
    }
}

/// A list of other files opens none of them.
#[test]
fn a_file_that_names_others_is_refused() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/sound.mp3");
    let path = path.display();
    for list in [
        format!("ffconcat version 1.0\nfile '{path}'\n"),
        format!("#EXTM3U\n#EXTINF:1,\n{path}\n#EXT-X-ENDLIST\n"),
        "v=0\nc=IN IP4 127.0.0.1\nm=video 5004 RTP/AVP 96\n".to_owned(),
    ] {
        let opened = open(Held::whole(list.clone().into_bytes()));
        assert_eq!(opened.map(drop), Err(NotPlayed::Refused), "{list}");
    }
}

/// Colours with a number that stands for nothing are none (B1312).
#[test]
fn a_colour_number_nobody_uses_is_ignored() {
    let (mut player, _) = open(Held::whole(file("unused-colours.mkv"))).expect("it opens");
    let (pictures, _) = rest(&mut player, FIT);
    assert_eq!(pictures.len(), 3);
    assert_eq!(colour(&pictures[0], 48, 32), RED);
}
