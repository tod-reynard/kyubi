// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keep lists of video files: which tracks, boxes and bytes survive when a
//! video's metadata is removed.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-60 to AT-64
//! ([D855](../../../../docs/architecture.md#decision-records)). An MP4 or
//! `QuickTime` video is made of the boxes a sound in an MP4 file is made of, so
//! the lists of [`super::audio`] hold for it too, and this file has what
//! pictures add. A box's name is its four bytes read as one big-endian number.
use super::audio::{BoxVerdict, box_verdict, format_known};
#[cfg(verus_only)]
use super::audio::{spec_box_verdict, spec_code, spec_format_known};
use vstd::prelude::*;

verus! {

/// What becomes of one track of a video.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackVerdict {
    /// It is shown or heard: it stays, and each of its boxes is judged.
    Clean,
    /// As `Clean`, and the user is asked, since a player shows another.
    Second,
    /// It goes, and its samples with it.
    Remove,
    /// It stays as it is, and the user is asked.
    Leave,
}

/// AT-60. The tracks that are shown or heard: `soun`, `vide`.
pub open spec fn spec_track_shown(handler: u32) -> bool {
    handler == 0x736f_756e || handler == 0x7669_6465
}

/// AT-60. The tracks that tell of the recording and are never shown: what a
/// camera notes at each moment, such as the place (`meta`, `camm`, `fdsc`),
/// its clock (`tmcd`), and hints for a server that streams the file (`hint`).
pub open spec fn spec_track_told(handler: u32) -> bool {
    handler == 0x6d65_7461 || handler == 0x746d_6364 || handler == 0x6869_6e74 || handler
        == 0x6361_6d6d || handler == 0x6664_7363
}

/// AT-60. The verdict on a track by the kind its handler names, if it has one.
/// `fragments` says that the file lists samples outside its tracks, where a
/// track that goes would leave its own behind, and `unshown` that a player
/// need not show or play it: one of its kind came before, or it is switched off.
pub open spec fn spec_track_verdict(
    handler: Option<u32>,
    fragments: bool,
    unshown: bool,
) -> TrackVerdict {
    match handler {
        Some(kind) => if spec_track_shown(kind) {
            if unshown {
                TrackVerdict::Second
            } else {
                TrackVerdict::Clean
            }
        } else if spec_track_told(kind) && !fragments {
            TrackVerdict::Remove
        } else {
            TrackVerdict::Leave
        },
        None => TrackVerdict::Leave,
    }
}

/// AT-61. The boxes pictures need beside those of a sound: `vmhd`, `stps`.
pub open spec fn spec_video_box_kept(code: u32) -> bool {
    code == 0x766d_6864 || code == 0x7374_7073
}

/// AT-61. The verdict on one box of a video: as in a file that holds a sound
/// alone, but for what pictures add and for `wide`, which is room for nothing.
/// `others` when a track is left as it is.
pub open spec fn spec_video_box_verdict(code: u32, others: bool) -> BoxVerdict {
    if spec_video_box_kept(code) {
        BoxVerdict::Keep
    } else if code == 0x7769_6465 {
        BoxVerdict::Empty
    } else if code == 0x6674_7970 || code == 0x7374_7970 {
        BoxVerdict::Brands
    } else {
        spec_box_verdict(code, others)
    }
}

/// AT-62. The formats of pictures whose description the list below knows.
pub open spec fn spec_picture_format_known(code: u32) -> bool {
    code == 0x6176_6331 || code == 0x6176_6332 || code == 0x6176_6333 || code == 0x6176_6334 || code
        == 0x6876_6331 || code == 0x6865_7631 || code == 0x6476_6831 || code == 0x6476_6865 || code
        == 0x6476_6131 || code == 0x6476_6176 || code == 0x6176_3031 || code == 0x7670_3038 || code
        == 0x7670_3039 || code == 0x6d70_3476 || code == 0x6a70_6567 || code == 0x6d6a_7061 || code
        == 0x6d6a_7062 || code == 0x6170_636e || code == 0x6170_6368 || code == 0x6170_6373 || code
        == 0x6170_636f || code == 0x6170_3468 || code == 0x6170_3478 || code == 0x7332_3633 || code
        == 0x6832_3633
}

/// AT-62. The formats of sound in a video whose description AT-50's list knows:
/// those of AT-50, and the plain ones that cameras write.
pub open spec fn spec_video_sound_known(code: u32) -> bool {
    spec_format_known(code) || code == 0x736f_7774 || code == 0x7477_6f73 || code == 0x6c70_636d
        || code == 0x696e_3234 || code == 0x696e_3332 || code == 0x666c_3332 || code == 0x666c_3634
        || code == 0x7261_7720 || code == 0x756c_6177 || code == 0x616c_6177 || code == 0x2e6d_7033
        || code == 0x7361_6d72 || code == 0x7361_7762
}

/// AT-62. The boxes a description of pictures needs: what a decoder is set up
/// with, the shape, the light, and how a view all round or for two eyes is laid
/// out.
pub open spec fn spec_picture_entry_kept(code: u32) -> bool {
    code == 0x6176_6343 || code == 0x6876_6343 || code == 0x6c68_7643 || code == 0x6476_6343 || code
        == 0x6476_7643 || code == 0x6476_7743 || code == 0x6176_3143 || code == 0x7670_6343 || code
        == 0x6573_6473 || code == 0x6432_3633 || code == 0x7061_7370 || code == 0x636c_6170 || code
        == 0x6669_656c || code == 0x6761_6d61 || code == 0x6274_7274 || code == 0x6d64_6376 || code
        == 0x636c_6c69 || code == 0x536d_446d || code == 0x436f_4c4c || code == 0x616d_7665 || code
        == 0x7374_3364 || code == 0x7376_3364 || code == 0x7665_7875 || code == 0x6866_6f76
}

/// AT-62. Whether `colr` gives its colours as numbers, `nclc` or `nclx`, and
/// not as a profile, which can name who made it and when.
pub open spec fn spec_colours_plain(first: Option<u32>) -> bool {
    first == Some(0x6e63_6c63u32) || first == Some(0x6e63_6c78u32)
}

/// AT-62. The verdict on one box inside an entry that describes pictures;
/// `first` is what the first four bytes of its data say.
pub open spec fn spec_picture_entry_verdict(code: u32, first: Option<u32>) -> BoxVerdict {
    if spec_picture_entry_kept(code) || (code == 0x636f_6c72 && spec_colours_plain(first)) {
        BoxVerdict::Keep
    } else if code == 0x6672_6565 || code == 0x736b_6970 || code == 0 {
        BoxVerdict::Empty
    } else {
        BoxVerdict::Drop
    }
}

/// Whether the byte at `at` is in `part`, which ends before its second number.
pub open spec fn spec_within(part: (u64, u64), at: int) -> bool {
    part.0 <= at < part.1
}

/// Whether the byte at `at` is in one of `parts`.
pub open spec fn spec_in_one(parts: Seq<(u64, u64)>, at: int) -> bool {
    exists|i: int| 0 <= i < parts.len() && spec_within(#[trigger] parts[i], at)
}

/// Whether `parts` are in the order of their beginnings.
pub open spec fn spec_in_order(parts: Seq<(u64, u64)>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < parts.len() ==> (#[trigger] parts[i]).0 <= (#[trigger] parts[j]).0
}

/// AT-63. Whether `parts` are in the order of their beginnings and no byte is
/// in two of them.
pub open spec fn spec_apart(parts: Seq<(u64, u64)>) -> bool {
    &&& spec_in_order(parts)
    &&& forall|i: int, j: int, at: int|
        0 <= i < j < parts.len() ==> !(#[trigger] spec_within(parts[i], at)
            && #[trigger] spec_within(parts[j], at))
}

/// AT-63. Whether each of `parts` lies in one of `boxes` whole.
pub open spec fn spec_inside(parts: Seq<(u64, u64)>, boxes: Seq<(u64, u64)>) -> bool {
    forall|i: int| 0 <= i < parts.len() ==> spec_in_one_whole(#[trigger] parts[i], boxes)
}

/// AT-63. Whether `part` lies in one of `boxes` whole.
pub open spec fn spec_in_one_whole(part: (u64, u64), boxes: Seq<(u64, u64)>) -> bool {
    exists|j: int| 0 <= j < boxes.len() && (#[trigger] boxes[j]).0 <= part.0 && part.1 <= boxes[j].1
}

/// AT-64. How many bytes one moment of plain sound takes in a file that does
/// not say so: the width its format names or, for three of them, the width
/// `bits` says, for each of `channels`. 0 for a format that is not plain.
pub open spec fn spec_plain_frame(format: u32, channels: u16, bits: u16) -> int {
    let width = if format == 0x756c_6177 || format == 0x616c_6177 {
        8
    } else if format == 0x696e_3234 {
        24
    } else if format == 0x696e_3332 || format == 0x666c_3332 {
        32
    } else if format == 0x666c_3634 {
        64
    } else if format == 0x736f_7774 || format == 0x7477_6f73 || format == 0x7261_7720 || format
        == 0x6c70_636d {
        bits as int
    } else {
        0
    };
    channels * ((width + 7) / 8)
}

/// AT-64. The bytes `count` samples of sound take: `each` as the table says, or
/// more where the description packs `packed` samples in `frame` bytes or the
/// format takes `plain` bytes a sample. Older files say one byte in the table
/// for a sample of any width, so where nothing else says more that length is
/// not known.
pub open spec fn spec_sound_len(
    count: u32,
    each: u32,
    packed: u32,
    frame: u32,
    plain: u32,
) -> Option<int> {
    let listed = count * each;
    let described = if packed == 0 {
        0
    } else {
        (count + packed - 1) / (packed as int) * frame
    };
    let wide = count * plain;
    if each <= 1 && (packed == 0 || frame == 0) && plain == 0 {
        None
    } else if listed >= described && listed >= wide {
        Some(listed)
    } else if described >= wide {
        Some(described)
    } else {
        Some(wide)
    }
}

/// AT-65. The brands that name a version of the format and no maker.
pub open spec fn spec_brand_known(code: u32) -> bool {
    code == 0x6973_6f6d || (0x6973_6f32 <= code <= 0x6973_6f39) || (0x6973_6f61 <= code
        <= 0x6973_6f63) || code == 0x6d70_3431 || code == 0x6d70_3432 || code == 0x6176_6331 || code
        == 0x7174_2020 || code == 0x4d34_5620 || code == 0x4d34_4120 || (0x3367_7034 <= code
        <= 0x3367_7039) || (0x3367_3261 <= code <= 0x3367_3263) || code == 0x6461_7368 || code
        == 0x6d73_6468 || code == 0x6d73_6978 || code == 0x636d_6663 || code == 0x636d_6632 || code
        == 0x6462_7931 || code == 0
}

/// AT-66. Whether a track holds pictures that its edit list does not show: more
/// than a tenth of a second before the first edit begins, or behind them all.
/// In `media` of `scale` a second it lasts, its first picture is shown at
/// `start` and the first edit begins at `first`, and the edits last `shown` of
/// `movie` a second, 0 where the list says no length.
pub open spec fn spec_hidden_pictures(
    media: u64,
    scale: u32,
    start: u64,
    first: u64,
    shown: u64,
    movie: u32,
) -> bool {
    (first - start) * 10 > scale || (shown != 0 && media * movie * 10 > shown * scale * 10 + scale
        * movie)
}

/// AT-67. Whether an edit that begins at `next` begins no earlier than the one
/// before it ends, which began at `from` and lasts `lasts` of `movie` a second,
/// but for one unit of rounding.
pub open spec fn spec_edit_follows(
    from: u64,
    lasts: u64,
    next: u64,
    scale: u32,
    movie: u32,
) -> bool {
    lasts != 0 && from * movie + lasts * scale <= next * movie + scale + movie
}

/// Decides what becomes of a track of a video, by the kind its handler names;
/// `fragments` when the file has samples that no track lists, `unshown` when it
/// is not the first of its kind or says that it is switched off.
///
/// AT-60: pictures and sound stay and are cleaned, and the user is asked about
/// those that a player need not show or play, such as a microphone recorded
/// apart. `meta`, `tmcd`, `hint`, `camm`, `fdsc` go: a phone writes the place
/// there, second by second. Any other kind, subtitles and chapters among them,
/// may be something the user sees, so it stays whole and they are asked, as
/// they are of a track without a handler. No precondition, never panics.
pub fn track_verdict(handler: Option<u32>, fragments: bool, unshown: bool) -> (r: TrackVerdict)
    ensures
        r == spec_track_verdict(handler, fragments, unshown),
{
    match handler {
        Some(0x736f_756e | 0x7669_6465) => if unshown {
            TrackVerdict::Second
        } else {
            TrackVerdict::Clean
        },
        Some(0x6d65_7461 | 0x746d_6364 | 0x6869_6e74 | 0x6361_6d6d | 0x6664_7363) => if fragments {
            TrackVerdict::Leave
        } else {
            TrackVerdict::Remove
        },
        _ => TrackVerdict::Leave,
    }
}

/// Decides what becomes of a box of a video, by its name; `others` when the
/// file has a track that is left as it is.
///
/// AT-61: `udta`, `meta`, `uuid` and any name no list holds go, and `tref`
/// where nothing is left that another track may point at. No precondition,
/// never panics.
pub fn video_box_verdict(code: u32, others: bool) -> (r: BoxVerdict)
    ensures
        r == spec_video_box_verdict(code, others),
{
    match code {
        0x766d_6864 | 0x7374_7073 => BoxVerdict::Keep,
        0x7769_6465 => BoxVerdict::Empty,
        0x6674_7970 | 0x7374_7970 => BoxVerdict::Brands,
        _ => box_verdict(code, others),
    }
}

/// Whether the list here knows the format an entry that describes pictures
/// names.
///
/// AT-62: an entry of another format can need a box no list holds, so it is
/// left whole and the user is asked. No precondition, never panics.
pub fn picture_format_known(code: u32) -> (r: bool)
    ensures
        r == spec_picture_format_known(code),
{
    matches!(code, 0x6176_6331
        | 0x6176_6332
        | 0x6176_6333
        | 0x6176_6334
        | 0x6876_6331
        | 0x6865_7631
        | 0x6476_6831
        | 0x6476_6865
        | 0x6476_6131
        | 0x6476_6176
        | 0x6176_3031
        | 0x7670_3038
        | 0x7670_3039
        | 0x6d70_3476
        | 0x6a70_6567
        | 0x6d6a_7061
        | 0x6d6a_7062
        | 0x6170_636e
        | 0x6170_6368
        | 0x6170_6373
        | 0x6170_636f
        | 0x6170_3468
        | 0x6170_3478
        | 0x7332_3633
        | 0x6832_3633)
}

/// Whether AT-50's list knows the format an entry names that describes the
/// sound of a video.
///
/// AT-62: as [`picture_format_known`]. No precondition, never panics.
pub fn video_sound_known(code: u32) -> (r: bool)
    ensures
        r == spec_video_sound_known(code),
{
    format_known(code)
        || matches!(code, 0x736f_7774
        | 0x7477_6f73
        | 0x6c70_636d
        | 0x696e_3234
        | 0x696e_3332
        | 0x666c_3332
        | 0x666c_3634
        | 0x7261_7720
        | 0x756c_6177
        | 0x616c_6177
        | 0x2e6d_7033
        | 0x7361_6d72
        | 0x7361_7762)
}

/// Decides what becomes of a box inside an entry that describes pictures, by
/// its name and the first four bytes of its data.
///
/// AT-62: the answer is only ever `Keep`, `Empty` or `Drop`. A `colr` stays
/// when it says `nclc` or `nclx`. No precondition, never panics.
pub fn picture_entry_verdict(code: u32, first: Option<u32>) -> (r: BoxVerdict)
    ensures
        r == spec_picture_entry_verdict(code, first),
{
    match code {
        0x6176_6343
        | 0x6876_6343
        | 0x6c68_7643
        | 0x6476_6343
        | 0x6476_7643
        | 0x6476_7743
        | 0x6176_3143
        | 0x7670_6343
        | 0x6573_6473
        | 0x6432_3633
        | 0x7061_7370
        | 0x636c_6170
        | 0x6669_656c
        | 0x6761_6d61
        | 0x6274_7274
        | 0x6d64_6376
        | 0x636c_6c69
        | 0x536d_446d
        | 0x436f_4c4c
        | 0x616d_7665
        | 0x7374_3364
        | 0x7376_3364
        | 0x7665_7875
        | 0x6866_6f76 => BoxVerdict::Keep,
        0x636f_6c72 => match first {
            Some(0x6e63_6c63 | 0x6e63_6c78) => BoxVerdict::Keep,
            _ => BoxVerdict::Drop,
        },
        0x6672_6565 | 0x736b_6970 | 0 => BoxVerdict::Empty,
        _ => BoxVerdict::Drop,
    }
}

/// Whether `parts`, each given by its first byte and the one behind its last,
/// are in the order of their beginnings and share no byte.
///
/// AT-63: asked of the samples of every track, those of one that goes among
/// them. Where two share a byte, a table was read wrongly or the file is an odd
/// one, so nothing is written over and the user is asked. No precondition,
/// never panics.
pub fn apart(parts: &[(u64, u64)]) -> (r: bool)
    ensures
        r <==> spec_apart(parts@),
{
    let mut end = 0;
    let mut last = 0;
    let ghost mut longest = 0;
    let mut i = 0;
    while i < parts.len()
        invariant
            i <= parts.len(),
            spec_apart(parts@.take(i as int)),
            i == 0 ==> last == 0,
            i > 0 ==> last == parts@[i - 1].0,
            // Where all that was seen ends, and the part that ends there.
            forall|j: int|
                0 <= j < i ==> (#[trigger] parts@[j]).1 <= end || parts@[j].0 >= parts@[j].1,
            end > 0 ==> 0 <= longest < i && parts@[longest].1 == end && parts@[longest].0 < end,
        decreases parts.len() - i,
    {
        let (from, to) = parts[i];
        if from < last {
            proof {
                assert(parts@[i - 1].0 > parts@[i as int].0);
            }
            return false;
        }
        proof {
            assert forall|j: int| 0 <= j < i implies (#[trigger] parts@[j]).0 <= from by {
                let seen = parts@.take(i as int);
                assert(seen[j] == parts@[j] && seen[i - 1] == parts@[i - 1]);
                assert(seen[j].0 <= seen[i - 1].0);
            }
        }
        if from < to {
            if from < end {
                proof {
                    assert(spec_within(parts@[longest], from as int));
                    assert(spec_within(parts@[i as int], from as int));
                }
                return false;
            }
            end = to;
        }
        last = from;
        proof {
            let old_seen = parts@.take(i as int);
            let seen = parts@.take(i + 1);
            assert forall|j: int, k: int| 0 <= j < k < seen.len() implies (#[trigger] seen[j]).0
                <= (#[trigger] seen[k]).0 by {
                if k < i {
                    assert(old_seen[j].0 <= old_seen[k].0);
                }
            }
            assert forall|j: int, k: int, at: int| 0 <= j < k < seen.len() implies !(
            #[trigger] spec_within(seen[j], at) && #[trigger] spec_within(seen[k], at)) by {
                if k < i {
                    assert(old_seen[j] == seen[j] && old_seen[k] == seen[k]);
                    assert(!(spec_within(old_seen[j], at) && spec_within(old_seen[k], at)));
                } else {
                    assert(seen[j] == parts@[j]);
                }
            }
            if from < to {
                longest = i as int;
            }
        }
        i += 1;
    }
    proof {
        assert(parts@.take(parts@.len() as int) =~= parts@);
    }
    true
}

/// Whether each of `parts` lies in one of `boxes` whole, both given as
/// [`apart`] takes them.
///
/// AT-63: `parts` are the samples that stay and `boxes` the data of every
/// `mdat`. A sample elsewhere could stand in a box that goes, so then the file
/// is left as it is. No precondition, never panics.
pub fn inside(parts: &[(u64, u64)], boxes: &[(u64, u64)]) -> (r: bool)
    ensures
        r <==> spec_inside(parts@, boxes@),
{
    let mut i = 0;
    while i < parts.len()
        invariant
            i <= parts.len(),
            forall|k: int| 0 <= k < i ==> spec_in_one_whole(#[trigger] parts@[k], boxes@),
        decreases parts.len() - i,
    {
        let (from, to) = parts[i];
        let mut found = false;
        let mut j = 0;
        while j < boxes.len() && !found
            invariant
                j <= boxes.len(),
                parts@[i as int] == (from, to),
                found ==> spec_in_one_whole((from, to), boxes@),
                !found ==> forall|k: int|
                    0 <= k < j ==> !((#[trigger] boxes@[k]).0 <= from && to <= boxes@[k].1),
            decreases boxes.len() - j,
        {
            let (start, end) = boxes[j];
            if start <= from && to <= end {
                proof {
                    assert(boxes@[j as int].0 <= from);
                }
                found = true;
            }
            j += 1;
        }
        if !found {
            proof {
                assert(!spec_in_one_whole(parts@[i as int], boxes@));
            }
            return false;
        }
        i += 1;
    }
    true
}

/// How many bytes one moment of plain sound takes, over all its channels; 0 for
/// a format that is not plain.
///
/// AT-64: `ulaw`, `alaw` take one byte, `in24` three, `in32`, `fl32` four,
/// `fl64` eight, and `sowt`, `twos`, `raw ` what `bits` says. No precondition,
/// never panics.
pub fn plain_frame(format: u32, channels: u16, bits: u16) -> (r: u32)
    ensures
        r == spec_plain_frame(format, channels, bits),
{
    let bytes: u32 = match format {
        0x756c_6177 | 0x616c_6177 => 1,
        0x696e_3234 => 3,
        0x696e_3332 | 0x666c_3332 => 4,
        0x666c_3634 => 8,
        0x736f_7774 | 0x7477_6f73 | 0x7261_7720 | 0x6c70_636d => {
            let whole = u32::from(bits / 8);
            if whole * 8 < u32::from(bits) {
                whole + 1
            } else {
                whole
            }
        },
        _ => 0,
    };
    proof {
        assert(channels * bytes <= 0xffff * 0x2000) by (nonlinear_arith)
            requires
                0 <= channels <= 0xffff,
                0 <= bytes <= 0x2000,
        ;
    }
    u32::from(channels) * bytes
}

/// How many bytes `count` samples of sound take, whose table gives all of them
/// the length `each`, whose description packs `packed` of them in `frame` bytes,
/// and whose format takes `plain` bytes a sample ([`plain_frame`]); 0 where one
/// of these says nothing.
///
/// AT-64: the longest of all, so that no sound is taken for something left
/// over, and `None` where the table says one byte and nothing else says more, as
/// in old files of a packed format. No precondition, never panics.
pub fn sound_len(count: u32, each: u32, packed: u32, frame: u32, plain: u32) -> (r: Option<u64>)
    ensures
        r matches Some(len) ==> spec_sound_len(count, each, packed, frame, plain) == Some(
            len as int,
        ),
        r is None ==> spec_sound_len(count, each, packed, frame, plain) is None,
{
    if each <= 1 && (packed == 0 || frame == 0) && plain == 0 {
        return None;
    }
    proof {
        lemma_product(count, each);
        lemma_product(count, plain);
    }
    let listed = u64::from(count) * u64::from(each);
    let wide = u64::from(count) * u64::from(plain);
    let described = if packed == 0 {
        0
    } else {
        let frames = (u64::from(count) + u64::from(packed) - 1) / u64::from(packed);
        proof {
            let sum = count + packed - 1;
            assert(0 <= sum / (packed as int) <= count) by (nonlinear_arith)
                requires
                    sum == count + packed - 1,
                    packed >= 1,
                    count >= 0,
            ;
            lemma_product(frames as u32, frame);
        }
        frames * u64::from(frame)
    };
    Some(
        if listed >= described && listed >= wide {
            listed
        } else if described >= wide {
            described
        } else {
            wide
        },
    )
}

/// The product of two numbers of 32 bits fits in 64.
proof fn lemma_product(a: u32, b: u32)
    ensures
        0 <= a * b <= 0xffff_ffff * 0xffff_ffff,
{
    assert(0 <= a * b <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
        requires
            0 <= a <= 0xffff_ffff,
            0 <= b <= 0xffff_ffff,
    ;
}

/// The product of a number of 64 bits and one of 32 leaves room in 128.
proof fn lemma_wide_product(a: u64, b: u32)
    ensures
        0 <= a * b <= 0xffff_ffff_ffff_ffff * 0xffff_ffff,
{
    assert(0 <= a * b <= 0xffff_ffff_ffff_ffff * 0xffff_ffff) by (nonlinear_arith)
        requires
            0 <= a <= 0xffff_ffff_ffff_ffff,
            0 <= b <= 0xffff_ffff,
    ;
}

/// Whether a brand in a file's first box names a version of the format.
///
/// AT-65: `isom`, `iso2` to `iso9`, `isoa` to `isoc`, `mp41`, `mp42`, `avc1`,
/// `qt  `, `M4V `, `M4A `, `3gp4` to `3gp9`, `3g2a` to `3g2c`, `dash`, `msdh`,
/// `msix`, `cmfc`, `cmf2`, `dby1`, and the empty one. Any other can be the mark
/// of a maker and goes. No precondition, never panics.
pub fn brand_known(code: u32) -> (r: bool)
    ensures
        r == spec_brand_known(code),
{
    matches!(code, 0x6973_6f6d
        | 0x6973_6f32..=0x6973_6f39
        | 0x6973_6f61..=0x6973_6f63
        | 0x6d70_3431
        | 0x6d70_3432
        | 0x6176_6331
        | 0x7174_2020
        | 0x4d34_5620
        | 0x4d34_4120
        | 0x3367_7034..=0x3367_7039
        | 0x3367_3261..=0x3367_3263
        | 0x6461_7368
        | 0x6d73_6468
        | 0x6d73_6978
        | 0x636d_6663
        | 0x636d_6632
        | 0x6462_7931
        | 0)
}

/// Whether a track holds pictures that its edit list does not show.
///
/// AT-66: a video cut without encoding it again begins at a picture that can
/// stand alone, up to some seconds before the cut, and an edit list hides what
/// lies between. No precondition, never panics.
pub fn hidden_pictures(
    media: u64,
    scale: u32,
    start: u64,
    first: u64,
    shown: u64,
    movie: u32,
) -> (r: bool)
    ensures
        r == spec_hidden_pictures(media, scale, start, first, shown, movie),
{
    if first > start && u128::from(first - start) * 10 > u128::from(scale) {
        return true;
    }
    if shown == 0 {
        return false;
    }
    proof {
        lemma_wide_product(media, movie);
        lemma_wide_product(shown, scale);
        lemma_product(scale, movie);
    }
    u128::from(media) * u128::from(movie) * 10 > u128::from(shown) * u128::from(scale) * 10
        + u128::from(scale) * u128::from(movie)
}

/// Whether an edit begins where the one before it ends, or later.
///
/// AT-67: edits that show a part twice last longer together than what they
/// show, so their sum would hide what they leave out. One without a length
/// (`lasts` 0) ends nowhere that is known. No precondition, never panics.
pub fn edit_follows(from: u64, lasts: u64, next: u64, scale: u32, movie: u32) -> (r: bool)
    ensures
        r == spec_edit_follows(from, lasts, next, scale, movie),
{
    proof {
        lemma_wide_product(from, movie);
        lemma_wide_product(lasts, scale);
        lemma_wide_product(next, movie);
    }
    lasts != 0 && u128::from(from) * u128::from(movie) + u128::from(lasts) * u128::from(scale)
        <= u128::from(next) * u128::from(movie) + u128::from(scale) + u128::from(movie)
}

/// The parts of `held` that are in none of `named`, each given by its first
/// byte and the one behind its last; `None` when `named` is not in the order
/// of its beginnings.
///
/// AT-63: `held` is the data of an `mdat` box and `named` are the places of the
/// samples that stay. What this gives is what a track that went left behind, or
/// an editor before, and all of it is written over. No precondition, never
/// panics.
pub fn unnamed_parts(held: (u64, u64), named: &[(u64, u64)]) -> (r: Option<Vec<(u64, u64)>>)
    ensures
        r is Some <==> spec_in_order(named@),
        r matches Some(parts) ==> {
            // Every byte of the box is in a sample or in a part, never in both.
            &&& forall|at: int| #[trigger]
                spec_in_one(parts@, at) <==> spec_within(held, at) && !spec_in_one(named@, at)
            &&& forall|i: int| 0 <= i < parts@.len() ==> (#[trigger] parts@[i]).0 < parts@[i].1
            &&& spec_in_order(parts@)
        },
{
    let mut parts: Vec<(u64, u64)> = Vec::new();
    let mut at = held.0;
    let mut last = 0;
    let mut i = 0;
    while i < named.len()
        invariant
            i <= named.len(),
            held.0 <= at,
            spec_in_order(named@.take(i as int)),
            i == 0 ==> last == 0,
            i > 0 ==> last == named@[i - 1].0,
            forall|j: int| 0 <= j < i ==> (#[trigger] named@[j]).1 <= at,
            // From the last beginning on, all that was passed is in a sample.
            forall|x: int|
                last <= x < at && held.0 <= x ==> #[trigger] spec_in_one(named@.take(i as int), x),
            forall|x: int| #[trigger]
                spec_in_one(parts@, x) <==> spec_within(held, x) && x < at && !spec_in_one(
                    named@.take(i as int),
                    x,
                ),
            forall|k: int|
                0 <= k < parts@.len() ==> (#[trigger] parts@[k]).0 < parts@[k].1 && parts@[k].1
                    <= at,
            spec_in_order(parts@),
        decreases named.len() - i,
    {
        let (from, to) = named[i];
        if from < last {
            proof {
                assert(named@[i - 1].0 > named@[i as int].0);
            }
            return None;
        }
        let ghost before = parts@;
        let ghost was = at;
        let end = if from < held.1 {
            from
        } else {
            held.1
        };
        if at < end {
            parts.push((at, end));
        }
        if at < from {
            at = from;
        }
        if at < to {
            at = to;
        }
        last = from;
        proof {
            let old_named = named@.take(i as int);
            let new_named = named@.take(i + 1);
            assert(new_named =~= old_named.push((from, to)));
            assert forall|j: int, k: int| 0 <= j < k < new_named.len() implies (
            #[trigger] new_named[j]).0 <= (#[trigger] new_named[k]).0 by {
                assert(new_named[j] == old_named[j]);
                if k == i {
                    assert(old_named[j].0 <= old_named[i - 1].0);
                } else {
                    assert(new_named[k] == old_named[k]);
                }
            }
            assert forall|x: int|
                spec_in_one(new_named, x) == (spec_in_one(old_named, x) || spec_within(
                    (from, to),
                    x,
                )) by {
                lemma_in_one_push(old_named, (from, to), x);
            }
            assert forall|x: int| from <= x < at && held.0 <= x implies #[trigger] spec_in_one(
                new_named,
                x,
            ) by {
                lemma_in_one_push(old_named, (from, to), x);
                if x < was {
                    assert(spec_in_one(old_named, x));
                }
            }
            assert forall|x: int| spec_in_one(old_named, x) implies x < was by {
                let j = choose|j: int|
                    0 <= j < old_named.len() && spec_within(#[trigger] old_named[j], x);
                assert(old_named[j] == named@[j]);
            }
            assert forall|x: int| #[trigger]
                spec_in_one(parts@, x) <==> spec_within(held, x) && x < at && !spec_in_one(
                    new_named,
                    x,
                ) by {
                if was < end {
                    lemma_in_one_push(before, (was, end), x);
                }
                lemma_in_one_push(old_named, (from, to), x);
                assert(spec_in_one(before, x) <==> spec_within(held, x) && x < was && !spec_in_one(
                    old_named,
                    x,
                ));
            }
        }
        i += 1;
    }
    proof {
        assert(named@.take(named@.len() as int) =~= named@);
    }
    let ghost before = parts@;
    if at < held.1 {
        parts.push((at, held.1));
    }
    proof {
        assert forall|x: int| spec_in_one(named@, x) implies x < at by {
            let j = choose|j: int| 0 <= j < named@.len() && spec_within(#[trigger] named@[j], x);
        }
        assert forall|x: int| #[trigger]
            spec_in_one(parts@, x) <==> spec_within(held, x) && !spec_in_one(named@, x) by {
            if at < held.1 {
                lemma_in_one_push(before, (at, held.1), x);
            }
            assert(spec_in_one(before, x) <==> spec_within(held, x) && x < at && !spec_in_one(
                named@,
                x,
            ));
        }
    }
    Some(parts)
}

/// A byte is in one of the parts of a longer list when it is in one of the
/// shorter or in the last.
proof fn lemma_in_one_push(parts: Seq<(u64, u64)>, last: (u64, u64), at: int)
    ensures
        spec_in_one(parts.push(last), at) <==> spec_in_one(parts, at) || spec_within(last, at),
{
    let longer = parts.push(last);
    if spec_in_one(parts, at) {
        let i = choose|i: int| 0 <= i < parts.len() && spec_within(#[trigger] parts[i], at);
        assert(spec_within(longer[i], at));
    }
    if spec_within(last, at) {
        assert(spec_within(longer[parts.len() as int], at));
    }
    if spec_in_one(longer, at) {
        let i = choose|i: int| 0 <= i < longer.len() && spec_within(#[trigger] longer[i], at);
        if i < parts.len() {
            assert(spec_within(parts[i], at));
        }
    }
}

/// AT-60 to AT-62, in values: the names as the formats write them, and those
/// that hold what a camera or an editor writes about a video.
pub proof fn lemma_at62_names_in_values()
    ensures
// soun as a track

        spec_code(seq![0x73u8, 0x6fu8, 0x75u8, 0x6eu8]) == 0x736f_756e && spec_track_verdict(
            Some(0x736f_756eu32),
            false,
            false,
        ) is Clean && spec_track_verdict(Some(0x736f_756eu32), true, false) is Clean,
        // vide as a track
        spec_code(seq![0x76u8, 0x69u8, 0x64u8, 0x65u8]) == 0x7669_6465 && spec_track_verdict(
            Some(0x7669_6465u32),
            false,
            false,
        ) is Clean && spec_track_verdict(Some(0x7669_6465u32), true, false) is Clean,
        // meta as a track
        spec_code(seq![0x6du8, 0x65u8, 0x74u8, 0x61u8]) == 0x6d65_7461 && spec_track_verdict(
            Some(0x6d65_7461u32),
            false,
            false,
        ) is Remove && spec_track_verdict(Some(0x6d65_7461u32), true, false) is Leave,
        // tmcd as a track
        spec_code(seq![0x74u8, 0x6du8, 0x63u8, 0x64u8]) == 0x746d_6364 && spec_track_verdict(
            Some(0x746d_6364u32),
            false,
            false,
        ) is Remove && spec_track_verdict(Some(0x746d_6364u32), true, false) is Leave,
        // hint as a track
        spec_code(seq![0x68u8, 0x69u8, 0x6eu8, 0x74u8]) == 0x6869_6e74 && spec_track_verdict(
            Some(0x6869_6e74u32),
            false,
            false,
        ) is Remove && spec_track_verdict(Some(0x6869_6e74u32), true, false) is Leave,
        // camm as a track
        spec_code(seq![0x63u8, 0x61u8, 0x6du8, 0x6du8]) == 0x6361_6d6d && spec_track_verdict(
            Some(0x6361_6d6du32),
            false,
            false,
        ) is Remove && spec_track_verdict(Some(0x6361_6d6du32), true, false) is Leave,
        // fdsc as a track
        spec_code(seq![0x66u8, 0x64u8, 0x73u8, 0x63u8]) == 0x6664_7363 && spec_track_verdict(
            Some(0x6664_7363u32),
            false,
            false,
        ) is Remove && spec_track_verdict(Some(0x6664_7363u32), true, false) is Leave,
        // text as a track
        spec_code(seq![0x74u8, 0x65u8, 0x78u8, 0x74u8]) == 0x7465_7874 && spec_track_verdict(
            Some(0x7465_7874u32),
            false,
            false,
        ) is Leave,
        // sbtl as a track
        spec_code(seq![0x73u8, 0x62u8, 0x74u8, 0x6cu8]) == 0x7362_746c && spec_track_verdict(
            Some(0x7362_746cu32),
            false,
            false,
        ) is Leave,
        // subt as a track
        spec_code(seq![0x73u8, 0x75u8, 0x62u8, 0x74u8]) == 0x7375_6274 && spec_track_verdict(
            Some(0x7375_6274u32),
            false,
            false,
        ) is Leave,
        // clcp as a track
        spec_code(seq![0x63u8, 0x6cu8, 0x63u8, 0x70u8]) == 0x636c_6370 && spec_track_verdict(
            Some(0x636c_6370u32),
            false,
            false,
        ) is Leave,
        // mdir as a track
        spec_code(seq![0x6du8, 0x64u8, 0x69u8, 0x72u8]) == 0x6d64_6972 && spec_track_verdict(
            Some(0x6d64_6972u32),
            false,
            false,
        ) is Leave,
        // vmhd
        spec_code(seq![0x76u8, 0x6du8, 0x68u8, 0x64u8]) == 0x766d_6864 && spec_video_box_verdict(
            0x766d_6864,
            false,
        ) is Keep,
        // stps
        spec_code(seq![0x73u8, 0x74u8, 0x70u8, 0x73u8]) == 0x7374_7073 && spec_video_box_verdict(
            0x7374_7073,
            false,
        ) is Keep,
        // mdat
        spec_code(seq![0x6du8, 0x64u8, 0x61u8, 0x74u8]) == 0x6d64_6174 && spec_video_box_verdict(
            0x6d64_6174,
            false,
        ) is Keep,
        // stss
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x73u8]) == 0x7374_7373 && spec_video_box_verdict(
            0x7374_7373,
            false,
        ) is Keep,
        // ctts
        spec_code(seq![0x63u8, 0x74u8, 0x74u8, 0x73u8]) == 0x6374_7473 && spec_video_box_verdict(
            0x6374_7473,
            false,
        ) is Keep,
        // elst
        spec_code(seq![0x65u8, 0x6cu8, 0x73u8, 0x74u8]) == 0x656c_7374 && spec_video_box_verdict(
            0x656c_7374,
            false,
        ) is Keep,
        // smhd
        spec_code(seq![0x73u8, 0x6du8, 0x68u8, 0x64u8]) == 0x736d_6864 && spec_video_box_verdict(
            0x736d_6864,
            false,
        ) is Keep,
        // co64
        spec_code(seq![0x63u8, 0x6fu8, 0x36u8, 0x34u8]) == 0x636f_3634 && spec_video_box_verdict(
            0x636f_3634,
            false,
        ) is Keep,
        // moov
        spec_code(seq![0x6du8, 0x6fu8, 0x6fu8, 0x76u8]) == 0x6d6f_6f76 && spec_video_box_verdict(
            0x6d6f_6f76,
            false,
        ) is Enter,
        // trak
        spec_code(seq![0x74u8, 0x72u8, 0x61u8, 0x6bu8]) == 0x7472_616b && spec_video_box_verdict(
            0x7472_616b,
            false,
        ) is Enter,
        // mdia
        spec_code(seq![0x6du8, 0x64u8, 0x69u8, 0x61u8]) == 0x6d64_6961 && spec_video_box_verdict(
            0x6d64_6961,
            false,
        ) is Enter,
        // minf
        spec_code(seq![0x6du8, 0x69u8, 0x6eu8, 0x66u8]) == 0x6d69_6e66 && spec_video_box_verdict(
            0x6d69_6e66,
            false,
        ) is Enter,
        // stbl
        spec_code(seq![0x73u8, 0x74u8, 0x62u8, 0x6cu8]) == 0x7374_626c && spec_video_box_verdict(
            0x7374_626c,
            false,
        ) is Enter,
        // edts
        spec_code(seq![0x65u8, 0x64u8, 0x74u8, 0x73u8]) == 0x6564_7473 && spec_video_box_verdict(
            0x6564_7473,
            false,
        ) is Enter,
        // mvhd
        spec_code(seq![0x6du8, 0x76u8, 0x68u8, 0x64u8]) == 0x6d76_6864 && spec_video_box_verdict(
            0x6d76_6864,
            false,
        ) is Movie,
        // tkhd
        spec_code(seq![0x74u8, 0x6bu8, 0x68u8, 0x64u8]) == 0x746b_6864 && spec_video_box_verdict(
            0x746b_6864,
            false,
        ) is Times,
        // mdhd
        spec_code(seq![0x6du8, 0x64u8, 0x68u8, 0x64u8]) == 0x6d64_6864 && spec_video_box_verdict(
            0x6d64_6864,
            false,
        ) is Media,
        // hdlr
        spec_code(seq![0x68u8, 0x64u8, 0x6cu8, 0x72u8]) == 0x6864_6c72 && spec_video_box_verdict(
            0x6864_6c72,
            false,
        ) is Handler,
        // dref
        spec_code(seq![0x64u8, 0x72u8, 0x65u8, 0x66u8]) == 0x6472_6566 && spec_video_box_verdict(
            0x6472_6566,
            false,
        ) is References,
        // stsd
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x64u8]) == 0x7374_7364 && spec_video_box_verdict(
            0x7374_7364,
            false,
        ) is Samples,
        // wide
        spec_code(seq![0x77u8, 0x69u8, 0x64u8, 0x65u8]) == 0x7769_6465 && spec_video_box_verdict(
            0x7769_6465,
            false,
        ) is Empty,
        // free
        spec_code(seq![0x66u8, 0x72u8, 0x65u8, 0x65u8]) == 0x6672_6565 && spec_video_box_verdict(
            0x6672_6565,
            false,
        ) is Empty,
        // udta
        spec_code(seq![0x75u8, 0x64u8, 0x74u8, 0x61u8]) == 0x7564_7461 && spec_video_box_verdict(
            0x7564_7461,
            false,
        ) is Drop,
        // meta
        spec_code(seq![0x6du8, 0x65u8, 0x74u8, 0x61u8]) == 0x6d65_7461 && spec_video_box_verdict(
            0x6d65_7461,
            false,
        ) is Drop,
        // uuid
        spec_code(seq![0x75u8, 0x75u8, 0x69u8, 0x64u8]) == 0x7575_6964 && spec_video_box_verdict(
            0x7575_6964,
            false,
        ) is Drop,
        // tref
        spec_code(seq![0x74u8, 0x72u8, 0x65u8, 0x66u8]) == 0x7472_6566 && spec_video_box_verdict(
            0x7472_6566,
            false,
        ) is Drop,
        spec_video_box_verdict(0x7472_6566, true) is Keep,
        spec_video_box_verdict(0x7564_7461, true) is Drop,
        // tapt
        spec_code(seq![0x74u8, 0x61u8, 0x70u8, 0x74u8]) == 0x7461_7074 && spec_video_box_verdict(
            0x7461_7074,
            false,
        ) is Drop,
        // load
        spec_code(seq![0x6cu8, 0x6fu8, 0x61u8, 0x64u8]) == 0x6c6f_6164 && spec_video_box_verdict(
            0x6c6f_6164,
            false,
        ) is Drop,
        // ilst
        spec_code(seq![0x69u8, 0x6cu8, 0x73u8, 0x74u8]) == 0x696c_7374 && spec_video_box_verdict(
            0x696c_7374,
            false,
        ) is Drop,
        // iods
        spec_code(seq![0x69u8, 0x6fu8, 0x64u8, 0x73u8]) == 0x696f_6473 && spec_video_box_verdict(
            0x696f_6473,
            false,
        ) is Drop,
        // gmhd
        spec_code(seq![0x67u8, 0x6du8, 0x68u8, 0x64u8]) == 0x676d_6864 && spec_video_box_verdict(
            0x676d_6864,
            false,
        ) is Drop,
        // avc1 as a format
        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x31u8]) == 0x6176_6331 && spec_picture_format_known(
            0x6176_6331,
        ),
        // avc2 as a format
        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x32u8]) == 0x6176_6332 && spec_picture_format_known(
            0x6176_6332,
        ),
        // avc3 as a format
        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x33u8]) == 0x6176_6333 && spec_picture_format_known(
            0x6176_6333,
        ),
        // avc4 as a format
        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x34u8]) == 0x6176_6334 && spec_picture_format_known(
            0x6176_6334,
        ),
        // hvc1 as a format
        spec_code(seq![0x68u8, 0x76u8, 0x63u8, 0x31u8]) == 0x6876_6331 && spec_picture_format_known(
            0x6876_6331,
        ),
        // hev1 as a format
        spec_code(seq![0x68u8, 0x65u8, 0x76u8, 0x31u8]) == 0x6865_7631 && spec_picture_format_known(
            0x6865_7631,
        ),
        // dvh1 as a format
        spec_code(seq![0x64u8, 0x76u8, 0x68u8, 0x31u8]) == 0x6476_6831 && spec_picture_format_known(
            0x6476_6831,
        ),
        // dvhe as a format
        spec_code(seq![0x64u8, 0x76u8, 0x68u8, 0x65u8]) == 0x6476_6865 && spec_picture_format_known(
            0x6476_6865,
        ),
        // dva1 as a format
        spec_code(seq![0x64u8, 0x76u8, 0x61u8, 0x31u8]) == 0x6476_6131 && spec_picture_format_known(
            0x6476_6131,
        ),
        // dvav as a format
        spec_code(seq![0x64u8, 0x76u8, 0x61u8, 0x76u8]) == 0x6476_6176 && spec_picture_format_known(
            0x6476_6176,
        ),
        // av01 as a format
        spec_code(seq![0x61u8, 0x76u8, 0x30u8, 0x31u8]) == 0x6176_3031 && spec_picture_format_known(
            0x6176_3031,
        ),
        // vp08 as a format
        spec_code(seq![0x76u8, 0x70u8, 0x30u8, 0x38u8]) == 0x7670_3038 && spec_picture_format_known(
            0x7670_3038,
        ),
        // vp09 as a format
        spec_code(seq![0x76u8, 0x70u8, 0x30u8, 0x39u8]) == 0x7670_3039 && spec_picture_format_known(
            0x7670_3039,
        ),
        // mp4v as a format
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x76u8]) == 0x6d70_3476 && spec_picture_format_known(
            0x6d70_3476,
        ),
        // jpeg as a format
        spec_code(seq![0x6au8, 0x70u8, 0x65u8, 0x67u8]) == 0x6a70_6567 && spec_picture_format_known(
            0x6a70_6567,
        ),
        // mjpa as a format
        spec_code(seq![0x6du8, 0x6au8, 0x70u8, 0x61u8]) == 0x6d6a_7061 && spec_picture_format_known(
            0x6d6a_7061,
        ),
        // mjpb as a format
        spec_code(seq![0x6du8, 0x6au8, 0x70u8, 0x62u8]) == 0x6d6a_7062 && spec_picture_format_known(
            0x6d6a_7062,
        ),
        // apcn as a format
        spec_code(seq![0x61u8, 0x70u8, 0x63u8, 0x6eu8]) == 0x6170_636e && spec_picture_format_known(
            0x6170_636e,
        ),
        // apch as a format
        spec_code(seq![0x61u8, 0x70u8, 0x63u8, 0x68u8]) == 0x6170_6368 && spec_picture_format_known(
            0x6170_6368,
        ),
        // apcs as a format
        spec_code(seq![0x61u8, 0x70u8, 0x63u8, 0x73u8]) == 0x6170_6373 && spec_picture_format_known(
            0x6170_6373,
        ),
        // apco as a format
        spec_code(seq![0x61u8, 0x70u8, 0x63u8, 0x6fu8]) == 0x6170_636f && spec_picture_format_known(
            0x6170_636f,
        ),
        // ap4h as a format
        spec_code(seq![0x61u8, 0x70u8, 0x34u8, 0x68u8]) == 0x6170_3468 && spec_picture_format_known(
            0x6170_3468,
        ),
        // ap4x as a format
        spec_code(seq![0x61u8, 0x70u8, 0x34u8, 0x78u8]) == 0x6170_3478 && spec_picture_format_known(
            0x6170_3478,
        ),
        // s263 as a format
        spec_code(seq![0x73u8, 0x32u8, 0x36u8, 0x33u8]) == 0x7332_3633 && spec_picture_format_known(
            0x7332_3633,
        ),
        // h263 as a format
        spec_code(seq![0x68u8, 0x32u8, 0x36u8, 0x33u8]) == 0x6832_3633 && spec_picture_format_known(
            0x6832_3633,
        ),
        // encv as a format
        spec_code(seq![0x65u8, 0x6eu8, 0x63u8, 0x76u8]) == 0x656e_6376
            && !spec_picture_format_known(0x656e_6376),
        // rle as a format
        spec_code(seq![0x72u8, 0x6cu8, 0x65u8, 0x20u8]) == 0x726c_6520
            && !spec_picture_format_known(0x726c_6520),
        // text as a format
        spec_code(seq![0x74u8, 0x65u8, 0x78u8, 0x74u8]) == 0x7465_7874
            && !spec_picture_format_known(0x7465_7874),
        // mp4a as a format
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x61u8]) == 0x6d70_3461 && spec_video_sound_known(
            0x6d70_3461,
        ),
        // Opus as a format
        spec_code(seq![0x4fu8, 0x70u8, 0x75u8, 0x73u8]) == 0x4f70_7573 && spec_video_sound_known(
            0x4f70_7573,
        ),
        // sowt as a format
        spec_code(seq![0x73u8, 0x6fu8, 0x77u8, 0x74u8]) == 0x736f_7774 && spec_video_sound_known(
            0x736f_7774,
        ),
        // twos as a format
        spec_code(seq![0x74u8, 0x77u8, 0x6fu8, 0x73u8]) == 0x7477_6f73 && spec_video_sound_known(
            0x7477_6f73,
        ),
        // lpcm as a format
        spec_code(seq![0x6cu8, 0x70u8, 0x63u8, 0x6du8]) == 0x6c70_636d && spec_video_sound_known(
            0x6c70_636d,
        ),
        // in24 as a format
        spec_code(seq![0x69u8, 0x6eu8, 0x32u8, 0x34u8]) == 0x696e_3234 && spec_video_sound_known(
            0x696e_3234,
        ),
        // in32 as a format
        spec_code(seq![0x69u8, 0x6eu8, 0x33u8, 0x32u8]) == 0x696e_3332 && spec_video_sound_known(
            0x696e_3332,
        ),
        // fl32 as a format
        spec_code(seq![0x66u8, 0x6cu8, 0x33u8, 0x32u8]) == 0x666c_3332 && spec_video_sound_known(
            0x666c_3332,
        ),
        // fl64 as a format
        spec_code(seq![0x66u8, 0x6cu8, 0x36u8, 0x34u8]) == 0x666c_3634 && spec_video_sound_known(
            0x666c_3634,
        ),
        // raw as a format
        spec_code(seq![0x72u8, 0x61u8, 0x77u8, 0x20u8]) == 0x7261_7720 && spec_video_sound_known(
            0x7261_7720,
        ),
        // ulaw as a format
        spec_code(seq![0x75u8, 0x6cu8, 0x61u8, 0x77u8]) == 0x756c_6177 && spec_video_sound_known(
            0x756c_6177,
        ),
        // alaw as a format
        spec_code(seq![0x61u8, 0x6cu8, 0x61u8, 0x77u8]) == 0x616c_6177 && spec_video_sound_known(
            0x616c_6177,
        ),
        // .mp3 as a format
        spec_code(seq![0x2eu8, 0x6du8, 0x70u8, 0x33u8]) == 0x2e6d_7033 && spec_video_sound_known(
            0x2e6d_7033,
        ),
        // samr as a format
        spec_code(seq![0x73u8, 0x61u8, 0x6du8, 0x72u8]) == 0x7361_6d72 && spec_video_sound_known(
            0x7361_6d72,
        ),
        // sawb as a format
        spec_code(seq![0x73u8, 0x61u8, 0x77u8, 0x62u8]) == 0x7361_7762 && spec_video_sound_known(
            0x7361_7762,
        ),
        // enca as a format
        spec_code(seq![0x65u8, 0x6eu8, 0x63u8, 0x61u8]) == 0x656e_6361 && !spec_video_sound_known(
            0x656e_6361,
        ),
        // text as a format
        spec_code(seq![0x74u8, 0x65u8, 0x78u8, 0x74u8]) == 0x7465_7874 && !spec_video_sound_known(
            0x7465_7874,
        ),
        // a second track of pictures, and of sound
        spec_track_verdict(Some(0x7669_6465u32), false, true) is Second,
        spec_track_verdict(Some(0x736f_756eu32), false, true) is Second,
{
}

/// AT-62, in values: the boxes of a description of pictures.
pub proof fn lemma_at62_descriptions_in_values()
    ensures
// avcC in an entry

        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x43u8]) == 0x6176_6343
            && spec_picture_entry_verdict(0x6176_6343, None) is Keep,
        // hvcC in an entry
        spec_code(seq![0x68u8, 0x76u8, 0x63u8, 0x43u8]) == 0x6876_6343
            && spec_picture_entry_verdict(0x6876_6343, None) is Keep,
        // lhvC in an entry
        spec_code(seq![0x6cu8, 0x68u8, 0x76u8, 0x43u8]) == 0x6c68_7643
            && spec_picture_entry_verdict(0x6c68_7643, None) is Keep,
        // dvcC in an entry
        spec_code(seq![0x64u8, 0x76u8, 0x63u8, 0x43u8]) == 0x6476_6343
            && spec_picture_entry_verdict(0x6476_6343, None) is Keep,
        // dvvC in an entry
        spec_code(seq![0x64u8, 0x76u8, 0x76u8, 0x43u8]) == 0x6476_7643
            && spec_picture_entry_verdict(0x6476_7643, None) is Keep,
        // dvwC in an entry
        spec_code(seq![0x64u8, 0x76u8, 0x77u8, 0x43u8]) == 0x6476_7743
            && spec_picture_entry_verdict(0x6476_7743, None) is Keep,
        // av1C in an entry
        spec_code(seq![0x61u8, 0x76u8, 0x31u8, 0x43u8]) == 0x6176_3143
            && spec_picture_entry_verdict(0x6176_3143, None) is Keep,
        // vpcC in an entry
        spec_code(seq![0x76u8, 0x70u8, 0x63u8, 0x43u8]) == 0x7670_6343
            && spec_picture_entry_verdict(0x7670_6343, None) is Keep,
        // esds in an entry
        spec_code(seq![0x65u8, 0x73u8, 0x64u8, 0x73u8]) == 0x6573_6473
            && spec_picture_entry_verdict(0x6573_6473, None) is Keep,
        // d263 in an entry
        spec_code(seq![0x64u8, 0x32u8, 0x36u8, 0x33u8]) == 0x6432_3633
            && spec_picture_entry_verdict(0x6432_3633, None) is Keep,
        // colr in an entry
        spec_code(seq![0x63u8, 0x6fu8, 0x6cu8, 0x72u8]) == 0x636f_6c72
            && spec_picture_entry_verdict(0x636f_6c72, Some(0x6e63_6c78)) is Keep,
        // nclx, nclc, prof and rICC in a colr
        spec_code(seq![0x6eu8, 0x63u8, 0x6cu8, 0x78u8]) == 0x6e63_6c78,
        spec_code(seq![0x6eu8, 0x63u8, 0x6cu8, 0x63u8]) == 0x6e63_6c63
            && spec_picture_entry_verdict(0x636f_6c72, Some(0x6e63_6c63)) is Keep,
        spec_code(seq![0x70u8, 0x72u8, 0x6fu8, 0x66u8]) == 0x7072_6f66
            && spec_picture_entry_verdict(0x636f_6c72, Some(0x7072_6f66)) is Drop,
        spec_code(seq![0x72u8, 0x49u8, 0x43u8, 0x43u8]) == 0x7249_4343
            && spec_picture_entry_verdict(0x636f_6c72, Some(0x7249_4343)) is Drop,
        spec_picture_entry_verdict(0x636f_6c72, None) is Drop,
        // pasp in an entry
        spec_code(seq![0x70u8, 0x61u8, 0x73u8, 0x70u8]) == 0x7061_7370
            && spec_picture_entry_verdict(0x7061_7370, None) is Keep,
        // clap in an entry
        spec_code(seq![0x63u8, 0x6cu8, 0x61u8, 0x70u8]) == 0x636c_6170
            && spec_picture_entry_verdict(0x636c_6170, None) is Keep,
        // fiel in an entry
        spec_code(seq![0x66u8, 0x69u8, 0x65u8, 0x6cu8]) == 0x6669_656c
            && spec_picture_entry_verdict(0x6669_656c, None) is Keep,
        // gama in an entry
        spec_code(seq![0x67u8, 0x61u8, 0x6du8, 0x61u8]) == 0x6761_6d61
            && spec_picture_entry_verdict(0x6761_6d61, None) is Keep,
        // btrt in an entry
        spec_code(seq![0x62u8, 0x74u8, 0x72u8, 0x74u8]) == 0x6274_7274
            && spec_picture_entry_verdict(0x6274_7274, None) is Keep,
        // mdcv in an entry
        spec_code(seq![0x6du8, 0x64u8, 0x63u8, 0x76u8]) == 0x6d64_6376
            && spec_picture_entry_verdict(0x6d64_6376, None) is Keep,
        // clli in an entry
        spec_code(seq![0x63u8, 0x6cu8, 0x6cu8, 0x69u8]) == 0x636c_6c69
            && spec_picture_entry_verdict(0x636c_6c69, None) is Keep,
        // SmDm in an entry
        spec_code(seq![0x53u8, 0x6du8, 0x44u8, 0x6du8]) == 0x536d_446d
            && spec_picture_entry_verdict(0x536d_446d, None) is Keep,
        // CoLL in an entry
        spec_code(seq![0x43u8, 0x6fu8, 0x4cu8, 0x4cu8]) == 0x436f_4c4c
            && spec_picture_entry_verdict(0x436f_4c4c, None) is Keep,
        // uuid in an entry
        spec_code(seq![0x75u8, 0x75u8, 0x69u8, 0x64u8]) == 0x7575_6964
            && spec_picture_entry_verdict(0x7575_6964, None) is Drop,
        // udta in an entry
        spec_code(seq![0x75u8, 0x64u8, 0x74u8, 0x61u8]) == 0x7564_7461
            && spec_picture_entry_verdict(0x7564_7461, None) is Drop,
        // sinf in an entry
        spec_code(seq![0x73u8, 0x69u8, 0x6eu8, 0x66u8]) == 0x7369_6e66
            && spec_picture_entry_verdict(0x7369_6e66, None) is Drop,
        // amve in an entry
        spec_code(seq![0x61u8, 0x6du8, 0x76u8, 0x65u8]) == 0x616d_7665
            && spec_picture_entry_verdict(0x616d_7665, None) is Keep,
        // st3d, sv3d, vexu, hfov in an entry
        spec_code(seq![0x73u8, 0x74u8, 0x33u8, 0x64u8]) == 0x7374_3364
            && spec_picture_entry_verdict(0x7374_3364, None) is Keep,
        spec_code(seq![0x73u8, 0x76u8, 0x33u8, 0x64u8]) == 0x7376_3364
            && spec_picture_entry_verdict(0x7376_3364, None) is Keep,
        spec_code(seq![0x76u8, 0x65u8, 0x78u8, 0x75u8]) == 0x7665_7875
            && spec_picture_entry_verdict(0x7665_7875, None) is Keep,
        spec_code(seq![0x68u8, 0x66u8, 0x6fu8, 0x76u8]) == 0x6866_6f76
            && spec_picture_entry_verdict(0x6866_6f76, None) is Keep,
        // name in an entry
        spec_code(seq![0x6eu8, 0x61u8, 0x6du8, 0x65u8]) == 0x6e61_6d65
            && spec_picture_entry_verdict(0x6e61_6d65, None) is Drop,
        // free in an entry
        spec_code(seq![0x66u8, 0x72u8, 0x65u8, 0x65u8]) == 0x6672_6565
            && spec_picture_entry_verdict(0x6672_6565, None) is Empty,
        // skip in an entry
        spec_code(seq![0x73u8, 0x6bu8, 0x69u8, 0x70u8]) == 0x736b_6970
            && spec_picture_entry_verdict(0x736b_6970, None) is Empty,
        spec_track_verdict(None, false, false) is Leave,
{
}

/// AT-63, in values: samples side by side, one that runs into the next, two in
/// the wrong order, and a long one that holds one further on.
pub proof fn lemma_at63_apart_in_values()
    ensures
        spec_apart(seq![(10u64, 20u64), (20u64, 30u64), (40u64, 50u64)]),
        !spec_apart(seq![(10u64, 21u64), (20u64, 30u64)]),
        !spec_apart(seq![(20u64, 30u64), (10u64, 20u64)]),
        // The first holds the last, and the second none of either.
        !spec_apart(seq![(10u64, 90u64), (90u64, 95u64), (50u64, 60u64)]),
        !spec_apart(seq![(10u64, 90u64), (15u64, 15u64), (50u64, 60u64)]),
{
    let two = seq![(10u64, 21u64), (20u64, 30u64)];
    assert(spec_within(two[0], 20) && spec_within(two[1], 20));
    let turned = seq![(20u64, 30u64), (10u64, 20u64)];
    assert(turned[0].0 > turned[1].0);
    let late = seq![(10u64, 90u64), (90u64, 95u64), (50u64, 60u64)];
    assert(late[1].0 > late[2].0);
    let long = seq![(10u64, 90u64), (15u64, 15u64), (50u64, 60u64)];
    assert(spec_within(long[0], 50) && spec_within(long[2], 50));
}

/// AT-63, in values: a box of a hundred bytes with two samples of ten that lie
/// next to each other, a third behind a gap, and one of another box.
pub proof fn lemma_at63_in_values(parts: Seq<(u64, u64)>)
    requires
        forall|at: int| #[trigger]
            spec_in_one(parts, at) <==> spec_within((100, 200), at) && !spec_in_one(
                seq![(110u64, 120u64), (120u64, 130u64), (150u64, 160u64), (900u64, 950u64)],
                at,
            ),
    ensures
        spec_in_one(parts, 100) && spec_in_one(parts, 109) && !spec_in_one(parts, 110),
        !spec_in_one(parts, 129) && spec_in_one(parts, 130) && spec_in_one(parts, 149),
        !spec_in_one(parts, 159) && spec_in_one(parts, 160) && spec_in_one(parts, 199),
        !spec_in_one(parts, 99) && !spec_in_one(parts, 200) && !spec_in_one(parts, 900),
{
    let named = seq![(110u64, 120u64), (120u64, 130u64), (150u64, 160u64), (900u64, 950u64)];
    assert(spec_within(named[0], 110));
    assert(spec_within(named[1], 129));
    assert(spec_within(named[2], 159));
}

/// AT-63, in values: a sample at the beginning and the end of a box, one that
/// runs out of it, and one that lies over two boxes.
pub proof fn lemma_at63_inside_in_values()
    ensures
        spec_inside(seq![(8u64, 10u64), (15u64, 20u64)], seq![(8u64, 20u64)]),
        spec_inside(seq![(35u64, 40u64)], seq![(8u64, 20u64), (30u64, 40u64)]),
        spec_inside(Seq::empty(), Seq::empty()),
        !spec_inside(seq![(8u64, 10u64)], Seq::empty()),
        !spec_inside(seq![(8u64, 10u64), (15u64, 21u64)], seq![(8u64, 20u64)]),
        !spec_inside(seq![(15u64, 25u64)], seq![(8u64, 20u64), (20u64, 40u64)]),
{
    let one = seq![(8u64, 20u64)];
    let two = seq![(8u64, 20u64), (30u64, 40u64)];
    assert(one[0].0 <= 8);
    assert(two[1].0 <= 35);
    let out = seq![(8u64, 10u64), (15u64, 21u64)];
    assert(!spec_in_one_whole(out[1], one));
    let over = seq![(15u64, 25u64)];
    assert(!spec_in_one_whole(over[0], seq![(8u64, 20u64), (20u64, 40u64)]));
    let first = seq![(8u64, 10u64)];
    assert(!spec_in_one_whole(first[0], Seq::empty()));
}

/// AT-64, in values: the names of the plain formats, a second of sound in the
/// ways files write it, and a packed one with a last packet that is not full.
pub proof fn lemma_at64_in_values()
    ensures
        spec_code(seq![0x73u8, 0x6fu8, 0x77u8, 0x74u8]) == 0x736f_7774,
        spec_code(seq![0x74u8, 0x77u8, 0x6fu8, 0x73u8]) == 0x7477_6f73,
        spec_code(seq![0x72u8, 0x61u8, 0x77u8, 0x20u8]) == 0x7261_7720,
        spec_code(seq![0x75u8, 0x6cu8, 0x61u8, 0x77u8]) == 0x756c_6177,
        spec_code(seq![0x61u8, 0x6cu8, 0x61u8, 0x77u8]) == 0x616c_6177,
        spec_code(seq![0x69u8, 0x6eu8, 0x32u8, 0x34u8]) == 0x696e_3234,
        spec_code(seq![0x69u8, 0x6eu8, 0x33u8, 0x32u8]) == 0x696e_3332,
        spec_code(seq![0x66u8, 0x6cu8, 0x33u8, 0x32u8]) == 0x666c_3332,
        spec_code(seq![0x66u8, 0x6cu8, 0x36u8, 0x34u8]) == 0x666c_3634,
        spec_plain_frame(0x736f_7774, 2, 16) == 4,
        spec_plain_frame(0x7477_6f73, 1, 16) == 2,
        spec_plain_frame(0x7261_7720, 2, 8) == 2,
        spec_plain_frame(0x756c_6177, 1, 16) == 1,
        spec_plain_frame(0x616c_6177, 2, 16) == 2,
        spec_plain_frame(0x696e_3234, 2, 16) == 6,
        spec_plain_frame(0x696e_3332, 2, 16) == 8,
        spec_plain_frame(0x666c_3332, 1, 16) == 4,
        spec_plain_frame(0x666c_3634, 1, 16) == 8,
        // mp4a says nothing here
        spec_plain_frame(0x6d70_3461, 2, 16) == 0,
        // 48,000 samples of two channels and 16 bits, by each way to say so
        spec_sound_len(48_000, 1, 1, 4, 0) == Some(192_000int),
        spec_sound_len(48_000, 4, 1, 4, 0) == Some(192_000int),
        spec_sound_len(48_000, 4, 0, 0, 0) == Some(192_000int),
        // 65 samples in packets of 64 that take 34 bytes
        spec_sound_len(65, 1, 64, 34, 0) == Some(68int),
        spec_sound_len(64, 1, 64, 34, 0) == Some(64int),
        spec_sound_len(0, 4, 64, 34, 0) == Some(0int),
        // in24 whose description says half of its width, and one that says all
        spec_sound_len(48_000, 1, 1, 3, 6) == Some(288_000int),
        spec_sound_len(48_000, 1, 1, 6, 3) == Some(288_000int),
        spec_sound_len(48_000, 1, 0, 0, 6) == Some(288_000int),
        // 22,016 samples of ima4 in a description that does not say how it packs
        spec_sound_len(22_016, 1, 1, 0, 0) is None,
        spec_sound_len(22_016, 1, 0, 34, 0) is None,
        spec_sound_len(22_016, 0, 0, 0, 0) is None,
{
}

/// AT-65, in values: brands by their names, and two that name a maker of
/// cameras.
pub proof fn lemma_at65_in_values()
    ensures
        spec_code(seq![0x69u8, 0x73u8, 0x6fu8, 0x6du8]) == 0x6973_6f6d && spec_brand_known(
            0x6973_6f6d,
        ),
        // iso2, iso9, isoa, isoc
        spec_code(seq![0x69u8, 0x73u8, 0x6fu8, 0x32u8]) == 0x6973_6f32,
        spec_code(seq![0x69u8, 0x73u8, 0x6fu8, 0x39u8]) == 0x6973_6f39,
        spec_code(seq![0x69u8, 0x73u8, 0x6fu8, 0x61u8]) == 0x6973_6f61,
        spec_code(seq![0x69u8, 0x73u8, 0x6fu8, 0x63u8]) == 0x6973_6f63,
        // mp41, mp42, avc1, qt, M4V, M4A
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x31u8]) == 0x6d70_3431,
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x32u8]) == 0x6d70_3432,
        spec_code(seq![0x61u8, 0x76u8, 0x63u8, 0x31u8]) == 0x6176_6331,
        spec_code(seq![0x71u8, 0x74u8, 0x20u8, 0x20u8]) == 0x7174_2020,
        spec_code(seq![0x4du8, 0x34u8, 0x56u8, 0x20u8]) == 0x4d34_5620,
        spec_code(seq![0x4du8, 0x34u8, 0x41u8, 0x20u8]) == 0x4d34_4120,
        // 3gp4, 3gp9, 3g2a, 3g2c
        spec_code(seq![0x33u8, 0x67u8, 0x70u8, 0x34u8]) == 0x3367_7034,
        spec_code(seq![0x33u8, 0x67u8, 0x70u8, 0x39u8]) == 0x3367_7039,
        spec_code(seq![0x33u8, 0x67u8, 0x32u8, 0x61u8]) == 0x3367_3261,
        spec_code(seq![0x33u8, 0x67u8, 0x32u8, 0x63u8]) == 0x3367_3263,
        // dash, msdh, msix, cmfc, cmf2, dby1
        spec_code(seq![0x64u8, 0x61u8, 0x73u8, 0x68u8]) == 0x6461_7368,
        spec_code(seq![0x6du8, 0x73u8, 0x64u8, 0x68u8]) == 0x6d73_6468,
        spec_code(seq![0x6du8, 0x73u8, 0x69u8, 0x78u8]) == 0x6d73_6978,
        spec_code(seq![0x63u8, 0x6du8, 0x66u8, 0x63u8]) == 0x636d_6663,
        spec_code(seq![0x63u8, 0x6du8, 0x66u8, 0x32u8]) == 0x636d_6632,
        spec_code(seq![0x64u8, 0x62u8, 0x79u8, 0x31u8]) == 0x6462_7931,
        // CAEP, niko, MSNV, XAVC
        spec_code(seq![0x43u8, 0x41u8, 0x45u8, 0x50u8]) == 0x4341_4550 && !spec_brand_known(
            0x4341_4550,
        ),
        spec_code(seq![0x6eu8, 0x69u8, 0x6bu8, 0x6fu8]) == 0x6e69_6b6f && !spec_brand_known(
            0x6e69_6b6f,
        ),
        spec_code(seq![0x4du8, 0x53u8, 0x4eu8, 0x56u8]) == 0x4d53_4e56 && !spec_brand_known(
            0x4d53_4e56,
        ),
        spec_code(seq![0x58u8, 0x41u8, 0x56u8, 0x43u8]) == 0x5841_5643 && !spec_brand_known(
            0x5841_5643,
        ),
{
}

/// AT-66 and AT-67, in values: a file of 25 pictures a second that is shown
/// whole, though its first picture stands behind two that were moved; one cut
/// nine tenths of a second behind the picture it begins at; one whose end is
/// hidden; and edits one behind the other, over each other and twice.
pub proof fn lemma_at66_in_values()
    ensures
        !spec_hidden_pictures(25_600, 12_800, 1_024, 1_024, 2_000, 1_000),
        spec_hidden_pictures(44_544, 15_360, 0, 14_848, 2_000, 1_000),
        spec_hidden_pictures(25_600, 12_800, 1_024, 1_024, 1_500, 1_000),
        !spec_hidden_pictures(25_600, 12_800, 1_024, 1_024, 1_960, 1_000),
        !spec_hidden_pictures(25_600, 12_800, 1_024, 1_024, 0, 1_000),
        // Half a second cut away at the start, and nothing at the end.
        spec_hidden_pictures(25_600, 12_800, 0, 6_400, 0, 1_000),
        // Pictures whose times begin at one second, all shown.
        !spec_hidden_pictures(51_200, 12_800, 12_800, 12_800, 4_000, 1_000),
        // An edit that begins before the first picture hides none.
        !spec_hidden_pictures(25_600, 12_800, 1_024, 0, 2_000, 1_000),
        spec_edit_follows(0, 5_000, 64_000, 12_800, 1_000),
        spec_edit_follows(0, 5_000, 90_000, 12_800, 1_000),
        !spec_edit_follows(0, 5_000, 0, 12_800, 1_000),
        !spec_edit_follows(0, 5_000, 38_400, 12_800, 1_000),
        !spec_edit_follows(0, 0, 38_400, 12_800, 1_000),
{
}

} // verus!
