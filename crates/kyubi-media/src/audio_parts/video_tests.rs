// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stays of a video and what goes (AT-60 to AT-67), on the corpus and on
//! files made here box by box.

use super::*;

const MP4: &[u8] = include_bytes!("../../tests/corpus/clip.mp4");
const MOV: &[u8] = include_bytes!("../../tests/corpus/clip.mov");

/// What must never be left of any of the files below.
const SECRET: &[u8] = b"Made up by nobody";

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// A box.
fn boxed(name: [u8; 4], data: &[u8]) -> Vec<u8> {
    [&number(data.len() + 8), name.as_slice(), data].concat()
}

fn number(n: usize) -> [u8; 4] {
    u32::try_from(n).expect("small").to_be_bytes()
}

/// A track to be made: its kind, the description of its samples, and its
/// samples, each a chunk of its own.
struct Made {
    kind: [u8; 4],
    entry: Vec<u8>,
    samples: Vec<Vec<u8>>,
    /// What else its box holds.
    extra: Vec<u8>,
    /// The length of each sample and how many a chunk holds, where the table
    /// says one length for all.
    each: Option<(usize, usize)>,
}

fn made(kind: [u8; 4], entry: Vec<u8>, samples: &[&[u8]]) -> Made {
    Made {
        kind,
        entry,
        samples: samples.iter().map(|s| s.to_vec()).collect(),
        extra: Vec::new(),
        each: None,
    }
}

/// The description of pictures, with `boxes` in it.
fn shown(format: [u8; 4], boxes: &[u8]) -> Vec<u8> {
    let mut fields = [0_u8; 78];
    fields[7] = 1;
    fields[25] = 16;
    fields[27] = 16;
    fields[41] = 1;
    fields[75] = 24;
    fields[76..].fill(0xff);
    boxed(format, &[&fields, boxes].concat())
}

/// The description of a sound of two channels of 16 bits, version 0.
fn heard(format: [u8; 4]) -> Vec<u8> {
    let mut fields = [0_u8; 28];
    fields[7] = 1;
    fields[17] = 2;
    fields[19] = 16;
    boxed(format, &fields)
}

fn pictures() -> Made {
    made(
        *b"vide",
        shown(*b"avc1", &boxed(*b"avcC", &[1, 2, 3])),
        &[b"first picture", b"second picture"],
    )
}

fn sound() -> Made {
    made(*b"soun", heard(*b"mp4a"), &[b"a sound", b"another"])
}

/// What a camera writes second by second.
fn places() -> Made {
    made(*b"meta", boxed(*b"mebx", SECRET), &[SECRET, SECRET])
}

/// The box of a track, the `id`th of the file.
fn trak(track: &Made, places: &[usize], id: usize) -> Vec<u8> {
    let sizes = if let Some((each, count)) = track.each {
        [number(0), number(each), number(count * places.len())].concat()
    } else {
        let mut sizes = [number(0), number(0), number(places.len())].concat();
        for sample in &track.samples {
            sizes.extend(number(sample.len()));
        }
        sizes
    };
    let mut offsets = [number(0), number(places.len())].concat();
    for place in places {
        offsets.extend(number(*place));
    }
    let count = track.each.map_or(1, |(_, count)| count);
    let table = [
        boxed(
            *b"stsd",
            &[number(0).as_slice(), &number(1), &track.entry].concat(),
        ),
        boxed(*b"stts", &[number(0), number(0)].concat()),
        boxed(
            *b"stsc",
            &[number(0), number(1), number(1), number(count), number(1)].concat(),
        ),
        boxed(*b"stsz", &sizes),
        boxed(*b"stco", &offsets),
    ]
    .concat();
    let mut handler = [0_u8; 25];
    handler[8..12].copy_from_slice(&track.kind);
    let mut header = [0_u8; 24];
    header[15] = 1;
    header[19] = 1;
    header[20..22].copy_from_slice(&[0x55, 0xc4]);
    let media = [
        boxed(*b"mdhd", &header),
        boxed(*b"hdlr", &handler),
        boxed(*b"minf", &boxed(*b"stbl", &table)),
    ]
    .concat();
    // It is switched on, and a sound is played as loud as it is.
    let mut head = [0_u8; 84];
    head[3] = 1;
    head[12..16].copy_from_slice(&number(id));
    if &track.kind == b"soun" {
        head[36] = 1;
    }
    boxed(
        *b"trak",
        &[
            boxed(*b"tkhd", &head),
            track.extra.clone(),
            boxed(*b"mdia", &media),
        ]
        .concat(),
    )
}

/// A file of these tracks, whose chunks take turns, with `behind` after them in
/// the same box and `extra` in `moov`.
fn file(tracks: &[Made], behind: &[u8], extra: &[u8]) -> Vec<u8> {
    let head = boxed(*b"ftyp", b"isom\0\0\0\0");
    let mut data = Vec::new();
    let mut at = vec![Vec::new(); tracks.len()];
    let longest = tracks.iter().map(|t| t.samples.len()).max().unwrap_or(0);
    for turn in 0..longest {
        for (track, at) in tracks.iter().zip(&mut at) {
            if let Some(sample) = track.samples.get(turn) {
                at.push(head.len() + 8 + data.len());
                data.extend(sample);
            }
        }
    }
    data.extend(behind);
    let mut header = [0_u8; 100];
    header[15] = 1;
    header[19] = 1;
    let mut moov = boxed(*b"mvhd", &header);
    for ((track, at), id) in tracks.iter().zip(&at).zip(1..) {
        moov.extend(trak(track, at, id));
    }
    moov.extend(extra);
    [head, boxed(*b"mdat", &data), boxed(*b"moov", &moov)].concat()
}

/// Cleans, checks that the result is as long as before, is clean and stays as
/// it is, and gives it.
fn cleaned(bytes: &[u8]) -> Cleaned {
    let once = clean(Some(MimeKey::Mp4), bytes).expect("it can be read");
    assert_eq!(once.bytes.len(), bytes.len());
    let again = clean(Some(MimeKey::Mp4), &once.bytes).expect("it can be read again");
    assert!(again.bytes == once.bytes, "a second time changes nothing");
    // What is sent is judged by the second look alone.
    let unread = FindingKind::Unknown;
    assert_eq!(again.found.contains(&unread), once.found.contains(&unread));
    if !once.found.contains(&FindingKind::Unknown) {
        assert_eq!(again.found, [], "nothing is left");
        assert!(!holds(&once.bytes, SECRET));
    }
    once
}

/// Checks that the user is asked about `bytes`, and that no sample of it was
/// written over.
fn asked_about(bytes: &[u8]) {
    let out = cleaned(bytes);
    assert!(out.found.contains(&FindingKind::Unknown));
    let data = data(bytes);
    assert!(out.bytes[data.clone()] == bytes[data]);
}

/// Where the data of the first `mdat` stands.
fn data(bytes: &[u8]) -> Range<usize> {
    let at = bytes.windows(4).position(|w| w == b"mdat").expect("there");
    let len = usize::try_from(be32(bytes, at - 4).expect("a length")).expect("small");
    at + 4..at - 4 + len
}

/// The two clips lose the place, the camera and the writer's name, and no byte
/// of their pictures moves or changes.
#[test]
fn a_clip_loses_what_it_says_in_place() {
    for (mime, clip) in [(MimeKey::Mp4, MP4), (MimeKey::QuickTime, MOV)] {
        let out = clean(Some(mime), clip).expect("it can be read");
        assert!(!out.found.contains(&FindingKind::Unknown));
        assert_eq!(out.bytes.len(), clip.len());
        assert!(out.bytes[data(clip)] == clip[data(clip)]);
        for gone in [b"udta".as_slice(), b"meta", b"Lavf", b"VideoHandler", b"+"] {
            let left = [&out.bytes[..data(clip).start], &out.bytes[data(clip).end..]].concat();
            assert!(!holds(&left, gone));
        }
        let again = clean(Some(mime), &out.bytes).expect("it can be read again");
        assert_eq!(again, out_without_findings(out));
    }
}

fn out_without_findings(out: Cleaned) -> Cleaned {
    Cleaned {
        bytes: out.bytes,
        found: Vec::new(),
    }
}

/// AT-60, AT-63: a track that a camera fills goes, and with it its samples,
/// which stand between the others. Those stay where they are.
#[test]
fn a_track_of_places_goes_with_its_samples() {
    for kind in [b"meta", b"tmcd", b"camm", b"fdsc", b"hint"] {
        let track = Made {
            kind: *kind,
            ..places()
        };
        let given = file(&[pictures(), track, sound()], SECRET, b"");
        let out = cleaned(&given);
        assert_eq!(out.found, [FindingKind::Embedded]);
        for stays in [
            b"first picture".as_slice(),
            b"second picture",
            b"a sound",
            b"another",
        ] {
            let at = given.windows(stays.len()).position(|w| w == stays);
            assert!(at.is_some());
            assert_eq!(out.bytes.windows(stays.len()).position(|w| w == stays), at);
        }
    }
}

/// AT-60: a track the user may see stays whole, and they are asked. The places
/// go all the same.
#[test]
fn subtitles_stay_and_are_asked_about() {
    let titles = made(*b"sbtl", boxed(*b"tx3g", b"a font"), &[b"Hello", b"there"]);
    let tie = boxed(*b"tref", &boxed(*b"chap", &number(2)));
    let first = Made {
        extra: tie.clone(),
        ..pictures()
    };
    let given = file(&[first, titles, places()], b"", b"");
    let out = cleaned(&given);
    assert!(out.found.contains(&FindingKind::Unknown));
    for stays in [b"Hello".as_slice(), b"there", b"a font", &tie] {
        assert!(holds(&out.bytes, stays));
    }
    assert!(!holds(&out.bytes, SECRET));
    // Where nothing else is left, what a track points at says something.
    let first = Made {
        extra: tie.clone(),
        ..pictures()
    };
    let out = cleaned(&file(&[first], b"", b""));
    assert_eq!(out.found, [FindingKind::Embedded]);
    assert!(!holds(&out.bytes, &tie));
}

/// AT-60: a second view, or a microphone recorded apart, is not shown or heard
/// where the first is, so it is said. It is cleaned like the first.
#[test]
fn a_second_track_of_a_kind_is_asked_about() {
    for second in [pictures(), sound()] {
        let second = Made {
            extra: boxed(*b"udta", SECRET),
            ..second
        };
        let given = file(&[pictures(), sound(), second], b"", b"");
        asked_about(&given);
        assert!(!holds(&cleaned(&given).bytes, SECRET));
    }
}

/// In a file of fragments the samples of a track are listed outside of it, so
/// one that would go stays, and the user is asked.
#[test]
fn a_track_of_places_in_fragments_is_asked_about() {
    let mut given = file(&[pictures(), places()], b"", b"");
    given.extend(boxed(*b"moof", &boxed(*b"mfhd", &[0; 8])));
    asked_about(&given);
    let mut given = file(&[pictures(), sound()], b"", b"");
    given.extend(boxed(*b"moof", &boxed(*b"mfhd", &[0; 8])));
    assert_eq!(cleaned(&given).found, []);
    // Samples of a track that the file does not list.
    for (track, listed) in [(1, true), (2, true), (3, false)] {
        let header = boxed(*b"tfhd", &[number(0), number(track)].concat());
        let given = [&given[..], &boxed(*b"moof", &boxed(*b"traf", &header))].concat();
        if listed {
            assert_eq!(cleaned(&given).found, []);
        } else {
            asked_about(&given);
        }
    }
}

/// AT-63: where the tables do not fit each other, nothing among the samples is
/// written over, and the user is asked.
#[test]
fn samples_that_do_not_fit_are_left_alone() {
    let plain = file(&[pictures(), places(), sound()], b"", b"");
    let find = |what: &[u8]| {
        plain
            .windows(what.len())
            .position(|w| w == what)
            .expect("there")
    };
    let first = find(b"stco") + 12;
    let sizes = find(b"stsz") + 16;
    let runs = find(b"stsc") + 12;
    for (at, value) in [
        // Into the sample of another track, before all samples, behind them.
        (first, find(SECRET)),
        (first, 0),
        (first, plain.len() - 4),
        (first, 0x7fff_ffff),
        // Longer than it is, and more samples than chunks hold.
        (sizes, 20),
        (sizes, 0x7fff_ffff),
        (sizes - 4, 3),
        (runs + 4, 2),
        (runs + 4, 0),
        // More entries than the box has room for.
        (sizes - 4, 0x7fff_ffff),
        (first - 4, 0x7fff_ffff),
        (runs - 4, 0x7fff_ffff),
    ] {
        let mut given = plain.clone();
        given[at..at + 4].copy_from_slice(&number(value));
        asked_about(&given);
    }
}

/// AT-64: a sound whose table says one byte for each sample keeps all of it.
#[test]
fn a_plain_sound_keeps_every_byte() {
    for (format, len) in [(b"sowt", 4), (b"in24", 6), (b"ulaw", 2), (b"fl64", 16)] {
        for each in [1, len] {
            let voice = Made {
                each: Some((each, 5)),
                ..made(
                    *b"soun",
                    heard(*format),
                    &[&vec![0x5a; 5 * len], &vec![0xa5; 5 * len]],
                )
            };
            let given = file(&[pictures(), places(), voice], SECRET, b"");
            let out = cleaned(&given);
            assert_eq!(out.found, [FindingKind::Embedded]);
            assert!(holds(&out.bytes, &vec![0x5a; 5 * len]));
            assert!(holds(&out.bytes, &vec![0xa5; 5 * len]));
        }
    }
}

/// The description of a sound in version 1, which says that a packet holds
/// `samples` and takes `bytes`.
fn heard_packed(format: [u8; 4], samples: usize, bytes: usize) -> Vec<u8> {
    let mut fields = heard(format)[8..].to_vec();
    fields[9] = 1;
    fields.extend([number(samples), number(0), number(bytes), number(0)].concat());
    boxed(format, &fields)
}

/// The description of a plain sound in version 2.
fn heard_long(channels: usize, bits: usize, bytes: usize) -> Vec<u8> {
    let mut fields = heard(*b"lpcm")[8..].to_vec();
    fields[9] = 2;
    fields.extend(
        [
            number(72),
            [0; 4],
            [0; 4],
            number(channels),
            number(0x7f00_0000),
            number(bits),
            number(0),
            number(bytes),
            number(1),
        ]
        .concat(),
    );
    boxed(*b"lpcm", &fields)
}

/// AT-64: a description that says less than its format takes shortens no sound,
/// and one that says more is right.
#[test]
fn a_sound_is_as_long_as_the_longest_of_what_is_said() {
    for (entry, len) in [
        // One channel's bytes where both are meant.
        (heard_packed(*b"in24", 1, 3), 6),
        (heard_packed(*b"in24", 1, 6), 6),
        (heard_packed(*b"sowt", 0, 0), 4),
        (heard_long(2, 24, 3), 6),
        (heard_long(2, 24, 6), 6),
    ] {
        let voice = Made {
            each: Some((1, 5)),
            ..made(
                *b"soun",
                entry,
                &[&vec![0x5a; 5 * len], &vec![0xa5; 5 * len]],
            )
        };
        let out = cleaned(&file(&[pictures(), places(), voice], SECRET, b""));
        assert_eq!(out.found, [FindingKind::Embedded]);
        assert!(holds(&out.bytes, &vec![0x5a; 5 * len]));
        assert!(holds(&out.bytes, &vec![0xa5; 5 * len]));
    }
    // Two descriptions can differ in width.
    let entry = [heard(*b"sowt"), heard(*b"fl64")].concat();
    let voice = Made {
        each: Some((1, 5)),
        ..made(*b"soun", entry, &[&[0x5a; 80], &[0xa5; 80]])
    };
    asked_about(&file(&[pictures(), places(), voice], b"", b""));
}

/// AT-60: a sound or pictures that are switched off are not played, so they are
/// said even where they are the only ones.
#[test]
fn a_track_that_is_switched_off_is_asked_about() {
    let plain = file(&[pictures(), sound()], b"", b"");
    assert_eq!(cleaned(&plain).found, []);
    let heads: Vec<_> = (0..plain.len() - 4)
        .filter(|at| &plain[*at..at + 4] == b"tkhd")
        .collect();
    for at in [heads[0] + 7, heads[1] + 7, heads[1] + 4 + 36] {
        let mut given = plain.clone();
        given[at] = 0;
        asked_about(&given);
    }
}

/// An edit list. Each edit says how long it lasts, where it begins and how fast
/// it is played; the file and its tracks count one a second.
fn edited(edits: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut list = [number(0), number(edits.len())].concat();
    for (lasts, from, speed) in edits {
        for field in [lasts, from, speed] {
            list.extend(field.to_be_bytes());
        }
    }
    boxed(*b"edts", &boxed(*b"elst", &list))
}

/// AT-66, AT-67: pictures that the edits leave out are said, whether they are
/// cut away before, between or behind what is shown.
#[test]
fn pictures_cut_away_are_asked_about() {
    const SPEED: u32 = 0x0001_0000;
    let with = |edits: &[(u32, u32, u32)], long: u8, delay: Option<u32>| {
        let extra = edited(edits);
        let track = Made {
            extra,
            ..pictures()
        };
        let mut given = file(&[track], b"", b"");
        let find = |bytes: &[u8], what: &[u8]| {
            let at = bytes.windows(4).position(|w| w == what);
            at.expect("there")
        };
        if let Some(delay) = delay {
            // The two pictures are shown that much later, as where later ones
            // are decoded first. The box takes the place of one of the times.
            let at = find(&given, b"stts") - 4;
            let mut tables = boxed(
                *b"stts",
                &[number(0), number(1), number(2), number(1)].concat(),
            );
            tables.extend(boxed(
                *b"ctts",
                &[[0; 4], number(1), number(2), delay.to_be_bytes()].concat(),
            ));
            given.splice(at..at + 16, tables);
            for name in [b"stbl", b"minf", b"mdia", b"trak", b"moov"] {
                let at = find(&given, name) - 4;
                let len = usize::try_from(be32(&given, at).expect("a length")).expect("small");
                given[at..at + 4].copy_from_slice(&number(len + 32));
            }
        }
        let length = find(&given, b"mdhd") + 4 + 19;
        given[length] = long;
        given
    };
    for (edits, long, delay) in [
        (&[(9, 0, SPEED)][..], 9, None),
        // Nothing is said of the length: all of it.
        (&[(0, 0, SPEED)], 9, None),
        // A wait first, then all.
        (&[(3, u32::MAX, SPEED), (9, 0, SPEED)], 9, None),
        (&[(4, 0, SPEED), (5, 4, SPEED)], 9, None),
        // The first picture is shown late, and the edit begins with it.
        (&[(9, 2, SPEED)], 9, Some(2)),
    ] {
        let out = cleaned(&with(edits, long, delay));
        assert_eq!(out.found, [], "{edits:?}");
    }
    for (edits, long, delay) in [
        (&[(8, 1, SPEED)][..], 9, None),
        (&[(0, 1, SPEED)], 9, None),
        (&[(8, 0, SPEED)], 9, None),
        (&[(9, 3, SPEED)], 9, Some(2)),
        // The middle is left out, though the edits last as long as the pictures.
        (&[(3, 0, SPEED), (3, 0, SPEED), (3, 6, SPEED)], 9, None),
        (&[(4, 0, SPEED), (0, 8, SPEED)], 9, None),
        (&[(0, 0, SPEED), (4, 4, SPEED)], 9, None),
        // Half as fast, and a picture that stands still.
        (&[(9, 0, SPEED / 2)], 9, None),
        (&[(9, 0, 0)], 9, None),
    ] {
        asked_about(&with(edits, long, delay));
    }
}

/// AT-65: a brand can be a mark of the camera's maker, so only those of the
/// format stay.
#[test]
fn a_makers_brand_goes() {
    let plain = file(&[pictures()], b"", b"");
    for (head, left) in [
        (
            b"mp42\0\0\0\x01mp42avc1CAEPisom",
            b"mp42\0\0\0\0mp42avc1\0\0\0\0isom",
        ),
        (
            b"niko\x20\x05\x03\0nikoqt  isomMSNV",
            b"isom\0\0\0\0\0\0\0\0qt  isom\0\0\0\0",
        ),
    ] {
        let moved = head.len() - 8;
        let mut given = [boxed(*b"ftyp", head), plain[16..].to_vec()].concat();
        let at = given.windows(4).position(|w| w == b"stco").expect("there") + 12;
        for at in [at, at + 4] {
            let place = usize::try_from(be32(&given, at).expect("a place")).expect("small");
            given[at..at + 4].copy_from_slice(&number(place + moved));
        }
        let out = cleaned(&given);
        assert_eq!(out.found, [FindingKind::Software]);
        assert_eq!(&out.bytes[8..8 + head.len()], left);
    }
}

/// AT-64: where nothing says how a sound is packed, none of it is written over.
#[test]
fn a_sound_of_unknown_length_is_left_alone() {
    for format in [b"ima4", b"NONE", b"mp4a"] {
        let voice = Made {
            each: Some((1, 64)),
            ..made(*b"soun", heard(*format), &[&[0x5a; 68], &[0xa5; 68]])
        };
        asked_about(&file(&[pictures(), places(), voice], b"", b""));
    }
}

/// AT-63: a sample that lies outside every `mdat` stays, wherever it lies.
#[test]
fn a_sample_in_another_box_stays() {
    for name in [b"free", b"wide", b"uuid", b"abcd"] {
        let plain = file(&[pictures()], b"", b"");
        let mut given = [plain.as_slice(), &boxed(*name, b"a stray sample")].concat();
        let stray = given.len() - 14;
        let first = given.windows(4).position(|w| w == b"stco").expect("there");
        given[first + 12..first + 16].copy_from_slice(&number(stray));
        asked_about(&given);
        assert!(cleaned(&given).bytes == given);
    }
}

/// AT-62: in the description of pictures the encoder's name, a colour profile
/// and any box no list names go, and what a decoder needs stays.
#[test]
fn a_description_of_pictures_loses_names() {
    let boxes = [
        boxed(*b"avcC", &[1, 2, 3]),
        boxed(*b"colr", b"nclx\0\x01\0\x01\0\x01\0"),
        boxed(*b"pasp", &[0, 0, 0, 1, 0, 0, 0, 1]),
        // The light of the room, without which HDR pictures are too bright.
        boxed(*b"amve", &[0, 0, 0x2f, 0xe5, 0x3d, 0x13, 0x40, 0x42]),
    ]
    .concat();
    let gone = [
        boxed(*b"colr", &[b"prof", SECRET].concat()),
        boxed(*b"uuid", SECRET),
        boxed(*b"free", SECRET),
        // `QuickTime` ends a list so.
        vec![0; 4],
    ]
    .concat();
    let mut entry = shown(*b"avc1", &[boxes.as_slice(), &gone].concat());
    entry[8 + 12..8 + 16].copy_from_slice(b"appl");
    entry[8 + 42..8 + 42 + SECRET.len()].copy_from_slice(SECRET);
    let given = file(
        &[Made {
            entry,
            ..pictures()
        }],
        b"",
        b"",
    );
    let out = cleaned(&given);
    assert_eq!(out.found, [FindingKind::Software, FindingKind::Embedded]);
    assert!(holds(&out.bytes, &boxes));
    assert!(!holds(&out.bytes, b"appl"));
    // Sixteen by sixteen pixels, still.
    assert!(holds(&out.bytes, &[0, 16, 0, 16]));

    // A format no list knows stays whole and is said.
    let odd = made(*b"vide", shown(*b"abcd", SECRET), &[b"a picture"]);
    asked_about(&file(&[odd], b"", b""));
}

/// AT-61: what a camera and an editor write beside the tracks goes.
#[test]
fn what_a_video_says_beside_its_tracks_goes() {
    let plain = file(&[pictures(), sound()], b"", b"");
    assert_eq!(cleaned(&plain).found, []);
    for name in [
        b"udta", b"meta", b"uuid", b"wide", b"free", b"abcd", b"prft",
    ] {
        let extra = boxed(*name, SECRET);
        let inside = cleaned(&file(&[pictures(), sound()], b"", &extra));
        assert_eq!(inside.found, [FindingKind::Embedded]);
        let behind = cleaned(&[plain.as_slice(), &extra].concat());
        assert_eq!(behind.found, [FindingKind::Embedded]);
        assert!(behind.bytes[..plain.len()] == plain);
    }
    // A film in pieces: pictures cut away in an editor are said.
    let cut = Made {
        extra: boxed(
            *b"edts",
            &boxed(
                *b"elst",
                &[number(0), number(1), number(1), number(9), number(1 << 16)].concat(),
            ),
        ),
        ..pictures()
    };
    asked_about(&file(&[cut], b"", b""));
    // Compressed tracks are not read, so the file is not.
    let packed = [
        boxed(*b"ftyp", b"qt  \0\0\0\0"),
        boxed(*b"moov", &boxed(*b"cmov", SECRET)),
    ]
    .concat();
    assert_eq!(clean(Some(MimeKey::QuickTime), &packed), None);
}

/// A file cut anywhere is refused, or read without a panic, and a byte changed
/// anywhere too. A second time never changes what the first gave.
#[test]
fn broken_videos_are_read_without_a_panic() {
    let own = file(&[pictures(), places(), sound()], SECRET, b"");
    for bytes in [MP4, MOV, &own] {
        for at in 0..bytes.len() {
            drop(clean(Some(MimeKey::Mp4), &bytes[..at]));
            let mut changed = bytes.to_vec();
            changed[at] ^= 0xff;
            if let Some(out) = clean(Some(MimeKey::Mp4), &changed)
                && !out.found.contains(&FindingKind::Unknown)
            {
                let again = clean(Some(MimeKey::Mp4), &out.bytes).expect("it is read again");
                assert!(again == out_without_findings(out), "byte {at}");
            }
        }
    }
}

/// A small file made to take long does not.
#[test]
fn many_tracks_and_boxes_take_no_time() {
    let mut empty = file(&[pictures()], b"", &boxed(*b"trak", b"").repeat(300_000));
    empty.extend(boxed(*b"mdat", b"").repeat(300_000));
    let many = vec![b"x".as_slice(); 100_000];
    let mut long = file(&[made(*b"vide", shown(*b"avc1", b""), &many)], b"", b"");
    long.extend(boxed(*b"mdat", b"").repeat(100_000));
    let began = std::time::Instant::now();
    for given in [empty, long] {
        let out = clean(Some(MimeKey::Mp4), &given).expect("it can be read");
        assert!(out.found.contains(&FindingKind::Unknown));
    }
    assert!(began.elapsed() < std::time::Duration::from_secs(10));
}
