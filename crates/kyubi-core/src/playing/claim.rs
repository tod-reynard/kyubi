// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a plain file claims to be a video or a sound, by its declared type
//! and its name: VP-23 of component 168 of
//! [verification.md](../../../../docs/verification.md).
//!
//! A sender's program that doesn't know a kind of video sends it as a plain
//! file. The sender chooses both, so a claim says only what is offered. What
//! the file is, its process finds out.
use vstd::prelude::*;

use crate::text_file::claim::{characters, folded, last_dot};
#[cfg(verus_only)]
use crate::text_file::claim::{spec_folded, spec_last_dot};

verus! {

/// What a file's declared type and its name claim it to be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlayClaim {
    /// Nothing that plays.
    Nothing,
    /// A video.
    Video,
    /// A sound.
    Sound,
}

/// VP-23. The extensions of videos, in small letters. `ts` is TypeScript's.
pub closed spec fn spec_video_extension(ext: Seq<char>) -> bool {
    ||| ext == "mp4"@
    ||| ext == "m4v"@
    ||| ext == "mov"@
    ||| ext == "qt"@
    ||| ext == "mkv"@
    ||| ext == "webm"@
    ||| ext == "avi"@
    ||| ext == "divx"@
    ||| ext == "wmv"@
    ||| ext == "asf"@
    ||| ext == "flv"@
    ||| ext == "f4v"@
    ||| ext == "mpg"@
    ||| ext == "mpeg"@
    ||| ext == "mpe"@
    ||| ext == "m2v"@
    ||| ext == "vob"@
    ||| ext == "mts"@
    ||| ext == "m2ts"@
    ||| ext == "3gp"@
    ||| ext == "3g2"@
    ||| ext == "ogv"@
    ||| ext == "ogm"@
    ||| ext == "rm"@
    ||| ext == "rmvb"@
    ||| ext == "mxf"@
    ||| ext == "dv"@
    ||| ext == "nut"@
    ||| ext == "y4m"@
}

/// VP-23. The extensions of sounds, in small letters.
pub closed spec fn spec_sound_extension(ext: Seq<char>) -> bool {
    ||| ext == "mp3"@
    ||| ext == "mp2"@
    ||| ext == "m4a"@
    ||| ext == "m4b"@
    ||| ext == "aac"@
    ||| ext == "ogg"@
    ||| ext == "oga"@
    ||| ext == "opus"@
    ||| ext == "spx"@
    ||| ext == "flac"@
    ||| ext == "wav"@
    ||| ext == "wma"@
    ||| ext == "aif"@
    ||| ext == "aiff"@
    ||| ext == "ape"@
    ||| ext == "wv"@
    ||| ext == "tta"@
    ||| ext == "mka"@
    ||| ext == "amr"@
    ||| ext == "ac3"@
    ||| ext == "eac3"@
    ||| ext == "dts"@
    ||| ext == "caf"@
    ||| ext == "au"@
}

/// VP-23. Whether a declared type begins with `head`, in any ASCII case.
pub closed spec fn spec_begins(declared: Seq<char>, head: Seq<char>) -> bool {
    &&& declared.len() >= head.len()
    &&& spec_folded(declared.subrange(0, head.len() as int)) == head
}

/// VP-23. What a file claims to be: what its declared type says, and where that
/// is neither, what follows the last full stop of its name does.
pub closed spec fn spec_play_claim(name: Seq<char>, declared: Seq<char>) -> PlayClaim {
    if spec_begins(declared, "video/"@) {
        PlayClaim::Video
    } else if spec_begins(declared, "audio/"@) {
        PlayClaim::Sound
    } else {
        match spec_last_dot(name) {
            Some(at) => {
                let ext = spec_folded(name.subrange(at + 1, name.len() as int));
                if spec_video_extension(ext) {
                    PlayClaim::Video
                } else if spec_sound_extension(ext) {
                    PlayClaim::Sound
                } else {
                    PlayClaim::Nothing
                }
            },
            None => PlayClaim::Nothing,
        }
    }
}

fn video_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_video_extension(ext@),
{
    ext == "mp4" || ext == "m4v" || ext == "mov" || ext == "qt" || ext == "mkv" || ext == "webm"
        || ext == "avi" || ext == "divx" || ext == "wmv" || ext == "asf" || ext == "flv" || ext
        == "f4v" || ext == "mpg" || ext == "mpeg" || ext == "mpe" || ext == "m2v" || ext == "vob"
        || ext == "mts" || ext == "m2ts" || ext == "3gp" || ext == "3g2" || ext == "ogv" || ext
        == "ogm" || ext == "rm" || ext == "rmvb" || ext == "mxf" || ext == "dv" || ext == "nut"
        || ext == "y4m"
}

fn sound_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_sound_extension(ext@),
{
    ext == "mp3" || ext == "mp2" || ext == "m4a" || ext == "m4b" || ext == "aac" || ext == "ogg"
        || ext == "oga" || ext == "opus" || ext == "spx" || ext == "flac" || ext == "wav" || ext
        == "wma" || ext == "aif" || ext == "aiff" || ext == "ape" || ext == "wv" || ext == "tta"
        || ext == "mka" || ext == "amr" || ext == "ac3" || ext == "eac3" || ext == "dts" || ext
        == "caf" || ext == "au"
}

/// Says whether a plain file claims to be a video or a sound. `name` is its
/// name as the event gives it, and `declared` the event's `info.mimetype`, or
/// the empty text where it has none. A file that claims to be text
/// ([`crate::text_file::text_claim`]) is not asked about.
///
/// - VP-23: a type that begins with `video/` or `audio/`, in any ASCII case,
///   decides. Without one, the name's extension does, what follows its last
///   full stop, in any ASCII case.
/// - VP-23: no precondition, never panics.
pub fn play_claim(name: &str, declared: &str) -> (claim: PlayClaim)
    ensures
        claim == spec_play_claim(name@, declared@),
{
    let declared = characters(declared);
    if declared.len() >= 6 {
        let head = folded(declared.as_slice(), 0, 6);
        proof {
            reveal_strlit("video/");
            reveal_strlit("audio/");
        }
        if head.as_str() == "video/" {
            return PlayClaim::Video;
        }
        if head.as_str() == "audio/" {
            assert("video/"@[0] != "audio/"@[0]);
            return PlayClaim::Sound;
        }
    }
    proof {
        reveal_strlit("video/");
        reveal_strlit("audio/");
    }
    let name = characters(name);
    if let Some(at) = last_dot(name.as_slice()) {
        let ext = folded(name.as_slice(), at + 1, name.len());
        if video_extension(ext.as_str()) {
            PlayClaim::Video
        } else if sound_extension(ext.as_str()) {
            PlayClaim::Sound
        } else {
            PlayClaim::Nothing
        }
    } else {
        PlayClaim::Nothing
    }
}

} // verus!
