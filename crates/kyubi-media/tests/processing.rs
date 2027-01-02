// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the processing step's decisions in `kyubi_core::attachment`
//! (component 17 of verification.md, AT-9 to AT-17), kept here because the
//! verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! This crate does the byte work those decisions direct (`tests/pipeline.rs`
//! tests it through the real parsers). Each rule the
//! answers are compared with is written apart from the core's, from the
//! sentences of privacy-and-security.md (Metadata in content); the
//! orientation blocks are also read back by the `image` crate's own EXIF
//! reader.

use image::metadata::Orientation;
use kyubi_core::attachment::{
    Action, ActionFacts, Finding, FindingKind, GifBlock, Inventory, MimeKey, Naming, Sniffed, Stem,
    Transform, Unstrippable, Upload, UploadDest, Verdict, attachment_action, attachment_permit,
    gif_verdict, jpeg_verdict, kept_places, orientation_block, orientation_exif,
    orientation_of_block, orientation_transform, png_verdict, webp_flags, webp_verdict,
};
use kyubi_core::key_pool::AcctId;

const MIMES: [Option<MimeKey>; 19] = [
    Some(MimeKey::Jpeg),
    Some(MimeKey::Png),
    Some(MimeKey::Gif),
    Some(MimeKey::Webp),
    Some(MimeKey::Heic),
    Some(MimeKey::Avif),
    Some(MimeKey::Mp4),
    Some(MimeKey::Webm),
    Some(MimeKey::QuickTime),
    Some(MimeKey::Ogg),
    Some(MimeKey::Mp3),
    Some(MimeKey::M4a),
    Some(MimeKey::Flac),
    Some(MimeKey::Wav),
    Some(MimeKey::Pdf),
    Some(MimeKey::Zip),
    Some(MimeKey::Text),
    Some(MimeKey::Svg),
    None,
];

/// What a parse of an item found: a failure, nothing, or some findings.
fn inventories() -> Vec<Inventory> {
    let finding = |id| Finding {
        id,
        kind: FindingKind::Location,
    };
    vec![
        Inventory {
            findings: Vec::new(),
            parse_ok: false,
        },
        Inventory {
            findings: vec![finding(1)],
            parse_ok: false,
        },
        Inventory {
            findings: Vec::new(),
            parse_ok: true,
        },
        Inventory {
            findings: vec![finding(1)],
            parse_ok: true,
        },
        Inventory {
            findings: vec![finding(1), finding(2)],
            parse_ok: true,
        },
    ]
}

/// AT-9, the rule written apart: what the processing step does to an item,
/// or `None` when it leaves the item as it is.
fn processed(facts: ActionFacts, parse_ok: bool) -> Option<Action> {
    if !facts.strip {
        return None;
    }
    let mime = facts.mime?;
    match mime {
        // "Default: re-encode"; "original quality keeps the encoded image
        // and removes metadata by allow-list"; animated images use the
        // allow-lists, "because `image` cannot encode them".
        MimeKey::Jpeg | MimeKey::Png | MimeKey::Webp | MimeKey::Gif => {
            if facts.animated {
                parse_ok.then_some(Action::Strip)
            } else if facts.original_quality && parse_ok {
                Some(Action::Strip)
            } else {
                Some(Action::ReEncode)
            }
        }
        // Only the confined process decodes them, and one picture of each: a
        // file that moves is not to become a still without a word (Q335 (d)).
        MimeKey::Heic | MimeKey::Avif => {
            (facts.decoder && !facts.animated).then_some(Action::ReEncode)
        }
        // "By default a picture of it is sent"; "at original quality the SVG
        // itself is sent, cleaned"; "one that cannot be drawn goes as a file,
        // cleaned" (D1375).
        MimeKey::Svg => {
            if facts.decoder && !facts.original_quality {
                Some(Action::ReEncode)
            } else {
                parse_ok.then_some(Action::Strip)
            }
        }
        // Cleaned in place, by the keep lists of their parts.
        MimeKey::Mp4
        | MimeKey::QuickTime
        | MimeKey::Ogg
        | MimeKey::Mp3
        | MimeKey::M4a
        | MimeKey::Flac
        | MimeKey::Wav => parse_ok.then_some(Action::Strip),
        // "Documents and archives are detected and warned about, never
        // rewritten."
        MimeKey::Webm | MimeKey::Pdf | MimeKey::Zip | MimeKey::Text => None,
    }
}

/// AT-9 and AT-10: every sniffed type under every setting, decoder and parse
/// result gets the action the rule gives, and an item left as it is gets
/// the answer the permit gives for the same inventory.
#[test]
fn at9_at10_the_action_follows_the_type_the_settings_and_the_parse() {
    let mut cases = 0_u32;
    for mime in MIMES {
        // The permit is asked with the type the action was asked with.
        let video = matches!(
            mime,
            Some(MimeKey::Mp4 | MimeKey::Webm | MimeKey::QuickTime)
        );
        let upload = Upload {
            acct: AcctId::new(7),
            dest: UploadDest::Room(3),
            item: 11,
            sniffed: Sniffed {
                stem: if video { Stem::Video } else { Stem::File },
                mime,
            },
            caption: None,
            naming: Naming::Neutral,
        };
        for animated in [false, true] {
            for strip in [false, true] {
                for original_quality in [false, true] {
                    for unstrippable in [Unstrippable::Ask, Unstrippable::Refuse] {
                        for decoder in [false, true] {
                            for inventory in inventories() {
                                let facts = ActionFacts {
                                    mime,
                                    animated,
                                    strip,
                                    original_quality,
                                    unstrippable,
                                    decoder,
                                };
                                let action = attachment_action(facts, &inventory);
                                cases += 1;
                                if let Some(step) = processed(facts, inventory.parse_ok) {
                                    assert_eq!(action, step, "{facts:?}");
                                    continue;
                                }
                                // Left as it is: the permit's answers.
                                let all: Vec<u64> =
                                    inventory.findings.iter().map(|f| f.id).collect();
                                let unasked =
                                    attachment_permit(&upload, &inventory, &[], unstrippable)
                                        .is_ok();
                                let confirmed =
                                    attachment_permit(&upload, &inventory, &all, unstrippable)
                                        .is_ok();
                                assert!(!(video && unasked), "{facts:?}");
                                let expected = match (unasked, confirmed) {
                                    (true, _) => Action::AsIs,
                                    (false, true) => Action::Ask,
                                    (false, false) => Action::Refuse,
                                };
                                assert_eq!(action, expected, "{facts:?}");
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 19 * 2 * 2 * 2 * 2 * 2 * 5);
}

/// AT-9: the design's sentences, one case each.
#[test]
fn at9_the_designs_cases() {
    let clean = Inventory {
        findings: Vec::new(),
        parse_ok: true,
    };
    let found = Inventory {
        findings: vec![Finding {
            id: 1,
            kind: FindingKind::Device,
        }],
        parse_ok: true,
    };
    let facts = |mime| ActionFacts {
        mime: Some(mime),
        animated: false,
        strip: true,
        original_quality: false,
        unstrippable: Unstrippable::Ask,
        decoder: false,
    };
    // A photo is re-encoded, with or without metadata in it.
    assert_eq!(
        attachment_action(facts(MimeKey::Jpeg), &found),
        Action::ReEncode
    );
    assert_eq!(
        attachment_action(facts(MimeKey::Jpeg), &clean),
        Action::ReEncode
    );
    // Original quality strips by allow-list.
    let original = ActionFacts {
        original_quality: true,
        ..facts(MimeKey::Jpeg)
    };
    assert_eq!(attachment_action(original, &found), Action::Strip);
    // A video is cleaned, whether or not it says anything, and one that cannot
    // be read is refused.
    for mime in [MimeKey::Mp4, MimeKey::QuickTime] {
        assert_eq!(attachment_action(facts(mime), &found), Action::Strip);
        assert_eq!(attachment_action(facts(mime), &clean), Action::Strip);
        let unread = Inventory {
            findings: Vec::new(),
            parse_ok: false,
        };
        assert_eq!(attachment_action(facts(mime), &unread), Action::Refuse);
    }
    // A HEIC picture is asked about, or refused under `refuse`, where nothing
    // decodes it, and else written anew.
    let heic = facts(MimeKey::Heic);
    assert_eq!(attachment_action(heic, &found), Action::Ask);
    let refusing = ActionFacts {
        unstrippable: Unstrippable::Refuse,
        ..heic
    };
    assert_eq!(attachment_action(refusing, &found), Action::Refuse);
    let decoded = ActionFacts {
        decoder: true,
        ..heic
    };
    assert_eq!(attachment_action(decoded, &found), Action::ReEncode);
    let moving = ActionFacts {
        animated: true,
        ..decoded
    };
    assert_eq!(attachment_action(moving, &found), Action::Ask);
    // A document is never rewritten.
    assert_eq!(attachment_action(facts(MimeKey::Pdf), &found), Action::Ask);
    assert_eq!(attachment_action(facts(MimeKey::Pdf), &clean), Action::AsIs);
}

/// AT-11, the rule written apart: the JPEG markers that are kept, by name.
fn jpeg_kept(marker: u8) -> bool {
    const SOF: [u8; 13] = [
        0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf,
    ];
    const DHT: u8 = 0xc4;
    const DAC: u8 = 0xcc;
    const SOI: u8 = 0xd8;
    const SOS: u8 = 0xda;
    const DQT: u8 = 0xdb;
    const DNL: u8 = 0xdc;
    const DRI: u8 = 0xdd;
    const DHP: u8 = 0xde;
    const EXP: u8 = 0xdf;
    let restart = (0xd0..=0xd7).contains(&marker);
    SOF.contains(&marker)
        || restart
        || [DHT, DAC, SOI, SOS, DQT, DNL, DRI, DHP, EXP].contains(&marker)
}

/// AT-11: every marker code under several kinds of data.
#[test]
fn at11_jpeg_keeps_the_coding_segments_and_adobes_app14() {
    let datas: [&[u8]; 8] = [
        b"",
        b"Adobe",
        b"Adobe\x00\x64\x00\x00\x00\x00\x01",
        b"adobe",
        b"Adob",
        b"JFIF\x00",
        b"Exif\x00\x00",
        b"http://ns.adobe.com/xap/1.0/\x00",
    ];
    for marker in 0..=u8::MAX {
        for data in datas {
            let expected = if marker == 0xd9 {
                Verdict::End
            } else if jpeg_kept(marker) || (marker == 0xee && data.starts_with(b"Adobe")) {
                Verdict::Keep
            } else {
                Verdict::Drop
            };
            assert_eq!(jpeg_verdict(marker, data), expected, "{marker:#x}");
        }
    }
    // The segments the design names as dropped: APP0 (JFIF), APP1 (Exif,
    // XMP), APP2 (ICC, MPF), APP13 (IPTC), APP15 and comments.
    for marker in [0xe0, 0xe1, 0xe2, 0xed, 0xef, 0xfe] {
        assert_eq!(jpeg_verdict(marker, b"Adobe"), Verdict::Drop);
    }
}

/// AT-12, AT-13, AT-14: PNG chunks, WebP chunks and GIF blocks.
#[test]
fn at12_at13_at14_chunks_and_blocks_are_kept_by_allow_list() {
    let png_kept: [&[u8]; 11] = [
        b"IHDR", b"PLTE", b"IDAT", b"tRNS", b"sRGB", b"gAMA", b"cHRM", b"cICP", b"acTL", b"fcTL",
        b"fdAT",
    ];
    let png_dropped: [&[u8]; 16] = [
        b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"tIME", b"iCCP", b"pHYs", b"bKGD", b"sBIT", b"hIST",
        b"ihdr", b"IHD", b"IHDRx", b"", b"iend", b"IEN",
    ];
    for kind in png_kept {
        assert_eq!(png_verdict(kind), Verdict::Keep);
    }
    for kind in png_dropped {
        assert_eq!(png_verdict(kind), Verdict::Drop);
    }
    assert_eq!(png_verdict(b"IEND"), Verdict::End);

    let webp_kept: [&[u8]; 6] = [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF"];
    let webp_dropped: [&[u8]; 9] = [
        b"EXIF", b"XMP ", b"ICCP", b"VP8", b"vp8x", b"VP8Xx", b"", b"UNKN", b"RIFF",
    ];
    for code in webp_kept {
        assert_eq!(webp_verdict(code), Verdict::Keep);
    }
    for code in webp_dropped {
        assert_eq!(webp_verdict(code), Verdict::Drop);
    }

    let applications: [&[u8]; 6] = [
        b"NETSCAPE2.0",
        b"XMP DataXMP",
        b"ICCRGBG1012",
        b"netscape2.0",
        b"NETSCAPE2.",
        b"",
    ];
    for introducer in 0..=u8::MAX {
        for label in [0x01, 0xf9, 0xfe, 0xff, 0x00, 0x2c] {
            for application in applications {
                let block = GifBlock {
                    introducer,
                    label,
                    application,
                };
                let looped = label == 0xff && application == b"NETSCAPE2.0";
                let expected = match introducer {
                    0x3b => Verdict::End,
                    0x2c => Verdict::Keep,
                    0x21 if label == 0xf9 || looped => Verdict::Keep,
                    _ => Verdict::Drop,
                };
                assert_eq!(gif_verdict(block), expected, "{block:?}");
            }
        }
    }
}

/// Every chunk type of the PNG specification's third edition and of the
/// register of extensions beside it, and some found in the wild without
/// either (Apple's, other tools' and content credentials').
const PNG_TYPES: [&[u8; 4]; 39] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB",
    b"cICP", b"mDCV", b"cLLI", b"mDCv", b"cLLi", b"tEXt", b"zTXt", b"iTXt", b"bKGD", b"hIST",
    b"pHYs", b"sPLT", b"eXIf", b"tIME", b"acTL", b"fcTL", b"fdAT", b"oFFs", b"pCAL", b"sCAL",
    b"gIFg", b"gIFt", b"gIFx", b"sTER", b"dSIG", b"caBX", b"CgBI", b"iDOT", b"vpAg",
];

/// Every chunk of the WebP container's specification (RFC 9649).
const WEBP_CODES: [&[u8; 4]; 11] = [
    b"RIFF", b"WEBP", b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP", b"EXIF",
    b"XMP ",
];

/// "Keep the image, palette, transparency, colour and animation chunks",
/// `iCCP` excepted.
fn png_named(kind: &[u8]) -> bool {
    let image = kind == b"IHDR" || kind == b"IDAT";
    let colour = kind == b"cHRM" || kind == b"gAMA" || kind == b"sRGB" || kind == b"cICP";
    let animation = kind == b"acTL" || kind == b"fcTL" || kind == b"fdAT";
    image || kind == b"PLTE" || kind == b"tRNS" || colour || animation
}

/// "Keep the image, alpha and animation chunks."
fn webp_named(code: &[u8]) -> bool {
    let image = code == b"VP8 " || code == b"VP8L" || code == b"VP8X";
    image || code == b"ALPH" || code == b"ANIM" || code == b"ANMF"
}

fn png_agrees(kind: &[u8]) {
    let wanted = if kind == b"IEND" {
        Verdict::End
    } else if png_named(kind) {
        Verdict::Keep
    } else {
        Verdict::Drop
    };
    assert_eq!(png_verdict(kind), wanted, "{kind:?}");
}

fn webp_agrees(code: &[u8]) {
    let wanted = if webp_named(code) {
        Verdict::Keep
    } else {
        Verdict::Drop
    };
    assert_eq!(webp_verdict(code), wanted, "{code:?}");
}

/// AT-12, AT-13: what the registers name, and every type one byte away
/// from one of them, so a list with one type more or less fails.
#[test]
fn at12_at13_no_other_chunk_is_kept() {
    for (names, agrees) in [
        (&PNG_TYPES[..], png_agrees as fn(&[u8])),
        (&WEBP_CODES[..], webp_agrees as fn(&[u8])),
    ] {
        for name in names {
            for at in 0..4 {
                for byte in 0..=u8::MAX {
                    let mut kind = **name;
                    kind[at] = byte;
                    agrees(&kind);
                }
            }
        }
    }
}

/// Random bytes, the same on every run (Knuth's MMIX generator).
fn random_bytes(seed: &mut u64, len: usize) -> Vec<u8> {
    (0..len)
        .map(|_| {
            *seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            seed.to_be_bytes()[0]
        })
        .collect()
}

/// AT-12, AT-13: any bytes at all, of any length up to eight.
#[test]
fn at12_at13_random_chunks_are_dropped() {
    let mut seed = 12;
    for n in 0..100_000 {
        let kind = random_bytes(&mut seed, n % 9);
        png_agrees(&kind);
        webp_agrees(&kind);
    }
}

fn gif_agrees(introducer: u8, label: u8, application: &[u8]) {
    let loops = label == 0xff && application == b"NETSCAPE2.0";
    let wanted = match (introducer, label) {
        (0x3b, _) => Verdict::End,
        (0x2c, _) | (0x21, 0xf9) => Verdict::Keep,
        (0x21, _) if loops => Verdict::Keep,
        _ => Verdict::Drop,
    };
    let block = GifBlock {
        introducer,
        label,
        application,
    };
    assert_eq!(gif_verdict(block), wanted, "{block:?}");
}

/// AT-14: "keeps the loop extension and drops comment and other application
/// extensions"; the image and its graphic control stay. Every introducer
/// and label, and every application name one byte away from the loop's.
#[test]
fn at14_no_other_block_is_kept() {
    let mut seed = 14;
    let mut names = vec![b"NETSCAPE2.0".to_vec(), b"ANIMEXTS1.0".to_vec()];
    names.extend((0..14).map(|len| random_bytes(&mut seed, len)));
    for name in &names {
        for introducer in 0..=u8::MAX {
            for label in 0..=u8::MAX {
                gif_agrees(introducer, label, name);
            }
        }
    }
    for at in 0..11 {
        for byte in 0..=u8::MAX {
            let mut name = *b"NETSCAPE2.0";
            name[at] = byte;
            for label in [0x01, 0xf9, 0xfe, 0xff] {
                gif_agrees(0x21, label, &name);
            }
        }
    }
}

/// AT-13: the flags of `VP8X`, for every byte.
#[test]
fn at13_webp_flags_keep_alpha_and_animation_alone() {
    const ICC: u8 = 0b0010_0000;
    const ALPHA: u8 = 0b0001_0000;
    const EXIF: u8 = 0b0000_1000;
    const XMP: u8 = 0b0000_0100;
    const ANIMATION: u8 = 0b0000_0010;
    for flags in 0..=u8::MAX {
        for block in [false, true] {
            let kept = webp_flags(flags, block);
            assert_eq!(kept & ALPHA, flags & ALPHA);
            assert_eq!(kept & ANIMATION, flags & ANIMATION);
            assert_eq!(kept & ICC, 0);
            assert_eq!(kept & XMP, 0);
            assert_eq!(kept & EXIF != 0, block);
            assert_eq!(kept & !(ALPHA | ANIMATION | EXIF), 0);
        }
    }
}

/// AT-15: every list of up to five verdicts, against a walk that stops at
/// the first end.
#[test]
fn at15_nothing_after_the_end_is_written() {
    let all = [Verdict::Keep, Verdict::Drop, Verdict::End];
    let mut lists: Vec<Vec<Verdict>> = vec![Vec::new()];
    let mut from = 0;
    for _ in 0..5 {
        let until = lists.len();
        for i in from..until {
            for verdict in all {
                let mut longer = lists[i].clone();
                longer.push(verdict);
                lists.push(longer);
            }
        }
        from = until;
    }
    assert_eq!(lists.len(), 1 + 3 + 9 + 27 + 81 + 243);
    for list in &lists {
        let mut expected = Vec::new();
        for (place, verdict) in list.iter().enumerate() {
            match verdict {
                Verdict::Keep => expected.push(place),
                Verdict::Drop => {}
                Verdict::End => {
                    expected.push(place);
                    break;
                }
            }
        }
        assert_eq!(kept_places(list), expected, "{list:?}");
    }
}

/// The `image` crate's name for the core's transform.
fn image_orientation(transform: Transform) -> Orientation {
    match transform {
        Transform::Upright => Orientation::NoTransforms,
        Transform::FlipHorizontal => Orientation::FlipHorizontal,
        Transform::Rotate180 => Orientation::Rotate180,
        Transform::FlipVertical => Orientation::FlipVertical,
        Transform::Rotate90FlipH => Orientation::Rotate90FlipH,
        Transform::Rotate90 => Orientation::Rotate90,
        Transform::Rotate270FlipH => Orientation::Rotate270FlipH,
        Transform::Rotate270 => Orientation::Rotate270,
    }
}

/// AT-16: the transform of every tag value is the one the `image` crate
/// reads from the same value, and a value outside 1 to 8 is no transform.
#[test]
fn at16_a_tag_names_the_transform_image_reads() {
    for tag in (0..=300_u16).chain([u16::MAX]) {
        let transform = orientation_transform(tag);
        let read = u8::try_from(tag).ok().and_then(Orientation::from_exif);
        match read {
            Some(orientation) => {
                assert_eq!(image_orientation(transform), orientation, "{tag}");
                assert_eq!(u16::from(orientation.to_exif()), tag);
            }
            None => assert_eq!(transform, Transform::Upright, "{tag}"),
        }
    }
}

/// AT-17: each of the eight blocks is read by the `image` crate's EXIF
/// reader as its orientation, is recognised as kyubi's own, and is no
/// longer recognised once a byte of it changes.
#[test]
fn at17_the_eight_blocks_hold_the_orientation_alone() {
    let transforms = [
        Transform::Upright,
        Transform::FlipHorizontal,
        Transform::Rotate180,
        Transform::FlipVertical,
        Transform::Rotate90FlipH,
        Transform::Rotate90,
        Transform::Rotate270FlipH,
        Transform::Rotate270,
    ];
    let mut blocks: Vec<Vec<u8>> = Vec::new();
    for transform in transforms {
        let block = orientation_exif(transform);
        assert_eq!(block.len(), 26);
        assert_eq!(
            Orientation::from_exif_chunk(&block),
            Some(image_orientation(transform))
        );
        assert_eq!(orientation_of_block(&block), Some(transform));
        // Any other byte at any place, one byte less and one byte more.
        for place in 0..block.len() {
            for flip in [0x01_u8, 0x80] {
                let mut other = block.clone();
                other[place] ^= flip;
                let still_one = place == 19 && (1..=8).contains(&other[19]);
                assert_eq!(orientation_of_block(&other).is_some(), still_one);
            }
        }
        assert_eq!(orientation_of_block(&block[..25]), None);
        let mut longer = block.clone();
        longer.push(0);
        assert_eq!(orientation_of_block(&longer), None);
        blocks.push(block);
    }
    // The eight blocks differ in one byte alone.
    for a in &blocks {
        for b in &blocks {
            let differing = a.iter().zip(b).filter(|(x, y)| x != y).count();
            assert!(differing <= 1);
            assert!(differing == 0 || a[19] != b[19]);
        }
    }
    assert_eq!(orientation_of_block(&[]), None);

    // Which block a stripped image gets: none when it is upright.
    for tag in (0..=20_u16).chain([u16::MAX]) {
        let block = orientation_block(tag);
        if (2..=8).contains(&tag) {
            let block = block.expect("a turned image gets a block");
            assert_eq!(block, orientation_exif(orientation_transform(tag)));
            assert_eq!(u16::from(block[19]), tag);
        } else {
            assert_eq!(block, None, "{tag}");
        }
    }
}
