// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stays of a sound and what goes, on the corpus and on files made here.
//! `song.*` were written by ffmpeg, `sound.wav` too.

use super::*;

const WAV: &[u8] = include_bytes!("../../tests/corpus/sound.wav");
const FLAC: &[u8] = include_bytes!("../../tests/corpus/song.flac");
const M4A: &[u8] = include_bytes!("../../tests/corpus/song.m4a");
const OGG: &[u8] = include_bytes!("../../tests/corpus/song.ogg");
const MP3: &[u8] = include_bytes!("../../tests/corpus/song.mp3");

/// What must never be left of any of the files below.
const SECRET: &[u8] = b"Made up by nobody";

fn holds(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// Cleans, checks that the result is clean and stays as it is, and gives it.
fn cleaned(mime: MimeKey, bytes: &[u8]) -> Cleaned {
    let once = clean(Some(mime), bytes).expect("it can be read");
    let again = clean(Some(mime), &once.bytes).expect("it can be read again");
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

/// A chunk of a WAV file.
fn chunk(name: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend(u32::try_from(data.len()).expect("small").to_le_bytes());
    out.extend(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn riff(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut body = b"WAVE".to_vec();
    body.extend(chunks.concat());
    chunk(*b"RIFF", &body)
}

fn fmt() -> Vec<u8> {
    chunk(
        *b"fmt ",
        &[1, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x40, 0x1f, 0, 0, 1, 0, 8, 0],
    )
}

/// A box of an M4A file.
fn boxed(name: [u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(data.len() + 8)
        .expect("small")
        .to_be_bytes()
        .to_vec();
    out.extend(name);
    out.extend(data);
    out
}

/// A block of a FLAC file.
fn block(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(data.len())
        .expect("small")
        .to_be_bytes()
        .to_vec();
    out[0] = kind;
    out.extend(data);
    out
}

/// Where the first `what` stands.
fn at(bytes: &[u8], what: &[u8]) -> usize {
    bytes
        .windows(what.len())
        .position(|w| w == what)
        .expect("there")
}

/// The file with `extra` put in before place `at`.
fn with(bytes: &[u8], at: usize, extra: &[u8]) -> Vec<u8> {
    [&bytes[..at], extra, &bytes[at..]].concat()
}

/// A recorder's chunks go, whatever their names, and the samples stay.
#[test]
fn a_recorders_chunks_go() {
    let data = chunk(*b"data", &[0x80, 0x81, 0x82]);
    let plain = riff(&[fmt(), data.clone()]);
    assert_eq!(
        clean(Some(MimeKey::Wav), &plain),
        Some(Cleaned {
            bytes: plain.clone(),
            found: Vec::new()
        })
    );
    for name in [
        b"bext", b"iXML", b"LIST", b"id3 ", b"cue ", b"JUNK", b"abcd",
    ] {
        let given = riff(&[
            chunk(*name, SECRET),
            fmt(),
            data.clone(),
            chunk(*name, SECRET),
        ]);
        let out = cleaned(MimeKey::Wav, &given);
        assert!(out.bytes == plain);
        assert_eq!(out.found, [FindingKind::Embedded]);
    }
    let second = riff(&[fmt(), data.clone(), chunk(*b"data", SECRET)]);
    assert!(cleaned(MimeKey::Wav, &second).bytes == plain);
    let behind = [plain.as_slice(), SECRET].concat();
    assert!(cleaned(MimeKey::Wav, &behind).bytes == plain);
    let mut pad = plain.clone();
    *pad.last_mut().expect("not empty") = b'x';
    assert!(cleaned(MimeKey::Wav, &pad).bytes == plain);
}

/// What cannot be read stays and is said: samples a cut-off recording does
/// not count, and a chunk that is longer than the file.
#[test]
fn an_unfinished_wav_file_keeps_its_samples() {
    let mut empty = riff(&[fmt(), chunk(*b"data", b"")]);
    empty.extend([0x80; 9]);
    let mut long = riff(&[fmt(), chunk(*b"data", &[0x80; 8])]);
    let size = at(&long, b"data") + 4;
    long[size..size + 4].fill(0xff);
    for given in [empty, long] {
        let out = cleaned(MimeKey::Wav, &given);
        assert_eq!(out.found, [FindingKind::Unknown]);
        assert_eq!(out.bytes[12..], given[12..]);
    }
}

/// A FLAC file keeps its facts, its seek table and its frames.
#[test]
fn a_flac_file_keeps_two_kinds_of_block() {
    let plain = cleaned(MimeKey::Flac, FLAC).bytes;
    assert!(!holds(&plain, b"Lavf"));
    // Before the only block left, which stays the last one.
    for kind in [1, 2, 4, 5, 6, 9, 0] {
        let given = with(&plain, 4 + 4 + 34, &block(kind | 0x80, SECRET));
        let mut given = given;
        given[4] &= 0x7f;
        let out = cleaned(MimeKey::Flac, &given);
        assert!(out.bytes == plain, "block {kind}");
        assert_eq!(out.found, [FindingKind::Embedded]);
    }
    let mut seek = with(&plain, 4 + 4 + 34, &block(3 | 0x80, &[0xff; 18]));
    seek[4] &= 0x7f;
    assert!(cleaned(MimeKey::Flac, &seek).bytes == seek);
    // Behind the last frame: a tag goes, anything else is said.
    let tag = [plain.as_slice(), b"TAG", SECRET, &[0; 108]].concat();
    assert!(cleaned(MimeKey::Flac, &tag).bytes == plain);
    for behind in [SECRET, b"\x01"] {
        let more = [plain.as_slice(), behind].concat();
        let out = cleaned(MimeKey::Flac, &more);
        assert_eq!(out.found, [FindingKind::Unknown]);
        assert!(out.bytes == more);
    }
}

/// An MP3 file keeps its frames.
#[test]
fn an_mp3_file_keeps_its_frames() {
    let plain = cleaned(MimeKey::Mp3, MP3).bytes;
    assert!(plain.starts_with(&[0xff]));
    let mut ape = b"APETAGEX\xd0\x07\0\0".to_vec();
    ape.extend(
        u32::try_from(SECRET.len() + 32)
            .expect("small")
            .to_le_bytes(),
    );
    ape.extend([0; 16]);
    let ape = [SECRET, &ape].concat();
    let id3 = [b"ID3\x04\0\0\0\0\0".as_slice(), &[17], SECRET].concat();
    for given in [
        [plain.as_slice(), SECRET].concat(),
        [SECRET, plain.as_slice()].concat(),
        [plain.as_slice(), &ape].concat(),
        [id3.as_slice(), &plain, &ape].concat(),
    ] {
        let out = cleaned(MimeKey::Mp3, &given);
        assert!(out.bytes == plain);
        assert_eq!(out.found, [FindingKind::Embedded]);
    }
    // Between two frames, where either side may be the sound.
    let second = 1 + at(&plain[1..], &plain[..2]);
    let given = with(&plain, second, SECRET);
    let out = cleaned(MimeKey::Mp3, &given);
    assert!(out.bytes == given);
    assert_eq!(out.found, [FindingKind::Unknown]);
}

/// An M4A file keeps its length, so its samples stay where it says; the times
/// and the names in it go.
#[test]
fn an_m4a_file_loses_times_and_names_in_place() {
    let mut given = M4A.to_vec();
    for (name, len) in [(b"mvhd", 8), (b"tkhd", 8), (b"mdhd", 8)] {
        let at = at(&given, name) + 8;
        given[at..at + len].fill(0xab);
    }
    let maker = at(&given, b"mp4a") + 4 + 12;
    given[maker..maker + 4].copy_from_slice(b"appl");
    let out = cleaned(MimeKey::M4a, &given);
    assert_eq!(out.bytes.len(), given.len());
    for kind in [
        FindingKind::Time,
        FindingKind::Software,
        FindingKind::Embedded,
    ] {
        assert!(out.found.contains(&kind), "{kind:?}");
    }
    for gone in [
        b"SoundHandler".as_slice(),
        b"udta",
        b"Lavf",
        b"appl",
        &[0xab; 8],
    ] {
        assert!(!holds(&out.bytes, gone));
    }
    let samples = |bytes: &[u8]| {
        let at = at(bytes, b"mdat");
        let len = usize::try_from(be32(bytes, at - 4).expect("a length")).expect("small");
        bytes[at..at - 4 + len].to_vec()
    };
    assert_eq!(samples(&out.bytes), samples(M4A));
}

/// Boxes no list names go wherever they stand, and one that says it is empty
/// is made so.
#[test]
fn an_m4a_file_loses_what_no_list_names() {
    let plain = cleaned(MimeKey::M4a, M4A).bytes;
    for name in [b"uuid", b"meta", b"udta", b"abcd", b"free", b"skip"] {
        let given = [plain.as_slice(), &boxed(*name, SECRET)].concat();
        let out = cleaned(MimeKey::M4a, &given);
        assert_eq!(out.found, [FindingKind::Embedded]);
        assert_eq!(out.bytes.len(), given.len());
        assert_eq!(out.bytes[..plain.len()], plain);
    }
    // The buyer's name in the description of a bought song's samples.
    let mut bought = plain.clone();
    let esds = at(&bought, b"esds") - 4;
    let extra = boxed(*b"pinf", SECRET);
    bought = with(&bought, esds, &extra);
    for name in [
        b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"mp4a",
    ] {
        let len = at(&bought, name) - 4;
        let more =
            be32(&bought, len).expect("a length") + u32::try_from(extra.len()).expect("small");
        bought[len..len + 4].copy_from_slice(&more.to_be_bytes());
    }
    let out = cleaned(MimeKey::M4a, &bought);
    assert_eq!(out.found, [FindingKind::Embedded]);
    assert!(holds(&out.bytes, b"esds"));
    let mut cut = plain.clone();
    cut.extend([0, 0, 1, 0]);
    cut.extend(b"free");
    assert_eq!(cleaned(MimeKey::M4a, &cut).found, [FindingKind::Unknown]);
}

/// The boxes that hold one another down to `stsd`'s entry.
const PATH: [&[u8; 4]; 7] = [
    b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"mp4a",
];

/// `file` with `extra` put in at `place`, and the boxes of `path`, which are
/// around it, made longer.
fn grown(file: &[u8], place: usize, extra: &[u8], path: &[&[u8; 4]]) -> Vec<u8> {
    let mut out = with(file, place, extra);
    for name in path {
        let len = at(&out, *name) - 4;
        let more = be32(&out, len).expect("a length") + u32::try_from(extra.len()).expect("small");
        out[len..len + 4].copy_from_slice(&more.to_be_bytes());
    }
    out
}

/// What the file says, and what is left of `given` when only a finding is
/// reported.
fn asked_about(given: &[u8]) {
    let out = cleaned(MimeKey::M4a, given);
    assert_eq!(out.found, [FindingKind::Unknown]);
    assert!(out.bytes == given);
}

/// A track of chapter titles stays as it is, with what ties it to the sound,
/// and the user is asked. So is a track without a handler.
#[test]
fn a_track_that_is_no_sound_stays_whole() {
    let plain = cleaned(MimeKey::M4a, M4A).bytes;
    let moov = at(&plain, b"moov") - 4;
    let end = moov + usize::try_from(be32(&plain, moov).expect("a length")).expect("small");
    let titles = [
        boxed(*b"tkhd", &[0x11; 84]),
        boxed(
            *b"mdia",
            &[
                boxed(*b"hdlr", b"\0\0\0\0mhlrtextappl\0\0\0\0\0\0\0\0Titles"),
                boxed(*b"minf", &boxed(*b"gmhd", b"look")),
            ]
            .concat(),
        ),
    ]
    .concat();
    let mut given = grown(&plain, end, &boxed(*b"trak", &titles), &[b"moov"]);
    let mdia = at(&given, b"mdia") - 4;
    given = grown(
        &given,
        mdia,
        &boxed(*b"tref", &boxed(*b"chap", &[0, 0, 0, 2])),
        &[b"moov", b"trak"],
    );
    asked_about(&given);
    let mut none = plain;
    let handler = at(&none, b"hdlr");
    none[handler..handler + 4].copy_from_slice(b"free");
    assert!(
        clean(Some(MimeKey::M4a), &none)
            .expect("it can be read")
            .found
            .contains(&FindingKind::Unknown)
    );
}

/// Sound that was cut away in an editor and samples of no track are said, and
/// so is a format whose description no list knows.
#[test]
fn an_m4a_file_says_that_it_holds_more_than_it_plays() {
    let plain = cleaned(MimeKey::M4a, M4A).bytes;
    let list = at(&plain, b"elst") + 12;
    let mut cut = plain.clone();
    cut[list + 4..list + 8].copy_from_slice(&[0, 1, 0, 0]);
    asked_about(&cut);
    let scale = at(&plain, b"mdhd") + 16;
    let mut long = plain.clone();
    long[scale + 4..scale + 8].copy_from_slice(&[0, 0x7f, 0, 0]);
    asked_about(&long);
    let more = [plain.as_slice(), &boxed(*b"mdat", b"left behind")].concat();
    asked_about(&more);
    let mut other = plain;
    let format = at(&other, b"mp4a");
    other[format..format + 4].copy_from_slice(b"samr");
    asked_about(&other);
}

/// The tags of a FLAC file that was put into an M4A file go, and nothing
/// moves.
#[test]
fn a_flac_description_loses_its_tags() {
    let plain = cleaned(MimeKey::M4a, M4A).bytes;
    let facts = block(0, &[7; 34]);
    let description = [
        [0; 4].as_slice(),
        &facts,
        &block(4, SECRET),
        &block(1, SECRET),
        &block(6 | 0x80, SECRET),
    ]
    .concat();
    let esds = at(&plain, b"esds") - 4;
    let given = grown(&plain, esds, &boxed(*b"dfLa", &description), &PATH);
    let out = cleaned(MimeKey::M4a, &given);
    assert_eq!(out.found, [FindingKind::Embedded]);
    assert_eq!(out.bytes.len(), given.len());
    let left = at(&out.bytes, b"dfLa") + 8;
    assert!(out.bytes[left..left + facts.len()] == facts);
    assert_eq!(out.bytes[left + facts.len()], 1);
    assert_eq!(out.bytes[left + facts.len() + 2 * (4 + SECRET.len())], 0x81);
}

/// The name of another file that holds the samples goes, and the user is told
/// that something is missing.
#[test]
fn the_name_of_another_file_goes() {
    let mut given = cleaned(MimeKey::M4a, M4A).bytes;
    let place = at(&given, b"url ") + 4;
    given[place + 3] = 0;
    let path = [
        b"moov", b"trak", b"mdia", b"minf", b"dinf", b"dref", b"url ",
    ];
    let given = grown(&given, place + 4, SECRET, &path);
    let out = clean(Some(MimeKey::M4a), &given).expect("it can be read");
    assert_eq!(out.found, [FindingKind::Unknown, FindingKind::Embedded]);
    assert!(!holds(&out.bytes, SECRET));
}

/// An Ogg file loses its writer's name in place, and each page still says its
/// right checksum.
#[test]
fn an_ogg_file_loses_its_writers_name() {
    let before = clean(Some(MimeKey::Ogg), OGG).expect("it can be read");
    assert_eq!(before.found, [FindingKind::Software, FindingKind::Embedded]);
    let plain = crate::inventory::strip_audio(Some(MimeKey::Ogg), OGG).expect("it can be stripped");
    let out = cleaned(MimeKey::Ogg, &plain);
    assert_eq!(out.found, []);
    assert!(!holds(&plain, b"Lavf"));
    let mut pages = 0;
    let mut place = 0;
    while let Some(len) = plain.get(place..).and_then(|rest| {
        let laces = rest.get(27..27 + usize::from(*rest.get(26)?))?;
        Some(27 + laces.len() + laces.iter().map(|l| usize::from(*l)).sum::<usize>())
    }) {
        let mut page = plain[place..place + len].to_vec();
        let said = le32(&page, 22);
        page[22..26].fill(0);
        assert_eq!(Some(ogg::checksum(&page)), said);
        place += len;
        pages += 1;
    }
    assert!(pages > 1);
    assert_eq!(place, plain.len());

    let behind = [plain.as_slice(), SECRET].concat();
    assert!(cleaned(MimeKey::Ogg, &behind).bytes == plain);
    // Another stream behind the first.
    let mut other = plain.clone();
    other[14] ^= 1;
    let two = [plain.as_slice(), &other].concat();
    assert_eq!(cleaned(MimeKey::Ogg, &two).found, [FindingKind::Unknown]);
}

/// Two files put behind each other hold the tags of the second, whose stream
/// can have the number of the first.
#[test]
fn a_second_file_behind_the_first_is_said() {
    for (mime, bytes) in [
        (MimeKey::Ogg, OGG),
        (MimeKey::Flac, FLAC),
        (MimeKey::M4a, M4A),
    ] {
        let given = [bytes, bytes].concat();
        let out = cleaned(mime, &given);
        assert!(out.found.contains(&FindingKind::Unknown));
    }
}

/// An Ogg file with something between its pages keeps the sound behind it,
/// and the user is asked.
#[test]
fn a_gap_in_an_ogg_file_costs_no_sound() {
    let last = OGG
        .windows(4)
        .rposition(|w| w == b"OggS")
        .expect("a last page");
    let given = with(OGG, last, b"no page");
    let out = crate::inventory::strip_audio(Some(MimeKey::Ogg), &given).expect("it is read");
    assert_eq!(out.len(), given.len());
    let left = cleaned(MimeKey::Ogg, &out).found;
    assert!(left.contains(&FindingKind::Unknown));
}

/// Something put between two frames of a FLAC file is said.
#[test]
fn a_gap_in_a_flac_file_is_said() {
    let plain = cleaned(MimeKey::Flac, FLAC).bytes;
    let frame = &plain[4 + 4 + 34..][..2];
    let second = 4 + 4 + 34 + 2 + at(&plain[4 + 4 + 34 + 2..], frame);
    let given = with(&plain, second, SECRET);
    assert_eq!(cleaned(MimeKey::Flac, &given).found, [FindingKind::Unknown]);
}

/// A part that stays is no longer than what it says, and stands where it
/// belongs.
#[test]
fn a_kept_part_holds_nothing_more() {
    let data = chunk(*b"data", &[0x80, 0x81]);
    let mut long = fmt()[8..].to_vec();
    long.extend([0, 0]);
    let exact = riff(&[chunk(*b"fmt ", &long), data.clone()]);
    assert_eq!(cleaned(MimeKey::Wav, &exact).found, []);
    long.extend(SECRET);
    for given in [
        riff(&[chunk(*b"fmt ", &long), data.clone()]),
        riff(&[fmt(), chunk(*b"fact", SECRET), data]),
    ] {
        assert_eq!(cleaned(MimeKey::Wav, &given).found, [FindingKind::Unknown]);
    }
    let plain = cleaned(MimeKey::M4a, M4A).bytes;
    let end = plain.len();
    asked_about(&with(&plain, end, &boxed(*b"ftyp", SECRET)));
    let moov = at(&plain, b"moov") - 4;
    let inside = moov + usize::try_from(be32(&plain, moov).expect("a length")).expect("small");
    asked_about(&grown(&plain, inside, &boxed(*b"mdat", b""), &[b"moov"]));
}

/// A small file made to take long does not.
#[test]
fn many_small_parts_take_no_time() {
    let mut chunks = Vec::new();
    for name in 0..200_000_u32 {
        chunks.extend((name | 0x8000_0000).to_be_bytes());
        chunks.extend([0; 4]);
    }
    let wav = riff(&[fmt(), chunks]);
    let mut flac = [b"fLaC".as_slice(), &block(0x80, &[0; 34])].concat();
    // A frame's header again and again, each with its right checksum.
    let header = &FLAC[at(FLAC, &[0xff, 0xf8])..][..16];
    flac.extend(header.repeat(60_000));
    let began = std::time::Instant::now();
    drop(clean(Some(MimeKey::Wav), &wav));
    drop(clean(Some(MimeKey::Flac), &flac));
    assert!(began.elapsed() < std::time::Duration::from_secs(5));
}

/// A file cut anywhere is refused, or read without a panic, and a byte changed
/// anywhere too.
#[test]
fn broken_files_are_read_without_a_panic() {
    for (mime, bytes) in [
        (MimeKey::Wav, &WAV[..200]),
        (MimeKey::Flac, &FLAC[..600]),
        (MimeKey::M4a, M4A),
        (MimeKey::Ogg, OGG),
        (MimeKey::Mp3, MP3),
    ] {
        for at in 0..bytes.len().min(5000) {
            drop(clean(Some(mime), &bytes[..at]));
            let mut changed = bytes.to_vec();
            changed[at] ^= 0xff;
            drop(clean(Some(mime), &changed));
        }
    }
}
