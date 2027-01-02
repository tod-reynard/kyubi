// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::egress`'s `preview_fetch`, `preview_limit` and
//! `preview_over` (component 82 of verification.md, PI-1 to PI-6, PI-8 and
//! PI-9), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! The account's actor is what fetches a preview, so this crate is their
//! caller. The expected values come from plans/media.md, section 1, and the
//! sentences of the properties, with the sizes as numbers of their own.
//! Whoever wrote them had read the specification functions. The independent
//! check (D77) is `by_the_plan` and the test that calls it, written on
//! 2026-12-23 by neither Verus role from plans/media.md, section 1, alone;
//! the same hand then read every expected value here against the plan and
//! the prose of section 82, as the rule is since its second freeze.

use std::iter::successors;

use kyubi_core::egress::{
    PreviewFetch, PreviewFile, PreviewImage, PreviewOver, SenderThumbnail, preview_fetch,
    preview_limit, preview_over,
};
use kyubi_core::media_limits::MediaLimits;

/// 8 MiB, the most without a click (Q355).
const AUTO: u64 = 8_388_608;
/// 64 MiB, the most on a click (Q355).
const CLICK: u64 = 67_108_864;

/// Every length a body is tried with: none, one byte, each limit and one
/// byte either side of it, and the largest number.
const LENGTHS: [u64; 9] = [
    0,
    1,
    AUTO - 1,
    AUTO,
    AUTO + 1,
    CLICK - 1,
    CLICK,
    CLICK + 1,
    u64::MAX,
];

const WHOLE: PreviewFetch = PreviewFetch::Fetch(PreviewFile::Image);
const DRAWN: PreviewFetch = PreviewFetch::Fetch(PreviewFile::Drawing);
const SENT: PreviewFetch = PreviewFetch::Fetch(PreviewFile::SenderThumbnail);
const SERVED: PreviewFetch = PreviewFetch::Fetch(PreviewFile::ServerThumbnail);

/// Every size an event is tried with: undeclared, and each length.
fn sizes() -> Vec<Option<u64>> {
    std::iter::once(None)
        .chain(LENGTHS.into_iter().map(Some))
        .collect()
}

/// The kind of thumbnail after `kind`. A match with no wildcard, so that a
/// kind added to the core fails to build here until the list takes it.
fn next_kind(kind: SenderThumbnail) -> Option<SenderThumbnail> {
    match kind {
        SenderThumbnail::Absent => Some(SenderThumbnail::Plain),
        SenderThumbnail::Plain => Some(SenderThumbnail::Encrypted { size: None }),
        SenderThumbnail::Encrypted { size: _ } => None,
    }
}

/// Every thumbnail: each kind, and the encrypted one with each size.
fn thumbnails() -> Vec<SenderThumbnail> {
    successors(Some(SenderThumbnail::Absent), |kind| next_kind(*kind))
        .flat_map(|kind| match kind {
            SenderThumbnail::Absent | SenderThumbnail::Plain => vec![kind],
            SenderThumbnail::Encrypted { size: _ } => sizes()
                .into_iter()
                .map(|size| SenderThumbnail::Encrypted { size })
                .collect(),
        })
        .collect()
}

/// Every image that is no drawing, which `drawing_rules` tests: pending or
/// not, encrypted or not, with each thumbnail and each size, clicked or not.
fn images() -> Vec<PreviewImage> {
    let mut images = Vec::new();
    for pending in [false, true] {
        for encrypted in [false, true] {
            for thumbnail in thumbnails() {
                for size in sizes() {
                    for clicked in [false, true] {
                        images.push(PreviewImage {
                            pending,
                            encrypted,
                            thumbnail,
                            size,
                            drawing: false,
                            clicked,
                        });
                    }
                }
            }
        }
    }
    assert_eq!(images.len(), 2 * 2 * (2 + 10) * 10 * 2);
    images
}

/// The answer after `answer`. A match with no wildcard, as [`next_kind`].
fn next_answer(answer: PreviewFetch) -> Option<PreviewFetch> {
    match answer {
        PreviewFetch::Fetch(PreviewFile::ServerThumbnail) => Some(SENT),
        PreviewFetch::Fetch(PreviewFile::SenderThumbnail) => Some(WHOLE),
        PreviewFetch::Fetch(PreviewFile::Image) => Some(DRAWN),
        PreviewFetch::Fetch(PreviewFile::Drawing) => Some(PreviewFetch::Stored),
        PreviewFetch::Stored => Some(PreviewFetch::NeedsClick),
        PreviewFetch::NeedsClick => Some(PreviewFetch::TooLarge),
        PreviewFetch::TooLarge => None,
    }
}

fn answers() -> Vec<PreviewFetch> {
    successors(Some(SERVED), |answer| next_answer(*answer)).collect()
}

/// Whether a size that may be undeclared is declared above `limit`.
fn declared_above(size: Option<u64>, limit: u64) -> bool {
    size.is_some_and(|bytes| bytes > limit)
}

/// The one answer whose sentence in section 82 fits `image`. Each sentence
/// is asked by itself, so that two that fit, or none, fail here.
fn by_the_sentences(image: &PreviewImage) -> PreviewFetch {
    // "An upload still being sent. The answer is `Stored`".
    let stored = image.pending;
    // "An image that is not encrypted. Its preview is always the
    // homeserver's thumbnail of it".
    let served = !image.pending && !image.encrypted;
    let encrypted = !image.pending && image.encrypted;
    // "The sender's thumbnail. It is fetched only when the image is
    // encrypted and the thumbnail is encrypted too: clicked or not when the
    // thumbnail's declared size is absent or at most the auto limit; and on
    // a click also when that is above the auto limit and at most the click
    // limit, unless the image's own declared size is known and at most the
    // auto limit".
    let (at_once, on_a_click) = match image.thumbnail {
        SenderThumbnail::Absent | SenderThumbnail::Plain => (false, false),
        SenderThumbnail::Encrypted { size } => (
            !declared_above(size, AUTO),
            declared_above(size, AUTO) && !declared_above(size, CLICK),
        ),
    };
    let small = image.size.is_some_and(|bytes| bytes <= AUTO);
    let on_a_click = on_a_click && !small;
    let sent = encrypted && (at_once || image.clicked && on_a_click);
    // "The encrypted image itself, where PI-2 gives no thumbnail. It is
    // fetched, clicked or not, when its declared size is at most the auto
    // limit. Where there is also no encrypted thumbnail that PI-2 would give
    // on a click, it is fetched, clicked or not, when its declared size is
    // absent, and on a click when that is at most the click limit."
    let left = encrypted && !at_once && !on_a_click;
    let large = declared_above(image.size, AUTO) && !declared_above(image.size, CLICK);
    let whole = left && (small || image.size.is_none() || image.clicked && large);
    // "`NeedsClick` exactly when they would name one on a click", "Otherwise
    // it is `TooLarge`, clicked or not".
    let waits = !image.clicked && (encrypted && !at_once && on_a_click || left && large);
    let too_large = left && declared_above(image.size, CLICK);
    let fitting: Vec<PreviewFetch> = [
        (stored, PreviewFetch::Stored),
        (served, SERVED),
        (sent, SENT),
        (whole, WHOLE),
        (waits, PreviewFetch::NeedsClick),
        (too_large, PreviewFetch::TooLarge),
    ]
    .into_iter()
    .filter_map(|(fits, answer)| fits.then_some(answer))
    .collect();
    assert_eq!(fitting.len(), 1, "{image:?}: {fitting:?}");
    fitting[0]
}

/// PI-1 to PI-4 and PI-8, for every image.
#[test]
fn pi1_to_pi4_and_pi8_every_image_is_answered_by_its_sentence() {
    let mut seen = Vec::new();
    for image in images() {
        let answer = preview_fetch(&image, &MediaLimits::defaults());
        assert_eq!(answer, by_the_sentences(&image), "{image:?}");
        if !seen.contains(&answer) {
            seen.push(answer);
        }
    }
    for answer in answers() {
        assert_eq!(seen.contains(&answer), answer != DRAWN, "{answer:?}");
    }
}

/// The plan's rule as a list of what is tried in turn: "for an unencrypted
/// image, the server thumbnail"; "for an encrypted image, the sender's
/// `thumbnail_file` when there is one, else the file itself, each without a
/// click up to 8 MiB and on one up to 64 MiB. The thumbnail comes first, on
/// a click too, except that an image known to be within 8 MiB is fetched in
/// place of a thumbnail that is not." A size nobody declared is tried, and
/// the limit on the body then holds.
fn by_the_plan(image: &PreviewImage) -> PreviewFetch {
    if image.pending {
        return PreviewFetch::Stored;
    }
    if !image.encrypted {
        return SERVED;
    }
    let small = |size: Option<u64>| size.is_none_or(|bytes| bytes <= 8 << 20);
    let allowed = |size: Option<u64>| size.is_none_or(|bytes| bytes <= 64 << 20);
    let on_a_click = |file| {
        if image.clicked {
            file
        } else {
            PreviewFetch::NeedsClick
        }
    };
    if let SenderThumbnail::Encrypted { size } = image.thumbnail {
        if small(size) {
            return SENT;
        }
        let instead = image.size.is_some() && small(image.size);
        if allowed(size) && !instead {
            return on_a_click(SENT);
        }
    }
    if small(image.size) {
        WHOLE
    } else if allowed(image.size) {
        on_a_click(WHOLE)
    } else {
        PreviewFetch::TooLarge
    }
}

/// Every image, by the plan.
#[test]
fn every_image_is_answered_by_the_plan() {
    for image in images() {
        assert_eq!(
            preview_fetch(&image, &MediaLimits::defaults()),
            by_the_plan(&image),
            "{image:?}"
        );
    }
}

/// PI-1 to PI-4 and PI-8: the design's cases, one each.
#[test]
fn pi1_to_pi4_and_pi8_the_designs_cases() {
    let photo = PreviewImage {
        pending: false,
        encrypted: true,
        thumbnail: SenderThumbnail::Absent,
        size: Some(3_000_000),
        drawing: false,
        clicked: false,
    };
    // "for an encrypted image, the sender's `thumbnail_file` when there is
    // one, else the file itself up to a size limit (Q355), else a click".
    let thumbnail = SenderThumbnail::Encrypted { size: Some(40_000) };
    assert_eq!(
        preview_fetch(
            &PreviewImage { thumbnail, ..photo },
            &MediaLimits::defaults()
        ),
        SENT
    );
    assert_eq!(preview_fetch(&photo, &MediaLimits::defaults()), WHOLE);
    let large = PreviewImage {
        size: Some(20_000_000),
        ..photo
    };
    assert_eq!(
        preview_fetch(&large, &MediaLimits::defaults()),
        PreviewFetch::NeedsClick
    );
    let clicked = PreviewImage {
        clicked: true,
        ..large
    };
    assert_eq!(preview_fetch(&clicked, &MediaLimits::defaults()), WHOLE);
    // "An image declared above the click limit still shows the sender's
    // thumbnail, since only the image itself is too large."
    let huge = PreviewImage {
        size: Some(200_000_000),
        ..clicked
    };
    assert_eq!(
        preview_fetch(&huge, &MediaLimits::defaults()),
        PreviewFetch::TooLarge
    );
    assert_eq!(
        preview_fetch(
            &PreviewImage { thumbnail, ..huge },
            &MediaLimits::defaults()
        ),
        SENT
    );
    // "The thumbnail comes first, on a click too": one of 9 MiB waits for
    // the click, and is then fetched in place of the larger image.
    let thumbnail = SenderThumbnail::Encrypted {
        size: Some(9_437_184),
    };
    for (size, unasked, asked) in [
        (Some(60_000_000), PreviewFetch::NeedsClick, SENT),
        (Some(200_000_000), PreviewFetch::NeedsClick, SENT),
        (None, PreviewFetch::NeedsClick, SENT),
        (Some(200_000), WHOLE, WHOLE),
    ] {
        for (clicked, expected) in [(false, unasked), (true, asked)] {
            let image = PreviewImage {
                thumbnail,
                size,
                clicked,
                ..photo
            };
            assert_eq!(
                preview_fetch(&image, &MediaLimits::defaults()),
                expected,
                "{image:?}"
            );
        }
    }
    // "for an unencrypted image, the server thumbnail"; the full file is
    // "for the media viewer".
    let plain = PreviewImage {
        encrypted: false,
        ..huge
    };
    assert_eq!(preview_fetch(&plain, &MediaLimits::defaults()), SERVED);
    // An upload still being sent comes from the account's own store.
    let pending = PreviewImage {
        pending: true,
        ..huge
    };
    assert_eq!(
        preview_fetch(&pending, &MediaLimits::defaults()),
        PreviewFetch::Stored
    );
}

/// PI-5: a click only adds, and a clicked preview never waits for a click.
#[test]
fn pi5_a_click_takes_nothing_away() {
    for image in images() {
        let before = preview_fetch(
            &PreviewImage {
                clicked: false,
                ..image
            },
            &MediaLimits::defaults(),
        );
        let after = preview_fetch(
            &PreviewImage {
                clicked: true,
                ..image
            },
            &MediaLimits::defaults(),
        );
        let expected = match before {
            PreviewFetch::Fetch(_) | PreviewFetch::Stored | PreviewFetch::TooLarge => before,
            // "as the sender's thumbnail where that is encrypted and declared
            // at most the click limit, and else as the image itself".
            PreviewFetch::NeedsClick => match image.thumbnail {
                SenderThumbnail::Encrypted { size } if !declared_above(size, CLICK) => SENT,
                _ => WHOLE,
            },
        };
        assert_eq!(after, expected, "{image:?}");
    }
}

/// PI-6: the limit of each answer's body.
#[test]
fn pi6_each_answer_has_its_limit() {
    for answer in answers() {
        // Without a click, and with one.
        let limits = match answer {
            PreviewFetch::Fetch(PreviewFile::ServerThumbnail) => (AUTO, AUTO),
            PreviewFetch::Fetch(PreviewFile::SenderThumbnail | PreviewFile::Image) => (AUTO, CLICK),
            // 1 MiB (D931).
            PreviewFetch::Fetch(PreviewFile::Drawing) => (1_048_576, 1_048_576),
            PreviewFetch::Stored => (CLICK, CLICK),
            PreviewFetch::NeedsClick | PreviewFetch::TooLarge => (0, 0),
        };
        let given = (
            preview_limit(answer, false, &MediaLimits::defaults()),
            preview_limit(answer, true, &MediaLimits::defaults()),
        );
        assert_eq!(given, limits, "{answer:?}");
    }
}

/// PI-6: "a file chosen by a true declared size is never refused after its
/// fetch".
#[test]
fn pi6_a_true_declared_size_is_within_the_limit() {
    for image in images() {
        let answer = preview_fetch(&image, &MediaLimits::defaults());
        let declared = match (answer, image.thumbnail) {
            (PreviewFetch::Fetch(PreviewFile::Image), _) => image.size,
            (
                PreviewFetch::Fetch(PreviewFile::SenderThumbnail),
                SenderThumbnail::Encrypted { size },
            ) => size,
            _ => None,
        };
        let limit = preview_limit(answer, image.clicked, &MediaLimits::defaults());
        assert!(!declared_above(declared, limit), "{image:?}: {limit}");
    }
}

/// PI-9: what a body over its limit leaves, for every image, answer and
/// length: a wait only where the click then accepts the same body, and never
/// after a click.
#[test]
fn pi9_a_refused_body_waits_only_for_a_click_that_accepts_it() {
    let (mut waits, mut refusals) = (0, 0);
    for image in images() {
        let answer = preview_fetch(&image, &MediaLimits::defaults());
        let limit = preview_limit(answer, image.clicked, &MediaLimits::defaults());
        for body in LENGTHS.into_iter().filter(|body| *body > limit) {
            let over = preview_over(answer, image.clicked, body, &MediaLimits::defaults());
            // "It waits for a click exactly when it was not clicked, the
            // body is the sender's thumbnail or the encrypted image itself,
            // and the body is at most the click limit".
            let expected = if !image.clicked && [SENT, WHOLE].contains(&answer) && body <= CLICK {
                PreviewOver::NeedsClick
            } else {
                PreviewOver::TooLarge
            };
            assert_eq!(over, expected, "{image:?}, a body of {body}");
            match over {
                PreviewOver::NeedsClick => {
                    waits += 1;
                    assert!(!image.clicked, "{image:?}, a body of {body}");
                    let clicked = preview_fetch(
                        &PreviewImage {
                            clicked: true,
                            ..image
                        },
                        &MediaLimits::defaults(),
                    );
                    assert_eq!(clicked, answer, "the click fetches the same file");
                    assert!(
                        body <= preview_limit(clicked, true, &MediaLimits::defaults()),
                        "{image:?}: {body}"
                    );
                }
                PreviewOver::TooLarge => refusals += 1,
            }
            // The length the shell measured is the image's size from then
            // on, and is answered the same, with no fetch, but for an image
            // over the click limit beside a thumbnail that a click may
            // fetch: "Only an ask made anew [...] is answered from the
            // measured length, `NeedsClick`, and fetches the thumbnail".
            if answer == WHOLE {
                let measured = preview_fetch(
                    &PreviewImage {
                        size: Some(body),
                        ..image
                    },
                    &MediaLimits::defaults(),
                );
                let spared = matches!(
                    image.thumbnail,
                    SenderThumbnail::Encrypted { size } if !declared_above(size, CLICK)
                );
                let same = match over {
                    PreviewOver::TooLarge if !spared => PreviewFetch::TooLarge,
                    PreviewOver::TooLarge if image.clicked => SENT,
                    PreviewOver::NeedsClick | PreviewOver::TooLarge => PreviewFetch::NeedsClick,
                };
                assert_eq!(measured, same, "{image:?}, a body of {body}");
            }
        }
    }
    assert!(waits > 0 && refusals > 0, "both answers are given");
}
