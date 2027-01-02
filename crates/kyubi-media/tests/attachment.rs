// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::attachment` (component 17 of verification.md, AT-1
//! to AT-8 and AT-42 to AT-46), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant: every sniffed
//! type gives a name of the reviewed set, an original name seeded with a
//! date, a language and a counter reaches `body` and `filename` only when
//! kept, and no permit is issued for an item that is not clean without the
//! user's confirmation. The corpus of files with known metadata that
//! section asks for, through the real parsers, is `corpus.rs`.

use kyubi_core::attachment::{
    Finding, FindingKind, Inventory, MimeKey, NameMode, NameSources, Naming, NotClean, Sniffed,
    Stem, Unstrippable, Upload, UploadDest, attachment_permit, body_and_filename, naming,
    neutral_name, outbound_name,
};
use kyubi_core::key_pool::AcctId;

/// The stems, as privacy-and-security.md lists them.
const STEMS: [(Stem, &str); 5] = [
    (Stem::Image, "image"),
    (Stem::Video, "video"),
    (Stem::Audio, "audio"),
    (Stem::VoiceMessage, "voice-message"),
    (Stem::File, "file"),
];

/// The allow-list of sniffed types and their extensions, as
/// privacy-and-security.md lists them.
const EXTENSIONS: [(MimeKey, &str); 17] = [
    (MimeKey::Jpeg, "jpg"),
    (MimeKey::Png, "png"),
    (MimeKey::Gif, "gif"),
    (MimeKey::Webp, "webp"),
    (MimeKey::Heic, "heic"),
    (MimeKey::Avif, "avif"),
    (MimeKey::Mp4, "mp4"),
    (MimeKey::Webm, "webm"),
    (MimeKey::QuickTime, "mov"),
    (MimeKey::Ogg, "ogg"),
    (MimeKey::Mp3, "mp3"),
    (MimeKey::M4a, "m4a"),
    (MimeKey::Flac, "flac"),
    (MimeKey::Wav, "wav"),
    (MimeKey::Pdf, "pdf"),
    (MimeKey::Zip, "zip"),
    (MimeKey::Text, "txt"),
];

/// Original names of the kinds privacy-and-security.md warns about: a local
/// time, the UI's language, a counter, the application a file came from.
const ORIGINALS: [&str; 5] = [
    "IMG_20261128_143012.jpg",
    "Bildschirmfoto 2026-11-28 um 14.30.12.png",
    "DSC_0412.JPG",
    "WhatsApp Image 2026-11-28 at 14.30.12.jpeg",
    "",
];

fn finding(id: u64, kind: FindingKind) -> Finding {
    Finding { id, kind }
}

fn upload<'a>(caption: Option<&'a str>, naming: Naming<'a>) -> Upload<'a> {
    Upload {
        acct: AcctId::new(7),
        dest: UploadDest::Room(3),
        item: 11,
        sniffed: Sniffed {
            stem: Stem::Image,
            mime: Some(MimeKey::Jpeg),
        },
        caption,
        naming,
    }
}

/// AT-1, AT-3: every sniffed type gives its stem, a full stop and its
/// extension, in `a` to `z`, `0` to `9`, `.` and `-`; a type that is not on
/// the allow-list gives `file.bin` whatever its stem.
#[test]
fn every_sniffed_type_gives_a_name_of_the_set() {
    for (stem, stem_text) in STEMS {
        for (mime, extension) in EXTENSIONS {
            let name = neutral_name(Sniffed {
                stem,
                mime: Some(mime),
            });
            assert_eq!(name, format!("{stem_text}.{extension}"));
            assert!(
                name.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || b == b'.'
                    || b == b'-')
            );
        }
        assert_eq!(neutral_name(Sniffed { stem, mime: None }), "file.bin");
    }
    // The names the design gives as examples.
    for (stem, mime, name) in [
        (Stem::Image, MimeKey::Jpeg, "image.jpg"),
        (Stem::Image, MimeKey::Png, "image.png"),
        (Stem::Video, MimeKey::Mp4, "video.mp4"),
        (Stem::Audio, MimeKey::Ogg, "audio.ogg"),
        (Stem::VoiceMessage, MimeKey::Ogg, "voice-message.ogg"),
        (Stem::File, MimeKey::Pdf, "file.pdf"),
    ] {
        assert_eq!(
            neutral_name(Sniffed {
                stem,
                mime: Some(mime)
            }),
            name
        );
    }
}

/// The bytes a file is named by in these tests, and the digits they are
/// written in.
const DRAWN: [u8; 8] = [0x00, 0x0f, 0x10, 0x9a, 0xbc, 0xde, 0xf7, 0xff];
const DRAWN_DIGITS: &str = "000f109abcdef7ff";

/// A hash whose first eight bytes are 1 to 8.
fn hash() -> [u8; 32] {
    std::array::from_fn(|i| u8::try_from(i + 1).expect("short"))
}

/// AT-2, AT-45: unless the name is kept, no original name changes the
/// outbound name, `body` or `filename`, with or without a caption.
#[test]
fn an_original_name_never_leaks_unless_kept() {
    let sniffed = Sniffed {
        stem: Stem::Image,
        mime: Some(MimeKey::Jpeg),
    };
    for original in ORIGINALS {
        let sources = NameSources {
            drawn: Some(DRAWN),
            hash: Some(hash()),
            original,
        };
        for (mode, name) in [
            (NameMode::Neutral, "image.jpg".to_owned()),
            (NameMode::Random, format!("{DRAWN_DIGITS}.jpg")),
            (NameMode::Hash, "0102030405060708.jpg".to_owned()),
        ] {
            let way = naming(mode, sources).expect("the bytes are there");
            assert_eq!(outbound_name(way, sniffed), name);
            assert_eq!(body_and_filename(None, way, sniffed), (name.clone(), None));
            assert_eq!(
                body_and_filename(Some("Look"), way, sniffed),
                ("Look".to_owned(), Some(name))
            );
        }
    }
}

/// AT-45, AT-46: a way of naming whose bytes are missing gives no name, and
/// no other way stands in for it. The other ways do not need them.
#[test]
fn a_name_without_its_bytes_is_none() {
    let sources = NameSources {
        drawn: None,
        hash: None,
        original: "lake.jpg",
    };
    assert!(naming(NameMode::Random, sources).is_none());
    assert!(naming(NameMode::Hash, sources).is_none());
    let sniffed = Sniffed {
        stem: Stem::File,
        mime: None,
    };
    let named = |mode, sources| naming(mode, sources).map(|way| outbound_name(way, sniffed));
    assert_eq!(
        named(NameMode::Neutral, sources).as_deref(),
        Some("file.bin")
    );
    assert_eq!(
        named(NameMode::Original, sources).as_deref(),
        Some("lake.jpg")
    );
    // Neither stands in for the other, and a type that is not on the
    // allow-list is `bin` here too.
    let hash_alone = NameSources {
        hash: Some(hash()),
        ..sources
    };
    assert!(naming(NameMode::Random, hash_alone).is_none());
    assert_eq!(
        named(NameMode::Hash, hash_alone).as_deref(),
        Some("0102030405060708.bin")
    );
}

/// AT-4: with a caption `body` is the caption and `filename` the name;
/// without one, or with an empty one, `body` is the name and `filename` is
/// absent. A kept name is the original, unless that is empty.
#[test]
fn body_and_filename_follow_the_caption_and_the_kept_name() {
    let sniffed = Sniffed {
        stem: Stem::File,
        mime: Some(MimeKey::Pdf),
    };
    assert_eq!(
        body_and_filename(
            Some("The minutes"),
            Naming::Original("minutes.pdf"),
            sniffed
        ),
        ("The minutes".to_owned(), Some("minutes.pdf".to_owned()))
    );
    assert_eq!(
        body_and_filename(None, Naming::Original("minutes.pdf"), sniffed),
        ("minutes.pdf".to_owned(), None)
    );
    assert_eq!(
        body_and_filename(Some(""), Naming::Original("minutes.pdf"), sniffed),
        ("minutes.pdf".to_owned(), None)
    );
    assert_eq!(
        body_and_filename(Some(""), Naming::Neutral, sniffed),
        ("file.pdf".to_owned(), None)
    );
    // An empty name cannot be kept: `body` is never empty.
    assert_eq!(
        body_and_filename(None, Naming::Original(""), sniffed),
        ("file.pdf".to_owned(), None)
    );
}

/// AT-6: a clean inventory gets a permit under either policy, and a failed
/// re-parse gets none, even with every finding confirmed.
#[test]
fn clean_items_pass_and_unparsed_ones_never_do() {
    let clean = Inventory {
        findings: Vec::new(),
        parse_ok: true,
    };
    let unparsed = Inventory {
        findings: Vec::new(),
        parse_ok: false,
    };
    let unparsed_with_findings = Inventory {
        findings: vec![finding(1, FindingKind::Location)],
        parse_ok: false,
    };
    let request = upload(None, Naming::Neutral);
    for policy in [Unstrippable::Ask, Unstrippable::Refuse] {
        let permit = attachment_permit(&request, &clean, &[], policy)
            .expect("a clean item is permitted under either policy");
        assert_eq!(permit.item(), 11);
        assert_eq!(
            attachment_permit(&request, &unparsed, &[], policy).err(),
            Some(NotClean::ParseFailed)
        );
        assert_eq!(
            attachment_permit(&request, &unparsed_with_findings, &[1], policy).err(),
            Some(NotClean::ParseFailed)
        );
    }
}

/// AT-6: an inventory with findings gets a permit only under `Ask`, and
/// only when every finding is confirmed; an `Unknown` finding counts like
/// any other, and the refusal names the first finding not confirmed.
#[test]
fn findings_need_every_confirmation() {
    let found = Inventory {
        findings: vec![
            finding(4, FindingKind::Location),
            finding(9, FindingKind::Unknown),
            finding(2, FindingKind::Device),
        ],
        parse_ok: true,
    };
    let request = upload(None, Naming::Neutral);
    for confirmed in [&[][..], &[4], &[4, 9], &[4, 9, 2], &[2, 9, 4, 7]] {
        assert_eq!(
            attachment_permit(&request, &found, confirmed, Unstrippable::Refuse).err(),
            Some(NotClean::Refused)
        );
    }
    let ask = |confirmed: &[u64]| {
        attachment_permit(&request, &found, confirmed, Unstrippable::Ask).map(|_permit| ())
    };
    assert_eq!(ask(&[]), Err(NotClean::Unconfirmed { finding: 4 }));
    assert_eq!(ask(&[4]), Err(NotClean::Unconfirmed { finding: 9 }));
    assert_eq!(ask(&[4, 2]), Err(NotClean::Unconfirmed { finding: 9 }));
    assert_eq!(ask(&[9, 2]), Err(NotClean::Unconfirmed { finding: 4 }));
    assert_eq!(ask(&[4, 9]), Err(NotClean::Unconfirmed { finding: 2 }));
    assert_eq!(ask(&[4, 9, 2]), Ok(()));
    assert_eq!(ask(&[2, 9, 4, 7]), Ok(()));
}

/// AT-30: a video gets a permit only under `Ask`, and only once everything its
/// inventory lists is confirmed. One whose inventory lists nothing gets none,
/// whatever was confirmed, and it is a video by its stem or by its type.
#[test]
fn a_video_is_never_permitted_without_a_confirmation() {
    let nothing = Inventory {
        findings: Vec::new(),
        parse_ok: true,
    };
    let listed = Inventory {
        findings: vec![finding(7, FindingKind::Pictures)],
        parse_ok: true,
    };
    for (stem, mime) in [
        (Stem::Video, Some(MimeKey::Mp4)),
        (Stem::Video, Some(MimeKey::Webm)),
        (Stem::Video, Some(MimeKey::QuickTime)),
        (Stem::Video, None),
        (Stem::File, Some(MimeKey::Mp4)),
        (Stem::File, Some(MimeKey::Webm)),
        (Stem::File, Some(MimeKey::QuickTime)),
    ] {
        let request = Upload {
            sniffed: Sniffed { stem, mime },
            ..upload(None, Naming::Neutral)
        };
        let ask = |inventory: &Inventory, confirmed: &[u64], policy| {
            attachment_permit(&request, inventory, confirmed, policy).map(|_permit| ())
        };
        for policy in [Unstrippable::Ask, Unstrippable::Refuse] {
            for confirmed in [&[][..], &[7]] {
                assert_eq!(ask(&nothing, confirmed, policy), Err(NotClean::ParseFailed));
            }
        }
        assert_eq!(
            ask(&listed, &[7], Unstrippable::Refuse),
            Err(NotClean::Refused)
        );
        assert_eq!(
            ask(&listed, &[], Unstrippable::Ask),
            Err(NotClean::Unconfirmed { finding: 7 })
        );
        assert_eq!(ask(&listed, &[7], Unstrippable::Ask), Ok(()));
    }
    // A sound in the same container is no video.
    let sound = Upload {
        sniffed: Sniffed {
            stem: Stem::Audio,
            mime: Some(MimeKey::M4a),
        },
        ..upload(None, Naming::Neutral)
    };
    let answer = attachment_permit(&sound, &nothing, &[], Unstrippable::Refuse);
    assert_eq!(answer.map(|_permit| ()), Ok(()));
}

/// AT-7: a permit names the account, the destination and the item it was
/// asked for, and the name, `body` and `filename` the rules give.
#[test]
fn a_permit_names_what_the_rules_gave() {
    let clean = Inventory {
        findings: Vec::new(),
        parse_ok: true,
    };
    let request = upload(Some("At the lake"), Naming::Neutral);
    let permit = attachment_permit(&request, &clean, &[], Unstrippable::Refuse)
        .expect("a clean item is permitted");
    assert_eq!(permit.acct(), AcctId::new(7));
    assert_eq!(permit.dest(), UploadDest::Room(3));
    assert_eq!(permit.item(), 11);
    assert_eq!(permit.name(), "image.jpg");
    assert_eq!(permit.body(), "At the lake");
    assert_eq!(permit.filename(), Some("image.jpg"));

    let kept = upload(None, Naming::Original("lake.jpg"));
    let permit = attachment_permit(&kept, &clean, &[], Unstrippable::Ask)
        .expect("a clean item is permitted");
    assert_eq!(permit.name(), "lake.jpg");
    assert_eq!(permit.body(), "lake.jpg");
    assert_eq!(permit.filename(), None);
}
