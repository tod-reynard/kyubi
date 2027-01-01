// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a HEIC or AVIF file says of its pictures, over files that hold
//! nothing else (D856): one that the program would show in another way than it
//! means is refused. FFmpeg draws each of them, and says nothing.

use kyubi_player::items::{Meant, rewritten};

fn meant(file: &[u8]) -> Option<Meant> {
    rewritten(file).map(|(meant, _)| meant)
}

fn boxed(name: [u8; 4], data: &[u8]) -> Vec<u8> {
    let len = u32::try_from(data.len() + 8).expect("small");
    [&len.to_be_bytes(), &name[..], data].concat()
}

fn full(name: [u8; 4], version: u8, data: &[u8]) -> Vec<u8> {
    boxed(name, &[&[version, 0, 0, 0], data].concat())
}

/// The properties a test file has, by their numbers.
const SIZE: u8 = 1;
const CODE: u8 = 2;
const CUT: u8 = 3;
const LEFT: u8 = 4;
const MIRROR: u8 = 5;
const ALPHA: u8 = 6;
const DEPTH: u8 = 7;
const NEW: u8 = 8;
const HALF: u8 = 9;
/// Says that a program has to know the property.
const NEEDED: u8 = 0x80;

fn properties() -> Vec<u8> {
    let all = [
        full(*b"ispe", 0, &[0, 0, 0, 200, 0, 0, 0, 120]),
        boxed(*b"av1C", &[0x81, 0, 0, 0]),
        boxed(*b"clap", &[0; 32]),
        boxed(*b"irot", &[1]),
        boxed(*b"imir", &[0]),
        full(
            *b"auxC",
            0,
            b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0",
        ),
        full(
            *b"auxC",
            0,
            b"urn:mpeg:mpegB:cicp:systems:auxiliary:depth\0",
        ),
        boxed(*b"news", b"?"),
        boxed(*b"irot", &[2]),
    ];
    boxed(*b"ipco", &all.concat())
}

/// One item: its number, its type and its properties, in order.
type Said<'a> = (u16, &'a [u8; 4], &'a [u8]);
/// One reference: its kind, from which item, and to which.
type Referred<'a> = (&'a [u8; 4], u16, &'a [u16]);

fn info(items: &[Said<'_>]) -> Vec<u8> {
    let count = u16::try_from(items.len()).expect("few").to_be_bytes();
    let entries = items.iter().flat_map(|(id, name, _)| {
        full(
            *b"infe",
            2,
            &[&id.to_be_bytes(), &[0, 0], &name[..], &[0]].concat(),
        )
    });
    full(
        *b"iinf",
        0,
        &count.into_iter().chain(entries).collect::<Vec<_>>(),
    )
}

fn told(items: &[Said<'_>]) -> Vec<u8> {
    let count = u32::try_from(items.len()).expect("few").to_be_bytes();
    let entries = items.iter().flat_map(|(id, _, said)| {
        let len = u8::try_from(said.len()).expect("few");
        [&id.to_be_bytes(), &[len][..], *said].concat()
    });
    full(
        *b"ipma",
        0,
        &count.into_iter().chain(entries).collect::<Vec<_>>(),
    )
}

fn referred(links: &[Referred<'_>]) -> Vec<u8> {
    let entries = links.iter().flat_map(|(kind, from, to)| {
        let count = u16::try_from(to.len()).expect("few");
        let to = to.iter().flat_map(|id| id.to_be_bytes());
        let head = [from.to_be_bytes(), count.to_be_bytes()].concat();
        boxed(**kind, &head.into_iter().chain(to).collect::<Vec<_>>())
    });
    full(*b"iref", 0, &entries.collect::<Vec<_>>())
}

fn main_is(id: u16) -> Vec<u8> {
    full(*b"pitm", 0, &id.to_be_bytes())
}

/// Every item has the four bytes `data`, in the box `idat`.
fn places(items: &[Said<'_>]) -> Vec<u8> {
    let count = u16::try_from(items.len()).expect("few").to_be_bytes();
    let entries = items.iter().flat_map(|(id, ..)| {
        let [high, low] = id.to_be_bytes();
        [high, low, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 4]
    });
    let all: Vec<u8> = [0x44, 0].into_iter().chain(count).chain(entries).collect();
    [full(*b"iloc", 1, &all), boxed(*b"idat", b"data")].concat()
}

fn put(parts: &[Vec<u8>]) -> Vec<u8> {
    [
        boxed(*b"ftyp", b"avif\0\0\0\0mif1avif"),
        full(*b"meta", 0, &parts.concat()),
    ]
    .concat()
}

/// A file whose main picture is the item 1.
fn file(items: &[Said<'_>], links: &[Referred<'_>]) -> Vec<u8> {
    let properties = boxed(*b"iprp", &[properties(), told(items)].concat());
    let places = places(items);
    put(&[main_is(1), info(items), properties, referred(links), places])
}

const PLAIN: Option<Meant> = Some(Meant {
    see_through: false,
    cut: false,
});
const SEE_THROUGH: Option<Meant> = Some(Meant {
    see_through: true,
    cut: false,
});

/// A picture alone, with what is said of it.
fn one(said: &[u8]) -> Option<Meant> {
    meant(&file(&[(1, b"av01", said)], &[]))
}

#[test]
fn a_picture_is_cut_turned_and_mirrored_in_this_order() {
    assert_eq!(one(&[SIZE, CODE]), PLAIN);
    assert_eq!(one(&[SIZE, CODE, NEEDED | LEFT, NEEDED | MIRROR]), PLAIN);
    let cut = Some(Meant {
        see_through: false,
        cut: true,
    });
    assert_eq!(one(&[SIZE, CODE, CUT, LEFT, MIRROR]), cut);
    for (said, why) in [
        (&[CODE][..], "no size"),
        (&[CUT, SIZE], "FFmpeg drops a cut before the size"),
        (
            &[SIZE, LEFT, CUT],
            "FFmpeg measures the cut before it turns",
        ),
        (&[SIZE, MIRROR, LEFT], "FFmpeg turns first"),
        (&[SIZE, LEFT, HALF], "FFmpeg keeps the last turn"),
        (&[SIZE, NEEDED | NEW], "nobody knows what it does"),
        (&[SIZE, SIZE], "which of the two"),
        (&[SIZE, LEFT, SIZE], "FFmpeg takes the last size"),
        (&[SIZE, 99], "there is no such property"),
    ] {
        assert_eq!(one(said), None, "{why}");
    }
    // What a program may pass over.
    assert_eq!(one(&[SIZE, NEW, DEPTH, 0]), PLAIN);
}

/// The first picture there is isn't the main one because of that.
#[test]
fn a_main_picture_of_another_kind_is_refused() {
    let hidden = (2, b"av01", &[SIZE, CODE][..]);
    for name in [b"iden", b"iovl", b"av02", b"jpeg", b"tmap", b"mime"] {
        let items = [(1, name, &[SIZE][..]), hidden];
        assert_eq!(meant(&file(&items, &[(b"dimg", 1, &[2])])), None);
    }
    // One there isn't, and one with a long number.
    let items = [hidden];
    assert_eq!(meant(&file(&items, &[])), None);
    let properties = boxed(*b"iprp", &[properties(), told(&items)].concat());
    let at = |pitm| {
        let parts = [pitm, info(&items), properties.clone(), places(&items)];
        meant(&put(&parts))
    };
    assert_eq!(at(main_is(2)), PLAIN);
    assert_eq!(at(full(*b"pitm", 1, &[0, 0, 0, 2])), PLAIN);
    assert_eq!(at(full(*b"pitm", 1, &[0, 2, 0, 0])), None);
}

#[test]
fn a_picture_of_tiles_is_whole_and_so_are_its_tiles() {
    let made_of: Referred<'_> = (b"dimg", 1, &[2, 3]);
    let tiled = |main: &[u8], tile: &[u8], links: &[Referred<'_>]| {
        meant(&file(
            &[
                (1, b"grid", main),
                (2, b"av01", &[SIZE, CODE]),
                (3, b"av01", tile),
            ],
            links,
        ))
    };
    let coded = &[SIZE, CODE];
    assert_eq!(tiled(&[SIZE, LEFT], coded, &[made_of]), PLAIN);
    assert_eq!(tiled(&[SIZE, CUT], coded, &[made_of]), None);
    assert_eq!(tiled(&[SIZE], &[SIZE, CODE, CUT], &[made_of]), None);
    // An older avifenc turns each tile besides the whole, and then draws it
    // turned once.
    let twice = tiled(&[SIZE, LEFT], &[SIZE, CODE, LEFT], &[made_of]);
    assert_eq!(twice, None);
    assert_eq!(tiled(&[SIZE], &[SIZE, CODE, ALPHA], &[made_of]), None);
    assert_eq!(tiled(&[SIZE], coded, &[]), None);
    assert_eq!(tiled(&[SIZE], coded, &[made_of, made_of]), None);
    assert_eq!(tiled(&[SIZE], coded, &[(b"dimg", 1, &[2, 4])]), None);
}

/// What can't be seen stays unseen: every way to say so is followed, or the
/// file refused.
#[test]
fn what_says_how_much_can_be_seen_through_is_used() {
    let main = |said| (1, b"av01", said);
    let coded = &[SIZE, CODE][..];
    let alpha = |said| (2, b"av01", said);
    let bare = &[SIZE, CODE, ALPHA][..];
    let beside: Referred<'_> = (b"auxl", 2, &[1]);
    let file = |items: &[Said<'_>], links: &[Referred<'_>]| meant(&file(items, links));

    assert_eq!(file(&[main(coded), alpha(bare)], &[beside]), SEE_THROUGH);
    // Turned with its picture, or not itself.
    let turned = &[SIZE, CODE, ALPHA, LEFT][..];
    let main_turned = main(&[SIZE, CODE, LEFT]);
    assert_eq!(file(&[main_turned, alpha(turned)], &[beside]), SEE_THROUGH);
    assert_eq!(file(&[main_turned, alpha(bare)], &[beside]), SEE_THROUGH);
    assert_eq!(file(&[main(coded), alpha(turned)], &[beside]), None);
    let half = &[SIZE, CODE, ALPHA, HALF][..];
    assert_eq!(file(&[main_turned, alpha(half)], &[beside]), None);
    let main_cut = main(&[SIZE, CODE, CUT]);
    assert_eq!(file(&[main_cut, alpha(bare)], &[beside]), None);
    // One for two pictures, two for one, and colours multiplied by it.
    let other = (3, b"av01", coded);
    let two: Referred<'_> = (b"auxl", 2, &[1, 3]);
    assert_eq!(file(&[main(coded), alpha(bare), other], &[two]), None);
    let second = (3, b"av01", bare);
    let both = [beside, (b"auxl", 3, &[1][..])];
    assert_eq!(file(&[main(coded), alpha(bare), second], &both), None);
    let multiplied = [beside, (b"prem", 1, &[2][..])];
    assert_eq!(file(&[main(coded), alpha(bare)], &multiplied), None);
    // Of a kind the program doesn't draw.
    let odd = (2, b"iden", bare);
    assert_eq!(file(&[main(coded), odd], &[beside]), None);
    // A map of depths is none, nor is one that is another picture's.
    let depth = alpha(&[SIZE, CODE, DEPTH]);
    assert_eq!(file(&[main(coded), depth], &[beside]), PLAIN);
    let elsewhere: Referred<'_> = (b"auxl", 2, &[3]);
    assert_eq!(
        file(&[main(coded), alpha(bare), other], &[elsewhere]),
        PLAIN
    );
}

#[test]
fn tiles_that_can_be_seen_through_are_refused_unless_the_whole_says_so() {
    let coded = &[SIZE, CODE][..];
    let bare = &[SIZE, CODE, ALPHA][..];
    let items = [
        (1, b"grid", &[SIZE][..]),
        (2, b"av01", coded),
        (3, b"av01", bare),
        (4, b"grid", &[SIZE, ALPHA][..]),
    ];
    let [color, tiles] = [(b"dimg", 1, &[2][..]), (b"dimg", 4, &[3][..])];
    let whole = (b"auxl", 4, &[1][..]);
    let each = (b"auxl", 3, &[2][..]);
    let file = |links: &[Referred<'_>]| meant(&file(&items, links));
    assert_eq!(file(&[color, tiles, whole]), SEE_THROUGH);
    assert_eq!(file(&[color, tiles, each]), None);
    assert_eq!(file(&[color, tiles, whole, each]), None);
    assert_eq!(file(&[color, whole]), None);
}

/// Two of what a file has once, and boxes that don't fit.
#[test]
fn what_can_be_read_in_two_ways_is_refused() {
    let items = [(1, b"av01", &[SIZE, CODE][..])];
    let whole = file(&items, &[]);
    assert_eq!(meant(&whole), PLAIN);
    // A tail that is no box changes nothing.
    assert_eq!(meant(&[&whole[..], b"tail"].concat()), PLAIN);
    let meta = &whole[24..];
    assert_eq!(meta[4..8], *b"meta");
    assert_eq!(meant(&[&whole[..], meta].concat()), None);
    let twice = [items[0], items[0]];
    assert_eq!(meant(&file(&twice, &[])), None);
    let said = boxed(*b"iprp", &[properties(), told(&items)].concat());
    let twice = [main_is(1), main_is(2), info(&items), said, places(&items)];
    assert_eq!(meant(&put(&twice)), None);
    for len in 24..whole.len() {
        assert_eq!(meant(&whole[..len]), None, "cut after {len}");
    }
}

/// FFmpeg looks for some boxes wherever they stand, and takes a film's first
/// picture for the main one. It gets the one picture and nothing else.
#[test]
fn ffmpeg_gets_what_was_read_and_nothing_else() {
    let main = (7, b"av01", &[SIZE, CODE, NEW, LEFT][..]);
    let map = (9, b"av01", &[SIZE, CODE, ALPHA][..]);
    let hidden = (2, b"hvc1", &[SIZE, CODE, MIRROR][..]);
    let items = [hidden, main, map];
    let links: [Referred<'_>; 3] = [(b"auxl", 9, &[7]), (b"thmb", 2, &[7]), (b"dimg", 7, &[2])];
    let said = boxed(*b"iprp", &[properties(), told(&items)].concat());
    let read = [
        main_is(7),
        info(&items),
        said,
        referred(&links),
        places(&items),
    ];
    let whole = put(&read);
    let around = [
        main_is(2),
        boxed(*b"moov", b"a film"),
        whole.clone(),
        boxed(*b"udta", &main_is(2)),
    ];
    let (seen, file) = rewritten(&around.concat()).expect("it is read");
    assert_eq!(Some(seen), SEE_THROUGH);
    assert_eq!(rewritten(&whole), Some((seen, file.clone())));
    // Read again it says the same, in the same bytes.
    assert_eq!(rewritten(&file), Some((seen, file.clone())));
    let count = |name: &[u8]| file.windows(name.len()).filter(|w| *w == name).count();
    let names = [
        "infe", "ispe", "av1C", "irot", "auxC", "auxl", "pitm", "data",
    ];
    assert_eq!(
        names.map(|name| count(name.as_bytes())),
        [2, 1, 1, 1, 1, 1, 1, 1]
    );
    let gone = [
        "hvc1", "imir", "news", "thmb", "dimg", "moov", "udta", "clap",
    ];
    assert_eq!(gone.map(|name| count(name.as_bytes())), [0; 8]);
}

/// A length of 0 stands for all bytes there are, and none are no picture.
#[test]
fn an_item_without_bytes_is_refused() {
    let items = [(1, b"av01", &[SIZE, CODE][..])];
    let said = boxed(*b"iprp", &[properties(), told(&items)].concat());
    let at = |begin, len| {
        let entry = [0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, begin, 0, 0, 0, len];
        let place = full(*b"iloc", 1, &[&[0x44, 0, 0, 1], &entry[..]].concat());
        let place = [place, boxed(*b"idat", b"data")].concat();
        rewritten(&put(&[main_is(1), info(&items), said.clone(), place]))
    };
    let (_, file) = at(1, 0).expect("the rest");
    assert!(file.ends_with(b"mdatata"));
    assert_eq!(at(1, 3), at(1, 0));
    assert_eq!(at(4, 0), None);
    assert_eq!(at(1, 4), None);
}

/// Names that are only like that of a map stand for none.
#[test]
fn a_map_is_known_by_its_whole_name() {
    let file = |name: &[u8]| {
        let aux = full(*b"auxC", 0, &[name, b"\0"].concat());
        let size = full(*b"ispe", 0, &[0, 0, 0, 2, 0, 0, 0, 2]);
        let all = boxed(*b"ipco", &[size, boxed(*b"av1C", &[0; 4]), aux].concat());
        let items = [
            (1, b"av01", &[SIZE, CODE][..]),
            (2, b"av01", &[SIZE, CODE, 3][..]),
        ];
        let said = boxed(*b"iprp", &[all, told(&items)].concat());
        let link = referred(&[(b"auxl", 2, &[1])]);
        meant(&put(&[
            main_is(1),
            info(&items),
            said,
            link,
            places(&items),
        ]))
    };
    assert_eq!(file(b"urn:mpeg:hevc:2015:auxid:1"), SEE_THROUGH);
    assert_eq!(file(b"urn:mpeg:hevc:2015:auxid:10"), PLAIN);
    assert_eq!(file(b"urn:com:example:alpha"), PLAIN);
}

/// Whatever is changed in a file, it is read or refused, and what FFmpeg gets
/// reads the same again.
#[test]
fn a_damaged_file_is_refused_or_read_in_one_way() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files/still");
    let mut chance = 1_u32;
    let mut next = |below: usize| {
        // xorshift32, for the same files in every run.
        chance ^= chance << 13;
        chance ^= chance >> 17;
        chance ^= chance << 5;
        usize::try_from(chance).expect("32 bits") % below
    };
    let mut read = 0;
    for entry in std::fs::read_dir(dir).expect("the test's files") {
        let whole = std::fs::read(entry.expect("a file").path()).expect("it reads");
        assert!(rewritten(&whole).is_some());
        for _ in 0..400 {
            let mut bytes = whole.clone();
            for _ in 0..=next(4) {
                let at = next(bytes.len().min(700));
                bytes[at] = [0, 1, 2, 255, bytes[at] ^ 1, bytes[at].wrapping_add(8)][next(6)];
            }
            bytes.truncate(whole.len() - next(8) / 7 * next(whole.len()));
            if let Some((seen, file)) = rewritten(&bytes) {
                assert_eq!(rewritten(&file), Some((seen, file)));
                read += 1;
            }
        }
    }
    assert!(read > 500, "{read}");
}
