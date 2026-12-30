// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keep lists of audio files: which chunks, blocks and boxes survive when
//! a sound's metadata is removed.
//!
//! Component 17 of [verification.md](../../../../docs/verification.md),
//! properties AT-47 to AT-53
//! ([D796](../../../../docs/architecture.md#decision-records)). As for images
//! ([`super::keep`]) the lists say what stays, and what they do not name goes.
//! `kyubi-media` reads the file's structure, asks a verdict for each part and
//! carries it out; the only names it compares itself are the signatures that
//! say what kind of file it reads.
//!
//! A part's name is its four bytes read as one big-endian number, so `fmt ` is
//! `0x666d_7420`.
use super::keep::Verdict;
use vstd::prelude::*;

verus! {

/// AT-47. The chunks of a WAV file that are kept: the format, the number of
/// samples and the samples, each only the first time it comes. They are
/// `fmt `, `fact`, `data`.
pub open spec fn spec_wav_kept(code: u32, again: bool) -> bool {
    !again && (code == 0x666d_7420 || code == 0x6661_6374 || code == 0x6461_7461)
}

/// AT-48. The metadata blocks of a FLAC file that are kept, by their type:
/// the stream's own facts (0) and the seek table (3), each only the first time
/// it comes.
pub open spec fn spec_flac_kept(kind: u8, again: bool) -> bool {
    !again && (kind == 0 || kind == 3)
}

/// What becomes of one box of an MP4 file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxVerdict {
    /// It holds boxes, and each is judged by itself.
    Enter,
    /// It stays as it is.
    Keep,
    /// It stays, without the times it holds.
    Times,
    /// It stays, without the times and the place in the sound where an editor
    /// stood.
    Movie,
    /// It stays, without the times and the language.
    Media,
    /// It says what kind a track is, and stays without its name.
    Handler,
    /// It says which version of the format a file is, and stays without the
    /// brands [`super::brand_known`] does not know. Only of a video.
    Brands,
    /// It says which file holds the samples, and stays without the name of
    /// one.
    References,
    /// It holds the metadata blocks of a FLAC file, and each is judged by
    /// [`flac_in_box_verdict`].
    Blocks,
    /// It describes the samples: each of its entries stays, and the boxes in
    /// an entry are judged by [`entry_verdict`].
    Samples,
    /// It is room for nothing, and stays only where it is empty.
    Empty,
    /// It goes.
    Drop,
}

/// AT-49. The boxes that hold boxes a sound needs.
pub open spec fn spec_box_entered(code: u32) -> bool {
    code == 0x6d6f_6f76 || code == 0x7472_616b || code == 0x6d64_6961 || code == 0x6d69_6e66 || code
        == 0x7374_626c || code == 0x6564_7473 || code == 0x6469_6e66 || code == 0x6d76_6578 || code
        == 0x6d6f_6f66 || code == 0x7472_6166 || code == 0x6d66_7261
}

/// AT-49. The boxes a sound needs as they are.
pub open spec fn spec_box_kept(code: u32) -> bool {
    code == 0x6674_7970 || code == 0x7374_7970 || code == 0x6d64_6174 || code == 0x736d_6864 || code
        == 0x7374_7473 || code == 0x6374_7473 || code == 0x6373_6c67 || code == 0x7374_7363 || code
        == 0x7374_737a || code == 0x7374_7a32 || code == 0x7374_636f || code == 0x636f_3634 || code
        == 0x7374_7373 || code == 0x7364_7470 || code == 0x7367_7064 || code == 0x7362_6770 || code
        == 0x656c_7374 || code == 0x7472_6578 || code == 0x6d65_6864 || code == 0x6d66_6864 || code
        == 0x7466_6864 || code == 0x7466_6474 || code == 0x7472_756e || code == 0x7369_6478 || code
        == 0x7466_7261 || code == 0x6d66_726f
}

/// AT-49. The box that holds the times a track was made and changed.
pub open spec fn spec_box_times(code: u32) -> bool {
    code == 0x746b_6864
}

/// AT-49. The verdict on one box. `others` says whether the file has a track
/// that is no sound (AT-51), which `tref` ties to the sound.
pub open spec fn spec_box_verdict(code: u32, others: bool) -> BoxVerdict {
    if spec_box_entered(code) {
        BoxVerdict::Enter
    } else if spec_box_kept(code) {
        BoxVerdict::Keep
    } else if spec_box_times(code) {
        BoxVerdict::Times
    } else if code == 0x6d76_6864 {
        BoxVerdict::Movie
    } else if code == 0x6d64_6864 {
        BoxVerdict::Media
    } else if code == 0x7472_6566 && others {
        BoxVerdict::Keep
    } else if code == 0x6864_6c72 {
        BoxVerdict::Handler
    } else if code == 0x6472_6566 {
        BoxVerdict::References
    } else if code == 0x7374_7364 {
        BoxVerdict::Samples
    } else if code == 0x6672_6565 || code == 0x736b_6970 {
        BoxVerdict::Empty
    } else {
        BoxVerdict::Drop
    }
}

/// AT-50. The boxes a sample description needs: what a decoder is set up
/// with, the channels and the rates.
pub open spec fn spec_entry_kept(code: u32) -> bool {
    code == 0x6573_6473 || code == 0x616c_6163 || code == 0x6461_6333 || code == 0x6465_6333 || code
        == 0x644f_7073 || code == 0x6274_7274 || code == 0x6368_616e || code == 0x6368_6e6c || code
        == 0x7372_6174 || code == 0x6672_6d61 || code == 0x656e_6461 || code == 0x6d70_3461 || code
        == 0x6461_6d72 || code == 0x5341_3344
}

/// AT-50. The verdict on one box inside an entry of a sample description.
/// `wave` holds such boxes again.
pub open spec fn spec_entry_verdict(code: u32) -> BoxVerdict {
    if code == 0x7761_7665 {
        BoxVerdict::Enter
    } else if spec_entry_kept(code) {
        BoxVerdict::Keep
    } else if code == 0x6466_4c61 {
        BoxVerdict::Blocks
    } else if code == 0x6672_6565 || code == 0x736b_6970 || code == 0 {
        BoxVerdict::Empty
    } else {
        BoxVerdict::Drop
    }
}

/// AT-50. The formats of a sound whose description the lists above know.
pub open spec fn spec_format_known(code: u32) -> bool {
    code == 0x6d70_3461 || code == 0x616c_6163 || code == 0x664c_6143 || code == 0x4f70_7573 || code
        == 0x6163_2d33 || code == 0x6563_2d33
}

/// AT-50. The verdict on a FLAC metadata block inside a `dfLa` box, where
/// nothing may move: padding stays where it is empty.
pub open spec fn spec_flac_in_box_verdict(kind: u8, again: bool) -> BoxVerdict {
    if spec_flac_kept(kind, again) {
        BoxVerdict::Keep
    } else if kind == 1 {
        BoxVerdict::Empty
    } else {
        BoxVerdict::Drop
    }
}

/// AT-51. Whether a track is no sound: its handler names another kind than
/// `soun`, or it has none.
pub open spec fn spec_other_track(handler: Option<u32>) -> bool {
    handler != Some(0x736f_756eu32)
}

/// AT-52. Whether a track holds sound that its edit list does not play. In
/// `media` of `scale` a second it lasts, in `shown` of `movie` a second the
/// edits last, and `first` of `scale` is where the first of them begins. An
/// encoder adds up to a second of silence. `shown` is 0 where the list says no
/// length.
pub open spec fn spec_hidden_sound(
    media: u64,
    scale: u32,
    first: u64,
    shown: u64,
    movie: u32,
) -> bool {
    first > scale || (shown != 0 && media * movie > shown * scale + scale * movie)
}

/// Decides whether a chunk of a WAV file, by its name, stays; `again` when one
/// of that name came before.
///
/// AT-47: exactly `fmt `, `fact`, `data`. Every other chunk goes: `LIST`, `bext`,
/// `iXML`, `cue `, `ID3 ` and any name the list does not hold, and a second
/// chunk of a name that stays, which no player reads. No precondition, never
/// panics.
pub fn wav_verdict(code: u32, again: bool) -> (r: Verdict)
    ensures
        r is Keep <==> spec_wav_kept(code, again),
        r is Drop <==> !spec_wav_kept(code, again),
{
    if again {
        return Verdict::Drop;
    }
    match code {
        0x666d_7420 | 0x6661_6374 | 0x6461_7461 => Verdict::Keep,
        _ => Verdict::Drop,
    }
}

/// Decides whether a metadata block of a FLAC file, by its type, stays;
/// `again` when one of that type came before.
///
/// AT-48: exactly 0 and 3. Padding (1), which may hold what was written
/// before, application data (2), comments (4), the cue sheet (5), pictures
/// (6), every other type and a second block of a type that stays go. No
/// precondition, never panics.
pub fn flac_verdict(kind: u8, again: bool) -> (r: Verdict)
    ensures
        r is Keep <==> spec_flac_kept(kind, again),
        r is Drop <==> !spec_flac_kept(kind, again),
{
    if again {
        return Verdict::Drop;
    }
    match kind {
        0 | 3 => Verdict::Keep,
        _ => Verdict::Drop,
    }
}

/// Decides what becomes of a box of an MP4 file that holds a sound, by its
/// name.
///
/// AT-49: `udta`, `meta`, `uuid`, `prft` and any name no list holds go, and
/// `tref` where the file has only sound. No precondition, never panics.
pub fn box_verdict(code: u32, others: bool) -> (r: BoxVerdict)
    ensures
        r == spec_box_verdict(code, others),
{
    match code {
        0x6d6f_6f76
        | 0x7472_616b
        | 0x6d64_6961
        | 0x6d69_6e66
        | 0x7374_626c
        | 0x6564_7473
        | 0x6469_6e66
        | 0x6d76_6578
        | 0x6d6f_6f66
        | 0x7472_6166
        | 0x6d66_7261 => BoxVerdict::Enter,
        0x6674_7970
        | 0x7374_7970
        | 0x6d64_6174
        | 0x736d_6864
        | 0x7374_7473
        | 0x6374_7473
        | 0x6373_6c67
        | 0x7374_7363
        | 0x7374_737a
        | 0x7374_7a32
        | 0x7374_636f
        | 0x636f_3634
        | 0x7374_7373
        | 0x7364_7470
        | 0x7367_7064
        | 0x7362_6770
        | 0x656c_7374
        | 0x7472_6578
        | 0x6d65_6864
        | 0x6d66_6864
        | 0x7466_6864
        | 0x7466_6474
        | 0x7472_756e
        | 0x7369_6478
        | 0x7466_7261
        | 0x6d66_726f => BoxVerdict::Keep,
        0x746b_6864 => BoxVerdict::Times,
        0x6d76_6864 => BoxVerdict::Movie,
        0x6d64_6864 => BoxVerdict::Media,
        0x7472_6566 if others => BoxVerdict::Keep,
        0x6864_6c72 => BoxVerdict::Handler,
        0x6472_6566 => BoxVerdict::References,
        0x7374_7364 => BoxVerdict::Samples,
        0x6672_6565 | 0x736b_6970 => BoxVerdict::Empty,
        _ => BoxVerdict::Drop,
    }
}

/// Decides what becomes of a box inside an entry of a sample description, by
/// its name.
///
/// AT-50: the answer is only ever `Enter`, `Keep`, `Blocks`, `Empty` or
/// `Drop`. A box without a name (0) ends a list of them in `wave`. A song
/// bought in a shop can name its buyer here, in `pinf` and in `sinf`, and both
/// go. No precondition, never panics.
pub fn entry_verdict(code: u32) -> (r: BoxVerdict)
    ensures
        r == spec_entry_verdict(code),
{
    match code {
        0x7761_7665 => BoxVerdict::Enter,
        0x6573_6473
        | 0x616c_6163
        | 0x6461_6333
        | 0x6465_6333
        | 0x644f_7073
        | 0x6274_7274
        | 0x6368_616e
        | 0x6368_6e6c
        | 0x7372_6174
        | 0x6672_6d61
        | 0x656e_6461
        | 0x6d70_3461
        | 0x6461_6d72
        | 0x5341_3344 => BoxVerdict::Keep,
        0x6466_4c61 => BoxVerdict::Blocks,
        0x6672_6565 | 0x736b_6970 | 0 => BoxVerdict::Empty,
        _ => BoxVerdict::Drop,
    }
}

/// Whether the lists here know the format an entry of a sample description
/// names.
///
/// AT-50: an entry of another format can need a box no list holds, so it is
/// left whole and the user is asked. No precondition, never panics.
pub fn format_known(code: u32) -> (r: bool)
    ensures
        r == spec_format_known(code),
{
    matches!(code, 0x6d70_3461
        | 0x616c_6163
        | 0x664c_6143
        | 0x4f70_7573
        | 0x6163_2d33
        | 0x6563_2d33)
}

/// Decides what becomes of a FLAC metadata block inside a `dfLa` box, by its
/// type; `again` when one of that type came before.
///
/// AT-50: the answer is only ever `Keep`, `Empty` or `Drop`. A file that was
/// put from FLAC into MP4 can hold all its tags and its cover here. No
/// precondition, never panics.
pub fn flac_in_box_verdict(kind: u8, again: bool) -> (r: BoxVerdict)
    ensures
        r == spec_flac_in_box_verdict(kind, again),
{
    match kind {
        0 | 3 => if again {
            BoxVerdict::Drop
        } else {
            BoxVerdict::Keep
        },
        1 => BoxVerdict::Empty,
        _ => BoxVerdict::Drop,
    }
}

/// Whether a track whose handler names the kind `handler` is no sound.
///
/// AT-51: such a track (chapter titles, pictures) and one without a handler
/// is left whole, since its samples lie among the sound's, where no list
/// reaches them, and the user is asked. No precondition, never panics.
pub fn other_track(handler: Option<u32>) -> (r: bool)
    ensures
        r == spec_other_track(handler),
{
    match handler {
        Some(kind) => kind != 0x736f_756e,
        None => true,
    }
}

/// Whether a track holds more than a second of sound that its edit list does
/// not play.
///
/// AT-52: a recording that was cut in an editor can still hold what was cut
/// away. No precondition, never panics.
pub fn hidden_sound(media: u64, scale: u32, first: u64, shown: u64, movie: u32) -> (r: bool)
    ensures
        r == spec_hidden_sound(media, scale, first, shown, movie),
{
    if first > u64::from(scale) {
        return true;
    }
    if shown == 0 {
        return false;
    }
    proof {
        assert(media * movie <= 0xffff_ffff_ffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                media <= 0xffff_ffff_ffff_ffff,
                movie <= 0xffff_ffff,
        ;
        assert(shown * scale <= 0xffff_ffff_ffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                shown <= 0xffff_ffff_ffff_ffff,
                scale <= 0xffff_ffff,
        ;
        assert(scale * movie <= 0xffff_ffff * 0xffff_ffff) by (nonlinear_arith)
            requires
                scale <= 0xffff_ffff,
                movie <= 0xffff_ffff,
        ;
        assert(media * movie >= 0) by (nonlinear_arith)
            requires
                media >= 0,
                movie >= 0,
        ;
        assert(shown * scale >= 0) by (nonlinear_arith)
            requires
                shown >= 0,
                scale >= 0,
        ;
        assert(scale * movie >= 0) by (nonlinear_arith)
            requires
                scale >= 0,
                movie >= 0,
        ;
    }
    u128::from(media) * u128::from(movie) > u128::from(shown) * u128::from(scale) + u128::from(
        scale,
    ) * u128::from(movie)
}

/// Whether the file holds bytes among its samples that no sample names.
///
/// AT-53: `held` is the length of the data of every `mdat`, `named` the sum of
/// the lengths of every track's samples. An editor that takes a track away can
/// leave its samples behind. No precondition, never panics.
pub fn unnamed_bytes(held: u64, named: u64) -> (r: bool)
    ensures
        r <==> held > named,
{
    held > named
}

/// The number four bytes are, the first byte highest.
pub open spec fn spec_code(name: Seq<u8>) -> int
    recommends
        name.len() == 4,
{
    name[0] * 0x100_0000 + name[1] * 0x1_0000 + name[2] * 0x100 + name[3]
}

/// AT-47 to AT-53, in values: the names as the formats write them, and those
/// that hold what a recorder or an editor writes about a sound.
pub proof fn lemma_at53_names_in_values()
    ensures
// fmt

        spec_code(seq![0x66u8, 0x6du8, 0x74u8, 0x20u8]) == 0x666d_7420 && spec_wav_kept(
            0x666d_7420,
            false,
        ),
        // fact
        spec_code(seq![0x66u8, 0x61u8, 0x63u8, 0x74u8]) == 0x6661_6374 && spec_wav_kept(
            0x6661_6374,
            false,
        ),
        // data
        spec_code(seq![0x64u8, 0x61u8, 0x74u8, 0x61u8]) == 0x6461_7461 && spec_wav_kept(
            0x6461_7461,
            false,
        ),
        // LIST
        spec_code(seq![0x4cu8, 0x49u8, 0x53u8, 0x54u8]) == 0x4c49_5354 && !spec_wav_kept(
            0x4c49_5354,
            false,
        ),
        // bext
        spec_code(seq![0x62u8, 0x65u8, 0x78u8, 0x74u8]) == 0x6265_7874 && !spec_wav_kept(
            0x6265_7874,
            false,
        ),
        // iXML
        spec_code(seq![0x69u8, 0x58u8, 0x4du8, 0x4cu8]) == 0x6958_4d4c && !spec_wav_kept(
            0x6958_4d4c,
            false,
        ),
        // cue
        spec_code(seq![0x63u8, 0x75u8, 0x65u8, 0x20u8]) == 0x6375_6520 && !spec_wav_kept(
            0x6375_6520,
            false,
        ),
        // ID3
        spec_code(seq![0x49u8, 0x44u8, 0x33u8, 0x20u8]) == 0x4944_3320 && !spec_wav_kept(
            0x4944_3320,
            false,
        ),
        // id3
        spec_code(seq![0x69u8, 0x64u8, 0x33u8, 0x20u8]) == 0x6964_3320 && !spec_wav_kept(
            0x6964_3320,
            false,
        ),
        // JUNK
        spec_code(seq![0x4au8, 0x55u8, 0x4eu8, 0x4bu8]) == 0x4a55_4e4b && !spec_wav_kept(
            0x4a55_4e4b,
            false,
        ),
        // moov
        spec_code(seq![0x6du8, 0x6fu8, 0x6fu8, 0x76u8]) == 0x6d6f_6f76 && spec_box_verdict(
            0x6d6f_6f76,
            false,
        ) is Enter,
        // trak
        spec_code(seq![0x74u8, 0x72u8, 0x61u8, 0x6bu8]) == 0x7472_616b && spec_box_verdict(
            0x7472_616b,
            false,
        ) is Enter,
        // mdia
        spec_code(seq![0x6du8, 0x64u8, 0x69u8, 0x61u8]) == 0x6d64_6961 && spec_box_verdict(
            0x6d64_6961,
            false,
        ) is Enter,
        // minf
        spec_code(seq![0x6du8, 0x69u8, 0x6eu8, 0x66u8]) == 0x6d69_6e66 && spec_box_verdict(
            0x6d69_6e66,
            false,
        ) is Enter,
        // stbl
        spec_code(seq![0x73u8, 0x74u8, 0x62u8, 0x6cu8]) == 0x7374_626c && spec_box_verdict(
            0x7374_626c,
            false,
        ) is Enter,
        // edts
        spec_code(seq![0x65u8, 0x64u8, 0x74u8, 0x73u8]) == 0x6564_7473 && spec_box_verdict(
            0x6564_7473,
            false,
        ) is Enter,
        // dinf
        spec_code(seq![0x64u8, 0x69u8, 0x6eu8, 0x66u8]) == 0x6469_6e66 && spec_box_verdict(
            0x6469_6e66,
            false,
        ) is Enter,
        // mvex
        spec_code(seq![0x6du8, 0x76u8, 0x65u8, 0x78u8]) == 0x6d76_6578 && spec_box_verdict(
            0x6d76_6578,
            false,
        ) is Enter,
        // moof
        spec_code(seq![0x6du8, 0x6fu8, 0x6fu8, 0x66u8]) == 0x6d6f_6f66 && spec_box_verdict(
            0x6d6f_6f66,
            false,
        ) is Enter,
        // traf
        spec_code(seq![0x74u8, 0x72u8, 0x61u8, 0x66u8]) == 0x7472_6166 && spec_box_verdict(
            0x7472_6166,
            false,
        ) is Enter,
        // mfra
        spec_code(seq![0x6du8, 0x66u8, 0x72u8, 0x61u8]) == 0x6d66_7261 && spec_box_verdict(
            0x6d66_7261,
            false,
        ) is Enter,
        // ftyp
        spec_code(seq![0x66u8, 0x74u8, 0x79u8, 0x70u8]) == 0x6674_7970 && spec_box_verdict(
            0x6674_7970,
            false,
        ) is Keep,
        // styp
        spec_code(seq![0x73u8, 0x74u8, 0x79u8, 0x70u8]) == 0x7374_7970 && spec_box_verdict(
            0x7374_7970,
            false,
        ) is Keep,
        // mdat
        spec_code(seq![0x6du8, 0x64u8, 0x61u8, 0x74u8]) == 0x6d64_6174 && spec_box_verdict(
            0x6d64_6174,
            false,
        ) is Keep,
        // smhd
        spec_code(seq![0x73u8, 0x6du8, 0x68u8, 0x64u8]) == 0x736d_6864 && spec_box_verdict(
            0x736d_6864,
            false,
        ) is Keep,
        // stts
        spec_code(seq![0x73u8, 0x74u8, 0x74u8, 0x73u8]) == 0x7374_7473 && spec_box_verdict(
            0x7374_7473,
            false,
        ) is Keep,
        // ctts
        spec_code(seq![0x63u8, 0x74u8, 0x74u8, 0x73u8]) == 0x6374_7473 && spec_box_verdict(
            0x6374_7473,
            false,
        ) is Keep,
        // cslg
        spec_code(seq![0x63u8, 0x73u8, 0x6cu8, 0x67u8]) == 0x6373_6c67 && spec_box_verdict(
            0x6373_6c67,
            false,
        ) is Keep,
        // stsc
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x63u8]) == 0x7374_7363 && spec_box_verdict(
            0x7374_7363,
            false,
        ) is Keep,
        // stsz
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x7au8]) == 0x7374_737a && spec_box_verdict(
            0x7374_737a,
            false,
        ) is Keep,
        // stz2
        spec_code(seq![0x73u8, 0x74u8, 0x7au8, 0x32u8]) == 0x7374_7a32 && spec_box_verdict(
            0x7374_7a32,
            false,
        ) is Keep,
        // stco
        spec_code(seq![0x73u8, 0x74u8, 0x63u8, 0x6fu8]) == 0x7374_636f && spec_box_verdict(
            0x7374_636f,
            false,
        ) is Keep,
        // co64
        spec_code(seq![0x63u8, 0x6fu8, 0x36u8, 0x34u8]) == 0x636f_3634 && spec_box_verdict(
            0x636f_3634,
            false,
        ) is Keep,
        // stss
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x73u8]) == 0x7374_7373 && spec_box_verdict(
            0x7374_7373,
            false,
        ) is Keep,
        // sdtp
        spec_code(seq![0x73u8, 0x64u8, 0x74u8, 0x70u8]) == 0x7364_7470 && spec_box_verdict(
            0x7364_7470,
            false,
        ) is Keep,
        // sgpd
        spec_code(seq![0x73u8, 0x67u8, 0x70u8, 0x64u8]) == 0x7367_7064 && spec_box_verdict(
            0x7367_7064,
            false,
        ) is Keep,
        // sbgp
        spec_code(seq![0x73u8, 0x62u8, 0x67u8, 0x70u8]) == 0x7362_6770 && spec_box_verdict(
            0x7362_6770,
            false,
        ) is Keep,
        // elst
        spec_code(seq![0x65u8, 0x6cu8, 0x73u8, 0x74u8]) == 0x656c_7374 && spec_box_verdict(
            0x656c_7374,
            false,
        ) is Keep,
        // trex
        spec_code(seq![0x74u8, 0x72u8, 0x65u8, 0x78u8]) == 0x7472_6578 && spec_box_verdict(
            0x7472_6578,
            false,
        ) is Keep,
        // mehd
        spec_code(seq![0x6du8, 0x65u8, 0x68u8, 0x64u8]) == 0x6d65_6864 && spec_box_verdict(
            0x6d65_6864,
            false,
        ) is Keep,
        // mfhd
        spec_code(seq![0x6du8, 0x66u8, 0x68u8, 0x64u8]) == 0x6d66_6864 && spec_box_verdict(
            0x6d66_6864,
            false,
        ) is Keep,
        // tfhd
        spec_code(seq![0x74u8, 0x66u8, 0x68u8, 0x64u8]) == 0x7466_6864 && spec_box_verdict(
            0x7466_6864,
            false,
        ) is Keep,
        // tfdt
        spec_code(seq![0x74u8, 0x66u8, 0x64u8, 0x74u8]) == 0x7466_6474 && spec_box_verdict(
            0x7466_6474,
            false,
        ) is Keep,
        // trun
        spec_code(seq![0x74u8, 0x72u8, 0x75u8, 0x6eu8]) == 0x7472_756e && spec_box_verdict(
            0x7472_756e,
            false,
        ) is Keep,
        // sidx
        spec_code(seq![0x73u8, 0x69u8, 0x64u8, 0x78u8]) == 0x7369_6478 && spec_box_verdict(
            0x7369_6478,
            false,
        ) is Keep,
        // tfra
        spec_code(seq![0x74u8, 0x66u8, 0x72u8, 0x61u8]) == 0x7466_7261 && spec_box_verdict(
            0x7466_7261,
            false,
        ) is Keep,
        // mfro
        spec_code(seq![0x6du8, 0x66u8, 0x72u8, 0x6fu8]) == 0x6d66_726f && spec_box_verdict(
            0x6d66_726f,
            false,
        ) is Keep,
        // tkhd
        spec_code(seq![0x74u8, 0x6bu8, 0x68u8, 0x64u8]) == 0x746b_6864 && spec_box_verdict(
            0x746b_6864,
            false,
        ) is Times,
        // mvhd
        spec_code(seq![0x6du8, 0x76u8, 0x68u8, 0x64u8]) == 0x6d76_6864 && spec_box_verdict(
            0x6d76_6864,
            false,
        ) is Movie,
        // mdhd
        spec_code(seq![0x6du8, 0x64u8, 0x68u8, 0x64u8]) == 0x6d64_6864 && spec_box_verdict(
            0x6d64_6864,
            false,
        ) is Media,
        // hdlr
        spec_code(seq![0x68u8, 0x64u8, 0x6cu8, 0x72u8]) == 0x6864_6c72 && spec_box_verdict(
            0x6864_6c72,
            false,
        ) is Handler,
        // dref
        spec_code(seq![0x64u8, 0x72u8, 0x65u8, 0x66u8]) == 0x6472_6566 && spec_box_verdict(
            0x6472_6566,
            false,
        ) is References,
        // stsd
        spec_code(seq![0x73u8, 0x74u8, 0x73u8, 0x64u8]) == 0x7374_7364 && spec_box_verdict(
            0x7374_7364,
            false,
        ) is Samples,
        // free
        spec_code(seq![0x66u8, 0x72u8, 0x65u8, 0x65u8]) == 0x6672_6565 && spec_box_verdict(
            0x6672_6565,
            false,
        ) is Empty,
        // skip
        spec_code(seq![0x73u8, 0x6bu8, 0x69u8, 0x70u8]) == 0x736b_6970 && spec_box_verdict(
            0x736b_6970,
            false,
        ) is Empty,
        // udta
        spec_code(seq![0x75u8, 0x64u8, 0x74u8, 0x61u8]) == 0x7564_7461 && spec_box_verdict(
            0x7564_7461,
            false,
        ) is Drop,
        // meta
        spec_code(seq![0x6du8, 0x65u8, 0x74u8, 0x61u8]) == 0x6d65_7461 && spec_box_verdict(
            0x6d65_7461,
            false,
        ) is Drop,
        // uuid
        spec_code(seq![0x75u8, 0x75u8, 0x69u8, 0x64u8]) == 0x7575_6964 && spec_box_verdict(
            0x7575_6964,
            false,
        ) is Drop,
        // tref
        spec_code(seq![0x74u8, 0x72u8, 0x65u8, 0x66u8]) == 0x7472_6566 && spec_box_verdict(
            0x7472_6566,
            false,
        ) is Drop,
        // prft
        spec_code(seq![0x70u8, 0x72u8, 0x66u8, 0x74u8]) == 0x7072_6674 && spec_box_verdict(
            0x7072_6674,
            false,
        ) is Drop,
        // emsg
        spec_code(seq![0x65u8, 0x6du8, 0x73u8, 0x67u8]) == 0x656d_7367 && spec_box_verdict(
            0x656d_7367,
            false,
        ) is Drop,
        // ilst
        spec_code(seq![0x69u8, 0x6cu8, 0x73u8, 0x74u8]) == 0x696c_7374 && spec_box_verdict(
            0x696c_7374,
            false,
        ) is Drop,
        // iods
        spec_code(seq![0x69u8, 0x6fu8, 0x64u8, 0x73u8]) == 0x696f_6473 && spec_box_verdict(
            0x696f_6473,
            false,
        ) is Drop,
        !spec_wav_kept(0x666d_7420, true),
        !spec_wav_kept(0x6661_6374, true),
        !spec_wav_kept(0x6461_7461, true),
        // wave in an entry
        spec_code(seq![0x77u8, 0x61u8, 0x76u8, 0x65u8]) == 0x7761_7665 && spec_entry_verdict(
            0x7761_7665,
        ) is Enter,
        // esds in an entry
        spec_code(seq![0x65u8, 0x73u8, 0x64u8, 0x73u8]) == 0x6573_6473 && spec_entry_verdict(
            0x6573_6473,
        ) is Keep,
        // alac in an entry
        spec_code(seq![0x61u8, 0x6cu8, 0x61u8, 0x63u8]) == 0x616c_6163 && spec_entry_verdict(
            0x616c_6163,
        ) is Keep,
        // dac3 in an entry
        spec_code(seq![0x64u8, 0x61u8, 0x63u8, 0x33u8]) == 0x6461_6333 && spec_entry_verdict(
            0x6461_6333,
        ) is Keep,
        // dec3 in an entry
        spec_code(seq![0x64u8, 0x65u8, 0x63u8, 0x33u8]) == 0x6465_6333 && spec_entry_verdict(
            0x6465_6333,
        ) is Keep,
        // dOps in an entry
        spec_code(seq![0x64u8, 0x4fu8, 0x70u8, 0x73u8]) == 0x644f_7073 && spec_entry_verdict(
            0x644f_7073,
        ) is Keep,
        // btrt in an entry
        spec_code(seq![0x62u8, 0x74u8, 0x72u8, 0x74u8]) == 0x6274_7274 && spec_entry_verdict(
            0x6274_7274,
        ) is Keep,
        // chan in an entry
        spec_code(seq![0x63u8, 0x68u8, 0x61u8, 0x6eu8]) == 0x6368_616e && spec_entry_verdict(
            0x6368_616e,
        ) is Keep,
        // chnl in an entry
        spec_code(seq![0x63u8, 0x68u8, 0x6eu8, 0x6cu8]) == 0x6368_6e6c && spec_entry_verdict(
            0x6368_6e6c,
        ) is Keep,
        // srat in an entry
        spec_code(seq![0x73u8, 0x72u8, 0x61u8, 0x74u8]) == 0x7372_6174 && spec_entry_verdict(
            0x7372_6174,
        ) is Keep,
        // frma in an entry
        spec_code(seq![0x66u8, 0x72u8, 0x6du8, 0x61u8]) == 0x6672_6d61 && spec_entry_verdict(
            0x6672_6d61,
        ) is Keep,
        // enda in an entry
        spec_code(seq![0x65u8, 0x6eu8, 0x64u8, 0x61u8]) == 0x656e_6461 && spec_entry_verdict(
            0x656e_6461,
        ) is Keep,
        // mp4a in an entry
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x61u8]) == 0x6d70_3461 && spec_entry_verdict(
            0x6d70_3461,
        ) is Keep,
        // dfLa in an entry
        spec_code(seq![0x64u8, 0x66u8, 0x4cu8, 0x61u8]) == 0x6466_4c61 && spec_entry_verdict(
            0x6466_4c61,
        ) is Blocks,
        // free in an entry
        spec_code(seq![0x66u8, 0x72u8, 0x65u8, 0x65u8]) == 0x6672_6565 && spec_entry_verdict(
            0x6672_6565,
        ) is Empty,
        // skip in an entry
        spec_code(seq![0x73u8, 0x6bu8, 0x69u8, 0x70u8]) == 0x736b_6970 && spec_entry_verdict(
            0x736b_6970,
        ) is Empty,
        // pinf in an entry
        spec_code(seq![0x70u8, 0x69u8, 0x6eu8, 0x66u8]) == 0x7069_6e66 && spec_entry_verdict(
            0x7069_6e66,
        ) is Drop,
        // sinf in an entry
        spec_code(seq![0x73u8, 0x69u8, 0x6eu8, 0x66u8]) == 0x7369_6e66 && spec_entry_verdict(
            0x7369_6e66,
        ) is Drop,
        // uuid in an entry
        spec_code(seq![0x75u8, 0x75u8, 0x69u8, 0x64u8]) == 0x7575_6964 && spec_entry_verdict(
            0x7575_6964,
        ) is Drop,
        // udta in an entry
        spec_code(seq![0x75u8, 0x64u8, 0x74u8, 0x61u8]) == 0x7564_7461 && spec_entry_verdict(
            0x7564_7461,
        ) is Drop,
        // name in an entry
        spec_code(seq![0x6eu8, 0x61u8, 0x6du8, 0x65u8]) == 0x6e61_6d65 && spec_entry_verdict(
            0x6e61_6d65,
        ) is Drop,
        // mp4a
        spec_code(seq![0x6du8, 0x70u8, 0x34u8, 0x61u8]) == 0x6d70_3461 && spec_format_known(
            0x6d70_3461,
        ),
        // alac
        spec_code(seq![0x61u8, 0x6cu8, 0x61u8, 0x63u8]) == 0x616c_6163 && spec_format_known(
            0x616c_6163,
        ),
        // fLaC
        spec_code(seq![0x66u8, 0x4cu8, 0x61u8, 0x43u8]) == 0x664c_6143 && spec_format_known(
            0x664c_6143,
        ),
        // Opus
        spec_code(seq![0x4fu8, 0x70u8, 0x75u8, 0x73u8]) == 0x4f70_7573 && spec_format_known(
            0x4f70_7573,
        ),
        // ac-3
        spec_code(seq![0x61u8, 0x63u8, 0x2du8, 0x33u8]) == 0x6163_2d33 && spec_format_known(
            0x6163_2d33,
        ),
        // ec-3
        spec_code(seq![0x65u8, 0x63u8, 0x2du8, 0x33u8]) == 0x6563_2d33 && spec_format_known(
            0x6563_2d33,
        ),
        // samr, text
        !spec_format_known(0x7361_6d72) && !spec_format_known(0x7465_7874),
        // tref beside a track that is no sound, and a box that no list names
        spec_box_verdict(0x7472_6566, true) is Keep,
        spec_box_verdict(0x7564_7461, true) is Drop,
        spec_flac_in_box_verdict(0, false) is Keep && spec_flac_in_box_verdict(0, true) is Drop,
        spec_flac_in_box_verdict(1, true) is Empty && spec_flac_in_box_verdict(4, false) is Drop,
        spec_flac_in_box_verdict(6, false) is Drop,
        // soun, text, vide and none
        spec_code(seq![0x73u8, 0x6fu8, 0x75u8, 0x6eu8]) == 0x736f_756e && !spec_other_track(
            Some(0x736f_756eu32),
        ),
        spec_other_track(Some(0x7465_7874u32)) && spec_other_track(Some(0x7669_6465u32)),
        spec_other_track(None),
        // Three seconds at 44,100 with the 1,024 samples an AAC encoder adds,
        // shown whole; the same with its first two seconds or its last two cut.
        !spec_hidden_sound(133_324, 44_100, 1_024, 3_000, 1_000),
        spec_hidden_sound(133_324, 44_100, 88_200, 1_000, 1_000),
        spec_hidden_sound(133_324, 44_100, 1_024, 1_000, 1_000),
        // An edit without a length.
        !spec_hidden_sound(133_324, 44_100, 1_024, 0, 1_000),
{
}

} // verus!
