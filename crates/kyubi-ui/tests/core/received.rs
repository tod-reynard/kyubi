// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of `kyubi_core::received` (component 97 of
//! verification.md, RF-1 to RF-11), written by neither Verus role (D77), and
//! kept here because the verified core holds no tests. What it expects is
//! D301's: 64 MiB, what `enter` opens, and the steps of the zoom.
//!
//! The permit for a file's bytes (RF-12 to RF-17) is tested by somebody who
//! has not read the specification, from D638, rules 3 and 4 of
//! privacy-and-security.md's "Received media", and the prose of component 97.

use kyubi_core::key_pool::AcctId;
use kyubi_core::media_limits::MediaLimits;
use kyubi_core::received::{
    FilePurpose, FileRefusal, FileUse, HashCheck, MessageFile, Opens, ReceivedFacts, ReceivedImage,
    ViewZoom, WholeFetch, file_permit, image_fetch, image_kept, message_opens, zoom_clicked,
    zoom_stepped,
};
use proptest::prelude::*;

/// The steps of the zoom, in thousandths.
const STEPS: [u32; 13] = [
    50, 100, 250, 330, 500, 670, 1000, 1500, 2000, 3000, 4000, 6000, 8000,
];
const MIB_64: u64 = 64 << 20;

/// The scale `zoom` shows where `fit` is the one that fits.
fn shown(zoom: ViewZoom, fit: u32) -> u32 {
    match zoom {
        ViewZoom::Fit => fit,
        ViewZoom::Scale(scale) => scale,
    }
}

#[test]
fn rf1_to_rf5_an_image_over_64_mib_is_not_fetched() {
    let ask =
        |pending, size| image_fetch(&ReceivedImage { pending, size }, &MediaLimits::defaults());
    for size in [
        None,
        Some(0),
        Some(MIB_64),
        Some(MIB_64 + 1),
        Some(u64::MAX),
    ] {
        assert_eq!(ask(true, size), WholeFetch::Stored);
        let small = size.is_none_or(|size| size <= MIB_64);
        assert_eq!((ask(false, size) == WholeFetch::Fetch), small);
        assert_ne!((ask(false, size) == WholeFetch::TooLarge), small);
        assert_eq!(
            size.is_none_or(|size| image_kept(size, &MediaLimits::defaults())),
            small
        );
    }
}

#[test]
fn rf7_a_file_opens_before_a_link() {
    for links in [false, true] {
        assert_eq!(message_opens(MessageFile::Image, links), Opens::Viewer);
        assert_eq!(message_opens(MessageFile::Other, links), Opens::Save);
    }
    assert_eq!(message_opens(MessageFile::None, true), Opens::Link);
    assert_eq!(message_opens(MessageFile::None, false), Opens::Nothing);
}

/// RF-8 to RF-10: held down, a key goes through the steps on its side of the
/// fit and through the fit itself, one after another, and stops at the last.
#[test]
fn rf10_a_walk_visits_every_step() {
    for fit in [1, 49, 50, 180, 250, 999, 1000] {
        for closer in [true, false] {
            let mut at = if closer { fit } else { 8000 };
            let mut visited = vec![at];
            for _ in 0..40 {
                let next = shown(zoom_stepped(at, fit, closer), fit);
                if next == at {
                    break;
                }
                at = next;
                visited.push(at);
            }
            let mut expected: Vec<u32> = STEPS.into_iter().chain([fit]).collect();
            expected.retain(|step| *step >= fit);
            expected.sort_unstable();
            expected.dedup();
            if !closer {
                expected.reverse();
            }
            assert_eq!(visited, expected, "fit {fit}, closer {closer}");
        }
    }
}

proptest! {
    /// From the fit or closer, a step goes strictly the way it was asked, or
    /// stays at the end, and skips no step between.
    #[test]
    fn rf8_rf9_a_step_goes_one_step(over in 0u32..=8000, fit in 1u32..=1000, closer: bool) {
        let at = fit + over;
        let next = shown(zoom_stepped(at, fit, closer), fit);
        let mut between = STEPS.into_iter().chain([fit]).filter(|step| {
            if closer { *step > at } else { *step < at && *step >= fit }
        });
        if next == at {
            // Farther than the fit there is nothing to go to.
            prop_assert!(between.next().is_none());
        } else {
            prop_assert!((next > at) == closer);
            let skipped = between.any(|step| if closer { step < next } else { step > next });
            prop_assert!(!skipped);
        }
    }

    /// A click goes between the fit and one for one.
    #[test]
    fn rf11_a_click_goes_there_and_back(at in 1u32..=8000, fit in 1u32..=1000) {
        prop_assert!(zoom_clicked(ViewZoom::Scale(at), fit) == ViewZoom::Fit);
        let there = zoom_clicked(ViewZoom::Fit, fit);
        prop_assert_eq!(shown(there, fit), 1000);
    }
}

const BOTH: [bool; 2] = [false, true];

/// Every value of a type, from `first` on. `next` names the one after each
/// through a `match` with no wildcard, so that a new variant does not compile
/// until it has its place in the list.
fn every<T: Copy>(first: T, next: impl Fn(T) -> Option<T>) -> Vec<T> {
    std::iter::successors(Some(first), |value| next(*value)).collect()
}

/// Every file that can be received, all of one account and under one key.
fn files(acct: AcctId, file: u64) -> Vec<ReceivedFacts> {
    let hashes = every(HashCheck::NotChecked, |hash| match hash {
        HashCheck::NotChecked => Some(HashCheck::Matched),
        HashCheck::Matched => Some(HashCheck::Mismatched),
        HashCheck::Mismatched => None,
    });
    let mut files = Vec::new();
    for hash in hashes {
        for pending in BOTH {
            for encrypted in BOTH {
                for whole in BOTH {
                    files.push(ReceivedFacts {
                        acct,
                        file,
                        pending,
                        encrypted,
                        whole,
                        hash,
                    });
                }
            }
        }
    }
    files
}

/// Every use, without and with the fact that speaks for it.
fn uses() -> Vec<FileUse> {
    every(FileUse::Keep { encrypted: false }, |asked| match asked {
        FileUse::Keep { encrypted: false } => Some(FileUse::Keep { encrypted: true }),
        FileUse::Keep { encrypted: true } => Some(FileUse::Save { chosen: false }),
        FileUse::Save { chosen: false } => Some(FileUse::Save { chosen: true }),
        FileUse::Save { chosen: true } => Some(FileUse::Open { asked: false }),
        FileUse::Open { asked: false } => Some(FileUse::Open { asked: true }),
        FileUse::Open { asked: true } => Some(FileUse::SendOn { asked: false }),
        FileUse::SendOn { asked: false } => Some(FileUse::SendOn { asked: true }),
        FileUse::SendOn { asked: true } => None,
    })
}

fn purposes() -> Vec<FilePurpose> {
    every(FilePurpose::Keep, |purpose| match purpose {
        FilePurpose::Keep => Some(FilePurpose::Save),
        FilePurpose::Save => Some(FilePurpose::Open),
        FilePurpose::Open => Some(FilePurpose::SendOn),
        FilePurpose::SendOn => None,
    })
}

/// What a use is for, whether its own fact speaks for it, and the reason
/// against it where that does not: the store writes nothing unencrypted, the
/// user chose the file, or the user asked.
fn purpose_of(asked: FileUse) -> (FilePurpose, bool, FileRefusal) {
    match asked {
        FileUse::Keep { encrypted } => {
            (FilePurpose::Keep, encrypted, FileRefusal::StoreNotEncrypted)
        }
        FileUse::Save { chosen } => (FilePurpose::Save, chosen, FileRefusal::NotAsked),
        FileUse::Open { asked } => (FilePurpose::Open, asked, FileRefusal::NotAsked),
        FileUse::SendOn { asked } => (FilePurpose::SendOn, asked, FileRefusal::NotAsked),
    }
}

fn name(refusal: FileRefusal) -> &'static str {
    match refusal {
        FileRefusal::Altered => "altered",
        FileRefusal::StoreNotEncrypted => "store not encrypted",
        FileRefusal::NotAsked => "not asked",
        FileRefusal::Incomplete => "incomplete",
        FileRefusal::NotChecked => "not checked",
    }
}

/// The first reason against a use of a file, or none: what no waiting cures
/// comes before what it does, and a changed file before all.
fn reason_against(file: &ReceivedFacts, asked: FileUse) -> Option<&'static str> {
    let (_, spoken_for, unspoken) = purpose_of(asked);
    // The account's own file never left the machine: nobody could change it.
    let needs_its_hash = file.encrypted && !file.pending;
    let reasons = [
        (file.hash == HashCheck::Mismatched, FileRefusal::Altered),
        (!spoken_for, unspoken),
        (!file.whole, FileRefusal::Incomplete),
        (
            needs_its_hash && file.hash != HashCheck::Matched,
            FileRefusal::NotChecked,
        ),
    ];
    let first = reasons.into_iter().find(|(holds, _)| *holds);
    first.map(|(_, reason)| name(reason))
}

/// A case in words, for a failure.
fn case(file: &ReceivedFacts, asked: FileUse) -> String {
    let hash = match file.hash {
        HashCheck::NotChecked => "not checked",
        HashCheck::Matched => "matched",
        HashCheck::Mismatched => "mismatched",
    };
    let (asked, fact) = match asked {
        FileUse::Keep { encrypted } => ("keep, store encrypted", encrypted),
        FileUse::Save { chosen } => ("save, file chosen", chosen),
        FileUse::Open { asked } => ("open, asked", asked),
        FileUse::SendOn { asked } => ("send on, asked", asked),
    };
    format!(
        "pending {}, encrypted {}, whole {}, hash {hash}; {asked}: {fact}",
        file.pending, file.encrypted, file.whole
    )
}

/// RF-12 to RF-15: every file under every use.
#[test]
fn rf12_to_rf15_every_file_under_every_use() {
    let files = files(AcctId::new(7), 40);
    assert_eq!((files.len(), uses().len()), (24, 8));
    for file in files {
        for asked in uses() {
            let refused = file_permit(file, asked).err().map(name);
            assert_eq!(
                refused,
                reason_against(&file, asked),
                "{}",
                case(&file, asked)
            );
        }
    }
}

/// RF-16: a permit is for the one use it was asked for, of the one file of
/// the one account. An account and a key that change places are another's.
#[test]
fn rf16_a_permit_is_for_one_use_of_one_file() {
    let (acct, key) = (7, 40);
    let mut permits = 0;
    for file in files(AcctId::new(acct), key) {
        for asked in uses() {
            if reason_against(&file, asked).is_some() {
                continue;
            }
            permits += 1;
            for of_acct in [acct, 0, 8, 40, u128::MAX, acct + (1 << 64)] {
                for of_key in [key, 0, 7, 41, u64::MAX] {
                    for purpose in purposes() {
                        // Each question spends a permit.
                        let Ok(permit) = file_permit(file, asked) else {
                            panic!("refused: {}", case(&file, asked));
                        };
                        let expected =
                            (of_acct, of_key) == (acct, key) && purpose == purpose_of(asked).0;
                        assert_eq!(
                            permit.allows(AcctId::new(of_acct), of_key, purpose),
                            expected,
                            "account {of_acct}, file {of_key}, purpose {}; {}",
                            purposes().iter().take_while(|p| **p != purpose).count(),
                            case(&file, asked)
                        );
                    }
                }
            }
        }
    }
    // Whole, and matched or with no need of it: 2 matched and pending, 2
    // matched and received, 2 pending and 1 plain not checked; four uses.
    assert_eq!(permits, 7 * 4);
}
