// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of `kyubi_core::exposure`, which says what a file gives
//! away and what of it is shown (component 125 of verification.md, MX-1 to
//! MX-11; D77), kept here because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//!
//! Written by an agent that wrote neither the spec nor the proof and read
//! neither, from D580 to D582 and the prose of section 125, which the tests
//! quote. The EXIF lists go by the names the standard gives its tags. Their
//! numbers are those of kamadak-exif's `src/tag.rs` and, for the tags it does
//! not name, of `ExifTool`'s `Exif.pm`; their kinds are section 125's table.
//! Tested here, verified in `kyubi-core`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::iter::successors;

use kyubi_core::exposure::{
    CheckOwn, Checks, Look, LookFacts, TagGroup, TraceKind, TrackTag, check_wait_ms, exif_kind,
    look, marks, may_tell, tally, track_kind, value_shown, warns,
};
use proptest::collection::vec;
use proptest::prelude::*;

const BOTH: [bool; 2] = [false, true];

/// 8 MiB, the most that is downloaded to be looked at (D581).
const EIGHT_MIB: u64 = 8_388_608;

/// The kind after `kind`. A match with no wildcard, so that a kind added to
/// the core fails to build here until the list takes it.
fn next_kind(kind: TraceKind) -> Option<TraceKind> {
    match kind {
        TraceKind::Place => Some(TraceKind::Time),
        TraceKind::Time => Some(TraceKind::Serial),
        TraceKind::Serial => Some(TraceKind::Person),
        TraceKind::Person => Some(TraceKind::Software),
        TraceKind::Software => Some(TraceKind::Thumbnail),
        TraceKind::Thumbnail => Some(TraceKind::Other),
        TraceKind::Other => Some(TraceKind::Camera),
        TraceKind::Camera => Some(TraceKind::Lens),
        TraceKind::Lens => Some(TraceKind::Exposure),
        TraceKind::Exposure => None,
    }
}

/// Every kind.
fn all_kinds() -> Vec<TraceKind> {
    let kinds: Vec<TraceKind> =
        successors(Some(TraceKind::Place), |kind| next_kind(*kind)).collect();
    assert_eq!(kinds.len(), 10);
    kinds
}

/// "Of somebody else's file the camera, the lens and the exposure are shown
/// [...]. Every other kind is named without its value" (D580).
fn does_little_harm(kind: TraceKind) -> bool {
    match kind {
        TraceKind::Camera | TraceKind::Lens | TraceKind::Exposure => true,
        TraceKind::Place
        | TraceKind::Time
        | TraceKind::Serial
        | TraceKind::Person
        | TraceKind::Software
        | TraceKind::Thumbnail
        | TraceKind::Other => false,
    }
}

/// Every set of kinds, the empty one first. Each is given as it is, and one
/// with anything in it also backwards with its first kind named twice, since
/// "a list may name a kind twice and in any order".
fn kind_sets() -> Vec<Vec<TraceKind>> {
    let kinds = all_kinds();
    let mut sets = vec![Vec::new()];
    for members in 1_u32..1 << kinds.len() {
        let set: Vec<TraceKind> = kinds
            .iter()
            .enumerate()
            .filter(|(at, _)| members >> at & 1 == 1)
            .map(|(_, kind)| *kind)
            .collect();
        let mut again: Vec<TraceKind> = set.iter().rev().copied().collect();
        again.push(set[0]);
        again.insert(0, set[0]);
        sets.push(set);
        sets.push(again);
    }
    assert_eq!(sets.len(), 1 + 2 * 1023);
    sets
}

/// The value of `check_own` after `value`. A match with no wildcard, as
/// [`next_kind`].
fn next_check_own(value: CheckOwn) -> Option<CheckOwn> {
    match value {
        CheckOwn::Never => Some(CheckOwn::Downloaded),
        CheckOwn::Downloaded => Some(CheckOwn::Fetch),
        CheckOwn::Fetch => None,
    }
}

/// Every reading of `check_own`: each value, and one that failed.
fn check_owns() -> Vec<Option<CheckOwn>> {
    let reads: Vec<Option<CheckOwn>> =
        successors(Some(CheckOwn::Never), |value| next_check_own(*value))
            .map(Some)
            .chain([None])
            .collect();
    assert_eq!(reads.len(), 4);
    reads
}

/// Every reading of `mark_exposed`, the one that failed last.
const MARKS_READ: [Option<bool>; 3] = [Some(false), Some(true), None];

/// MX-1: "Every value of an own file; of anybody else's the camera, the lens
/// and the exposure, and nothing else."
#[test]
fn mx1_of_others_only_camera_lens_and_exposure_are_shown() {
    for kind in all_kinds() {
        assert!(value_shown(kind, true), "{kind:?} of an own file");
        assert_eq!(
            value_shown(kind, false),
            does_little_harm(kind),
            "{kind:?} of somebody else's file"
        );
    }
}

/// Every combination of the facts about a file.
fn all_facts() -> Vec<LookFacts> {
    let sizes = [
        None,
        Some(0),
        Some(EIGHT_MIB),
        Some(EIGHT_MIB + 1),
        Some(u64::MAX),
    ];
    let mut all = Vec::new();
    for own in BOTH {
        for asked in BOTH {
            for check_own in check_owns() {
                for mark in MARKS_READ {
                    for may_delete in BOTH {
                        for image in BOTH {
                            for size in sizes {
                                for loads in BOTH {
                                    for pending in BOTH {
                                        all.push(LookFacts {
                                            own,
                                            asked,
                                            check_own,
                                            mark,
                                            may_delete,
                                            image,
                                            size,
                                            loads,
                                            pending,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(all.len(), 2 * 2 * 4 * 3 * 2 * 2 * 5 * 2 * 2);
    all
}

/// MX-2: "An own file, unless `check_own` is `never`; somebody else's where
/// `mark_exposed` is on and the account may delete it; and any file whose
/// details the user has open. No other file is." A `check_own` that cannot be
/// read "counts as `downloaded`" (MX-4).
fn is_looked_at(facts: &LookFacts) -> bool {
    let without_asking = if facts.own {
        match facts.check_own {
            Some(CheckOwn::Never) => false,
            Some(CheckOwn::Downloaded | CheckOwn::Fetch) | None => true,
        }
    } else {
        facts.mark == Some(true) && facts.may_delete
    };
    without_asking || facts.asked
}

/// MX-3: "An own picture that has been sent, under `check_own` `fetch`, where
/// media loads without a click, whose declared size is known and at most
/// 8 MiB; nobody else's, whatever the facts say."
fn is_downloaded(facts: &LookFacts) -> bool {
    let fetches = match facts.check_own {
        Some(CheckOwn::Fetch) => true,
        Some(CheckOwn::Never | CheckOwn::Downloaded) | None => false,
    };
    let small = facts.size.is_some_and(|size| size <= EIGHT_MIB);
    facts.own && facts.image && !facts.pending && fetches && facts.loads && small
}

/// MX-2 and MX-3, over every combination of the facts. "Every other file that
/// is looked at is so only if this computer has it whole" (MX-3).
#[test]
fn mx2_mx3_a_file_is_looked_at_and_downloaded_by_the_rules() {
    for facts in all_facts() {
        let expected = if is_downloaded(&facts) {
            Look::Fetch
        } else if is_looked_at(&facts) {
            Look::Here
        } else {
            Look::No
        };
        assert_eq!(
            look(&facts),
            expected,
            "own {}, asked {}, check_own {:?}, mark {:?}, may_delete {}, image {}, size {:?}, \
             loads {}, pending {}",
            facts.own,
            facts.asked,
            facts.check_own,
            facts.mark,
            facts.may_delete,
            facts.image,
            facts.size,
            facts.loads,
            facts.pending,
        );
    }
}

/// MX-2: "without being asked for, a file is looked at exactly when, for
/// something it may hold, a warning or a mark would follow."
#[test]
fn mx2_no_file_is_looked_at_for_nothing() {
    let sets = kind_sets();
    for facts in all_facts().into_iter().filter(|facts| !facts.asked) {
        let something_follows = sets.iter().any(|kinds| {
            warns(facts.own, facts.check_own, false, kinds)
                || marks(facts.own, facts.mark, facts.may_delete, kinds)
        });
        assert_eq!(
            look(&facts) != Look::No,
            something_follows,
            "own {}, check_own {:?}, mark {:?}, may_delete {}",
            facts.own,
            facts.check_own,
            facts.mark,
            facts.may_delete,
        );
    }
}

/// MX-4: "Exactly for an own file that holds anything, the camera, the lens
/// and the exposure included, unless the user hid the line or `check_own` is
/// `never`. A `check_own` that cannot be read counts as `downloaded`."
#[test]
fn mx4_the_user_is_warned_of_an_own_file_that_holds_anything() {
    for kinds in kind_sets() {
        for own in BOTH {
            for check_own in check_owns() {
                for hidden in BOTH {
                    let silent = hidden || check_own == Some(CheckOwn::Never);
                    assert_eq!(
                        warns(own, check_own, hidden, &kinds),
                        own && !silent && !kinds.is_empty(),
                        "own {own}, check_own {check_own:?}, hidden {hidden}, {kinds:?}"
                    );
                }
            }
        }
    }
}

/// MX-5: "Exactly where `mark_exposed` was read as on and the account may
/// delete the messages of others, for somebody else's file with a kind that is
/// named without its value. The camera, the lens and the exposure alone give
/// none."
#[test]
fn mx5_a_moderator_sees_a_mark_where_something_is_held_back() {
    for kinds in kind_sets() {
        let held_back = kinds.iter().any(|kind| !does_little_harm(*kind));
        for own in BOTH {
            for mark in MARKS_READ {
                for may_delete in BOTH {
                    assert_eq!(
                        marks(own, mark, may_delete, &kinds),
                        !own && mark == Some(true) && may_delete && held_back,
                        "own {own}, mark {mark:?}, may_delete {may_delete}, {kinds:?}"
                    );
                }
            }
        }
    }
}

/// MX-6: "Exactly for somebody else's file that holds anything, while its
/// details are open and when the sender is known."
#[test]
fn mx6_a_known_sender_can_be_told_from_the_open_details() {
    for kinds in kind_sets() {
        for own in BOTH {
            for asked in BOTH {
                for sender_known in BOTH {
                    assert_eq!(
                        may_tell(own, asked, sender_known, &kinds),
                        !own && asked && sender_known && !kinds.is_empty(),
                        "own {own}, asked {asked}, sender_known {sender_known}, {kinds:?}"
                    );
                }
            }
        }
    }
}

/// MX-7 in values: "one with a place counts under `places` alone, whatever
/// else it holds; one with anything else under `others`; one with nothing
/// under neither."
#[test]
fn mx7_a_tally_by_hand() {
    use TraceKind::{Camera, Exposure, Other, Place, Time};

    let nothing = tally(&[]);
    assert_eq!((nothing.looked, nothing.places, nothing.others), (0, 0, 0));

    let files = [
        vec![],
        vec![Place],
        vec![Camera, Time, Place],
        vec![Place, Place, Other],
        vec![Camera],
        vec![Exposure, Exposure],
        vec![],
    ];
    let counted = tally(&files);
    assert_eq!((counted.looked, counted.places, counted.others), (7, 3, 2));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// MX-7: "Every file counts once under `looked`", against counts over
    /// sets, for files whose kinds are repeated and in any order.
    #[test]
    fn mx7_a_tally_counts_each_file_once(files in vec(vec(0_usize..10, 0..6), 0..16)) {
        let place = all_kinds()
            .iter()
            .position(|kind| *kind == TraceKind::Place)
            .expect("the place is a kind");
        let sets: Vec<BTreeSet<usize>> = files
            .iter()
            .map(|file| file.iter().copied().collect())
            .collect();
        let places = sets.iter().filter(|set| set.contains(&place)).count();
        let empty = sets.iter().filter(|set| set.is_empty()).count();

        let kinds = all_kinds();
        let files: Vec<Vec<TraceKind>> = files
            .iter()
            .map(|file| file.iter().map(|at| kinds[*at]).collect())
            .collect();
        let counted = tally(&files);
        prop_assert_eq!(counted.looked, sets.len());
        prop_assert_eq!(counted.places, places);
        prop_assert_eq!(counted.others, sets.len() - places - empty);
    }
}

/// A tag's name in the standard, its number, and its kind, `None` for one
/// that says nothing of anybody.
type Named = (&'static str, u16, Option<TraceKind>);

const CAMERA: Option<TraceKind> = Some(TraceKind::Camera);
const LENS: Option<TraceKind> = Some(TraceKind::Lens);
const EXPOSURE: Option<TraceKind> = Some(TraceKind::Exposure);
const PLACE: Option<TraceKind> = Some(TraceKind::Place);
const TIME: Option<TraceKind> = Some(TraceKind::Time);
const SERIAL: Option<TraceKind> = Some(TraceKind::Serial);
const PERSON: Option<TraceKind> = Some(TraceKind::Person);
const SOFTWARE: Option<TraceKind> = Some(TraceKind::Software);
const THUMBNAIL: Option<TraceKind> = Some(TraceKind::Thumbnail);
const OTHER: Option<TraceKind> = Some(TraceKind::Other);

/// What the first directory holds that says nothing of anybody: how the
/// picture is laid out and coloured, and where the other directories stand.
/// The same tags say as little in a later directory.
const LAYOUT: &[Named] = &[
    ("ImageWidth", 0x100, None),
    ("ImageLength", 0x101, None),
    ("BitsPerSample", 0x102, None),
    ("Compression", 0x103, None),
    ("PhotometricInterpretation", 0x106, None),
    ("Orientation", 0x112, None),
    ("SamplesPerPixel", 0x115, None),
    ("RowsPerStrip", 0x116, None),
    ("XResolution", 0x11a, None),
    ("YResolution", 0x11b, None),
    ("PlanarConfiguration", 0x11c, None),
    ("ResolutionUnit", 0x128, None),
    ("TransferFunction", 0x12d, None),
    ("Predictor", 0x13d, None),
    ("WhitePoint", 0x13e, None),
    ("PrimaryChromaticities", 0x13f, None),
    ("TileWidth", 0x142, None),
    ("TileLength", 0x143, None),
    ("YCbCrCoefficients", 0x211, None),
    ("YCbCrSubSampling", 0x212, None),
    ("YCbCrPositioning", 0x213, None),
    ("ReferenceBlackWhite", 0x214, None),
    ("ExifIFDPointer", 0x8769, None),
    ("GPSInfoIFDPointer", 0x8825, None),
];

/// The first directory but for [`LAYOUT`] and [`TAKING`].
const IMAGE: &[Named] = &[
    ("ImageDescription", 0x10e, OTHER),
    ("Make", 0x10f, CAMERA),
    ("Model", 0x110, CAMERA),
    ("StripOffsets", 0x111, OTHER),
    ("StripByteCounts", 0x117, OTHER),
    ("Software", 0x131, SOFTWARE),
    ("DateTime", 0x132, TIME),
    ("Artist", 0x13b, PERSON),
    ("HostComputer", 0x13c, SOFTWARE),
    ("TileOffsets", 0x144, OTHER),
    ("TileByteCounts", 0x145, OTHER),
    ("JPEGInterchangeFormat", 0x201, THUMBNAIL),
    ("JPEGInterchangeFormatLength", 0x202, THUMBNAIL),
    ("Copyright", 0x8298, PERSON),
    ("XPTitle", 0x9c9b, OTHER),
    ("XPComment", 0x9c9c, OTHER),
    ("XPAuthor", 0x9c9d, PERSON),
    ("XPKeywords", 0x9c9e, OTHER),
    ("XPSubject", 0x9c9f, OTHER),
    ("UniqueCameraModel", 0xc614, CAMERA),
    ("LocalizedCameraModel", 0xc615, CAMERA),
    ("CameraSerialNumber", 0xc62f, SERIAL),
];

/// How the picture was taken, which cameras' own programs write in the first
/// directory and in the EXIF one.
const TAKING: &[Named] = &[
    ("ExposureTime", 0x829a, EXPOSURE),
    ("FNumber", 0x829d, EXPOSURE),
    ("ExposureProgram", 0x8822, EXPOSURE),
    ("PhotographicSensitivity", 0x8827, EXPOSURE),
    ("SensitivityType", 0x8830, EXPOSURE),
    ("StandardOutputSensitivity", 0x8831, EXPOSURE),
    ("RecommendedExposureIndex", 0x8832, EXPOSURE),
    ("ISOSpeed", 0x8833, EXPOSURE),
    ("ISOSpeedLatitudeyyy", 0x8834, EXPOSURE),
    ("ISOSpeedLatitudezzz", 0x8835, EXPOSURE),
    ("ShutterSpeedValue", 0x9201, EXPOSURE),
    ("ApertureValue", 0x9202, EXPOSURE),
    ("BrightnessValue", 0x9203, EXPOSURE),
    ("ExposureBiasValue", 0x9204, EXPOSURE),
    ("MaxApertureValue", 0x9205, EXPOSURE),
    ("SubjectDistance", 0x9206, EXPOSURE),
    ("MeteringMode", 0x9207, EXPOSURE),
    ("LightSource", 0x9208, EXPOSURE),
    ("Flash", 0x9209, EXPOSURE),
    ("FocalLength", 0x920a, EXPOSURE),
    ("SubjectArea", 0x9214, EXPOSURE),
    ("FlashEnergy", 0xa20b, EXPOSURE),
    ("FocalPlaneXResolution", 0xa20e, EXPOSURE),
    ("FocalPlaneYResolution", 0xa20f, EXPOSURE),
    ("FocalPlaneResolutionUnit", 0xa210, EXPOSURE),
    ("SubjectLocation", 0xa214, EXPOSURE),
    ("ExposureIndex", 0xa215, EXPOSURE),
    ("ExposureMode", 0xa402, EXPOSURE),
    ("WhiteBalance", 0xa403, EXPOSURE),
    ("DigitalZoomRatio", 0xa404, EXPOSURE),
    ("FocalLengthIn35mmFilm", 0xa405, EXPOSURE),
    ("SceneCaptureType", 0xa406, EXPOSURE),
    ("GainControl", 0xa407, EXPOSURE),
    ("Contrast", 0xa408, EXPOSURE),
    ("Saturation", 0xa409, EXPOSURE),
    ("Sharpness", 0xa40a, EXPOSURE),
    ("SubjectDistanceRange", 0xa40c, EXPOSURE),
];

/// The EXIF directory but for [`TAKING`].
const EXIF: &[Named] = &[
    ("SpectralSensitivity", 0x8824, OTHER),
    ("OECF", 0x8828, OTHER),
    ("TimeZoneOffset", 0x882a, TIME),
    ("ExifVersion", 0x9000, None),
    ("DateTimeOriginal", 0x9003, TIME),
    ("DateTimeDigitized", 0x9004, TIME),
    ("OffsetTime", 0x9010, TIME),
    ("OffsetTimeOriginal", 0x9011, TIME),
    ("OffsetTimeDigitized", 0x9012, TIME),
    ("ComponentsConfiguration", 0x9101, None),
    ("CompressedBitsPerPixel", 0x9102, None),
    ("MakerNote", 0x927c, OTHER),
    ("UserComment", 0x9286, OTHER),
    ("SubSecTime", 0x9290, TIME),
    ("SubSecTimeOriginal", 0x9291, TIME),
    ("SubSecTimeDigitized", 0x9292, TIME),
    ("Temperature", 0x9400, OTHER),
    ("Humidity", 0x9401, OTHER),
    ("Pressure", 0x9402, OTHER),
    ("WaterDepth", 0x9403, OTHER),
    ("Acceleration", 0x9404, OTHER),
    ("CameraElevationAngle", 0x9405, OTHER),
    ("FlashpixVersion", 0xa000, None),
    ("ColorSpace", 0xa001, None),
    ("PixelXDimension", 0xa002, None),
    ("PixelYDimension", 0xa003, None),
    ("RelatedSoundFile", 0xa004, OTHER),
    ("InteropIFDPointer", 0xa005, None),
    ("SpatialFrequencyResponse", 0xa20c, OTHER),
    ("SensingMethod", 0xa217, None),
    ("FileSource", 0xa300, None),
    ("SceneType", 0xa301, None),
    ("CFAPattern", 0xa302, None),
    ("CustomRendered", 0xa401, None),
    ("DeviceSettingDescription", 0xa40b, OTHER),
    ("ImageUniqueID", 0xa420, SERIAL),
    ("CameraOwnerName", 0xa430, PERSON),
    ("BodySerialNumber", 0xa431, SERIAL),
    ("LensSpecification", 0xa432, LENS),
    ("LensMake", 0xa433, LENS),
    ("LensModel", 0xa434, LENS),
    ("LensSerialNumber", 0xa435, SERIAL),
    ("ImageTitle", 0xa436, OTHER),
    ("Photographer", 0xa437, PERSON),
    ("ImageEditor", 0xa438, PERSON),
    ("CameraFirmware", 0xa439, SOFTWARE),
    ("RAWDevelopingSoftware", 0xa43a, SOFTWARE),
    ("ImageEditingSoftware", 0xa43b, SOFTWARE),
    ("MetadataEditingSoftware", 0xa43c, SOFTWARE),
    ("CompositeImage", 0xa460, OTHER),
    ("SourceImageNumberOfCompositeImage", 0xa461, OTHER),
    ("SourceExposureTimesOfCompositeImage", 0xa462, OTHER),
    ("Gamma", 0xa500, None),
];

/// The GPS directory.
const GPS: &[Named] = &[
    ("GPSVersionID", 0x0, None),
    ("GPSLatitudeRef", 0x1, None),
    ("GPSLatitude", 0x2, PLACE),
    ("GPSLongitudeRef", 0x3, None),
    ("GPSLongitude", 0x4, PLACE),
    ("GPSAltitudeRef", 0x5, None),
    ("GPSAltitude", 0x6, OTHER),
    ("GPSTimeStamp", 0x7, TIME),
    ("GPSSatellites", 0x8, OTHER),
    ("GPSStatus", 0x9, None),
    ("GPSMeasureMode", 0xa, None),
    ("GPSDOP", 0xb, OTHER),
    ("GPSSpeedRef", 0xc, None),
    ("GPSSpeed", 0xd, OTHER),
    ("GPSTrackRef", 0xe, None),
    ("GPSTrack", 0xf, OTHER),
    ("GPSImgDirectionRef", 0x10, None),
    ("GPSImgDirection", 0x11, OTHER),
    ("GPSMapDatum", 0x12, None),
    ("GPSDestLatitudeRef", 0x13, None),
    ("GPSDestLatitude", 0x14, PLACE),
    ("GPSDestLongitudeRef", 0x15, None),
    ("GPSDestLongitude", 0x16, PLACE),
    ("GPSDestBearingRef", 0x17, None),
    ("GPSDestBearing", 0x18, OTHER),
    ("GPSDestDistanceRef", 0x19, None),
    ("GPSDestDistance", 0x1a, OTHER),
    ("GPSProcessingMethod", 0x1b, OTHER),
    ("GPSAreaInformation", 0x1c, PLACE),
    ("GPSDateStamp", 0x1d, TIME),
    ("GPSDifferential", 0x1e, None),
    ("GPSHPositioningError", 0x1f, OTHER),
];

/// The interoperability directory.
const INTEROP: &[Named] = &[
    ("InteroperabilityIndex", 0x1, None),
    ("InteroperabilityVersion", 0x2, None),
    ("RelatedImageFileFormat", 0x1000, None),
    ("RelatedImageWidth", 0x1001, None),
    ("RelatedImageLength", 0x1002, None),
];

/// A directory after the first, but for [`LAYOUT`]. "The small copy is named
/// only where one of the four tags says where its data is", and the rest,
/// "its maker, its dates and its place are other data".
const LATER: &[Named] = &[
    ("ImageDescription", 0x10e, OTHER),
    ("Make", 0x10f, OTHER),
    ("Model", 0x110, OTHER),
    ("StripOffsets", 0x111, THUMBNAIL),
    ("StripByteCounts", 0x117, THUMBNAIL),
    ("Software", 0x131, OTHER),
    ("DateTime", 0x132, OTHER),
    ("Artist", 0x13b, OTHER),
    ("JPEGInterchangeFormat", 0x201, THUMBNAIL),
    ("JPEGInterchangeFormatLength", 0x202, THUMBNAIL),
    ("Copyright", 0x8298, OTHER),
];

/// The directory after `group`. A match with no wildcard, as [`next_kind`].
fn next_group(group: TagGroup) -> Option<TagGroup> {
    match group {
        TagGroup::Image => Some(TagGroup::Exif),
        TagGroup::Exif => Some(TagGroup::Gps),
        TagGroup::Gps => Some(TagGroup::Interop),
        TagGroup::Interop => Some(TagGroup::Thumbnail),
        TagGroup::Thumbnail => None,
    }
}

/// Every directory.
fn groups() -> Vec<TagGroup> {
    let groups: Vec<TagGroup> =
        successors(Some(TagGroup::Image), |group| next_group(*group)).collect();
    assert_eq!(groups.len(), 5);
    groups
}

/// The tags known in a directory, by number.
fn known_tags(group: TagGroup) -> BTreeMap<u16, (&'static str, Option<TraceKind>)> {
    let lists: &[&[Named]] = match group {
        TagGroup::Image => &[LAYOUT, IMAGE, TAKING],
        TagGroup::Exif => &[EXIF, TAKING],
        TagGroup::Gps => &[GPS],
        TagGroup::Interop => &[INTEROP],
        TagGroup::Thumbnail => &[LAYOUT, LATER],
    };
    let mut known = BTreeMap::new();
    for (name, tag, kind) in lists.iter().copied().flatten() {
        let before = known.insert(*tag, (*name, *kind));
        assert_eq!(before, None, "{name} stands twice in {group:?}");
    }
    known
}

/// MX-9, for every number in every directory: "Every number not listed under
/// its directory is `Other`". And its relation to MX-1: "a value kyubi does
/// not know is never one that is shown".
#[test]
fn mx9_every_exif_tag_has_the_kind_of_its_name() {
    for group in groups() {
        let known = known_tags(group);
        for tag in 0..=u16::MAX {
            let (name, expected) = known.get(&tag).copied().unwrap_or(("no name", OTHER));
            let kind = exif_kind(group, tag);
            assert_eq!(kind, expected, "{name}, {tag:#x} in {group:?}");
            if !known.contains_key(&tag) {
                assert!(
                    kind.is_some_and(|kind| !value_shown(kind, false)),
                    "the value of {tag:#x} in {group:?}, which has no name, is shown"
                );
            }
        }
    }
}

/// The entry after `tag`. A match with no wildcard, as [`next_kind`].
fn next_track_tag(tag: TrackTag) -> Option<TrackTag> {
    match tag {
        TrackTag::Make => Some(TrackTag::Model),
        TrackTag::Model => Some(TrackTag::Software),
        TrackTag::Software => Some(TrackTag::CreateDate),
        TrackTag::CreateDate => Some(TrackTag::DurationMs),
        TrackTag::DurationMs => Some(TrackTag::Width),
        TrackTag::Width => Some(TrackTag::Height),
        TrackTag::Height => Some(TrackTag::Place),
        TrackTag::Place => Some(TrackTag::Author),
        TrackTag::Author => Some(TrackTag::Unknown),
        TrackTag::Unknown => None,
    }
}

/// MX-9: "the maker and the model are the camera, the software is the
/// software, the date a time, the place a place, the author a person. `None`
/// only for [...] its length, width and height; [...] an entry that is not
/// known, is `Other`".
#[test]
fn mx9_every_entry_of_a_video_has_its_kind() {
    let tags: Vec<TrackTag> =
        successors(Some(TrackTag::Make), |tag| next_track_tag(*tag)).collect();
    assert_eq!(tags.len(), 10);
    for tag in tags {
        let expected = match tag {
            TrackTag::Make | TrackTag::Model => CAMERA,
            TrackTag::Software => SOFTWARE,
            TrackTag::CreateDate => TIME,
            TrackTag::DurationMs | TrackTag::Width | TrackTag::Height => None,
            TrackTag::Place => PLACE,
            TrackTag::Author => PERSON,
            TrackTag::Unknown => OTHER,
        };
        assert_eq!(track_kind(tag), expected, "{tag:?}");
    }
}

/// A call to a [`Checks`].
#[derive(Clone, Copy, Debug)]
enum Call {
    Want(u64),
    Next,
    Ended(u64, bool),
    /// `ended` with the number that is under way, if one is.
    EndedUnderWay(bool),
}

/// The queue of own pictures as MX-10 tells it: a plain list of what waits, a
/// set of what a download was started for, and what is under way.
#[derive(Default)]
struct Told {
    waiting: VecDeque<u64>,
    started: BTreeSet<u64>,
    under_way: Option<u64>,
}

impl Told {
    /// "A file for which a download was started, whatever came of it, is never
    /// given out again". One that waits or is under way is there already.
    fn want(&mut self, id: u64) {
        let there = self.waiting.contains(&id) || self.under_way == Some(id);
        if !there && !self.started.contains(&id) {
            self.waiting.push_back(id);
        }
    }

    /// "At most one is under way. The one queued first is given out first".
    fn next(&mut self) -> Option<u64> {
        if self.under_way.is_some() {
            return None;
        }
        self.under_way = self.waiting.pop_front();
        self.under_way
    }

    /// "One for which none was is forgotten, and can be asked for once more.
    /// That a file has ended changes nothing unless it is the one under way."
    fn ended(&mut self, id: u64, asked_server: bool) {
        if self.under_way == Some(id) {
            self.under_way = None;
            if asked_server {
                self.started.insert(id);
            }
        }
    }
}

/// Makes the calls of one run, then empties the queue, holding each answer of
/// `next` to what is told. The error says which call was answered otherwise.
fn run(calls: &[Call]) -> Result<(), String> {
    let mut checks = Checks::new();
    let mut told = Told::default();
    for (at, call) in calls.iter().enumerate() {
        match *call {
            Call::Want(id) => {
                checks.want(id);
                told.want(id);
            }
            Call::Next => {
                let (given, expected) = (checks.next(), told.next());
                if given != expected {
                    return Err(format!(
                        "call {at} of {calls:?} gave {given:?}, not {expected:?}"
                    ));
                }
            }
            Call::Ended(id, asked_server) => {
                checks.ended(id, asked_server);
                told.ended(id, asked_server);
            }
            Call::EndedUnderWay(asked_server) => {
                if let Some(id) = told.under_way {
                    checks.ended(id, asked_server);
                    told.ended(id, asked_server);
                }
            }
        }
    }
    // "None that was queued is lost."
    loop {
        if let Some(id) = told.under_way {
            checks.ended(id, true);
            told.ended(id, true);
        }
        let (given, expected) = (checks.next(), told.next());
        if given != expected {
            return Err(format!(
                "emptied after {calls:?}, the queue gave {given:?}, not {expected:?}"
            ));
        }
        if given.is_none() {
            return Ok(());
        }
    }
}

/// MX-10 by hand, a file at a time.
#[test]
fn mx10_a_queue_by_hand() {
    let mut checks = Checks::new();
    assert_eq!(checks.next(), None, "a new one starts empty");
    checks.want(7);
    checks.want(3);
    checks.want(5);
    assert_eq!(checks.next(), Some(7), "the one queued first");
    assert_eq!(checks.next(), None, "one is under way");
    checks.ended(3, true);
    assert_eq!(checks.next(), None, "another that ended changes nothing");
    checks.ended(7, true);
    checks.want(7);
    assert_eq!(checks.next(), Some(3), "it was queued, and never started");
    checks.ended(3, false);
    checks.want(3);
    assert_eq!(checks.next(), Some(5), "a forgotten one goes to the end");
    checks.ended(5, true);
    assert_eq!(checks.next(), Some(3), "a forgotten one can be asked for");
    checks.ended(3, true);
    checks.want(3);
    checks.want(5);
    checks.want(7);
    assert_eq!(checks.next(), None, "a download was started for each");
}

/// MX-10, over every run of six calls on two files.
#[test]
fn mx10_every_short_run_goes_as_told() -> Result<(), String> {
    let calls = [
        Call::Want(0),
        Call::Want(u64::MAX),
        Call::Next,
        Call::Ended(0, false),
        Call::Ended(0, true),
        Call::Ended(u64::MAX, false),
        Call::Ended(u64::MAX, true),
    ];
    let mut runs = 0;
    for number in 0..calls.len().pow(6) {
        let chosen: Vec<Call> = successors(Some(number), |rest| Some(rest / calls.len()))
            .take(6)
            .map(|rest| calls[rest % calls.len()])
            .collect();
        run(&chosen)?;
        runs += 1;
    }
    assert_eq!(runs, 117_649);
    Ok(())
}

/// A call on one of six files, more often one that moves the queue on.
fn call() -> impl Strategy<Value = Call> {
    let id = 0_u64..6;
    prop_oneof![
        4 => id.clone().prop_map(Call::Want),
        3 => Just(Call::Next),
        1 => (id, any::<bool>()).prop_map(|(id, asked)| Call::Ended(id, asked)),
        2 => any::<bool>().prop_map(Call::EndedUnderWay),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// MX-10, over long runs on more files, each held to what is told and to
    /// two of its sentences alone: a second is never given out beside the one
    /// under way, and none is given out again once a download was started.
    #[test]
    fn mx10_random_runs_go_as_told(calls in vec(call(), 0..60)) {
        run(&calls).map_err(TestCaseError::fail)?;

        let mut checks = Checks::new();
        let mut under_way = None;
        let mut started = BTreeSet::new();
        for call in calls {
            let ended = match call {
                Call::Want(id) => {
                    checks.want(id);
                    None
                }
                Call::Next => {
                    if let Some(id) = checks.next() {
                        prop_assert_eq!(under_way, None);
                        prop_assert!(!started.contains(&id));
                        under_way = Some(id);
                    }
                    None
                }
                Call::Ended(id, asked_server) => Some((id, asked_server)),
                Call::EndedUnderWay(asked_server) => under_way.map(|id| (id, asked_server)),
            };
            if let Some((id, asked_server)) = ended {
                checks.ended(id, asked_server);
                if under_way == Some(id) {
                    under_way = None;
                    if asked_server {
                        started.insert(id);
                    }
                }
            }
        }
    }
}

/// The shortest and the longest wait: "half a minute to five minutes" (D581).
const SHORTEST_MS: u64 = 30_000;
const LONGEST_MS: u64 = 300_000;

/// MX-11, at and beside the ends of the numbers, of the waits and of how many
/// waits there are. The design does not say which number gives which wait.
#[test]
fn mx11_every_wait_is_half_a_minute_to_five_minutes() {
    let waits = LONGEST_MS - SHORTEST_MS + 1;
    let edges = [
        0,
        SHORTEST_MS,
        waits,
        LONGEST_MS,
        u64::from(u32::MAX),
        u64::MAX / waits * waits,
        u64::MAX,
    ];
    for edge in edges {
        for random in [edge.saturating_sub(1), edge, edge.saturating_add(1)] {
            let wait = check_wait_ms(random);
            assert!(
                (SHORTEST_MS..=LONGEST_MS).contains(&wait),
                "{random} waits {wait} ms"
            );
        }
    }
}

/// The `at`th number of the `SplitMix64` generator, evenly spread over all of
/// them.
fn spread(at: u64) -> u64 {
    let mut mixed = at.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

/// MX-11: "From 30,000 to 300,000 milliseconds, both included, and every one
/// of them is some number's", and "the waits are evenly spread but for the
/// remainder". Of forty times as many numbers as there are waits, spread over
/// all numbers, each wait gets one, and each ten seconds of waits as many as
/// the others within a hundredth.
#[test]
fn mx11_every_wait_is_reached_and_none_is_favoured() -> Result<(), std::num::TryFromIntError> {
    let mut times: BTreeMap<u64, u32> = BTreeMap::new();
    let mut reached = vec![0_u32; usize::try_from(LONGEST_MS + 1)?];
    for at in 1..=40 * (LONGEST_MS - SHORTEST_MS + 1) {
        let wait = check_wait_ms(spread(at));
        assert!(
            (SHORTEST_MS..=LONGEST_MS).contains(&wait),
            "a wait of {wait} ms"
        );
        reached[usize::try_from(wait)?] += 1;
        *times.entry(wait / 10_000).or_default() += 1;
    }
    let missed = (SHORTEST_MS..)
        .zip(&reached[usize::try_from(SHORTEST_MS)?..])
        .find(|(_, count)| **count == 0);
    assert_eq!(missed, None, "a wait no number gives");
    // The longest wait stands alone in its ten seconds.
    times.remove(&(LONGEST_MS / 10_000));
    assert_eq!(times.len(), 27);
    for (tens, count) in times {
        assert!(
            (396_000..=404_000).contains(&count),
            "{count} waits of {tens}0 seconds and more, not some 400,000"
        );
    }
    Ok(())
}
