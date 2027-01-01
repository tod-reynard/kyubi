// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a file gives away: which files are looked at for metadata, which of
//! what they hold is shown, and when kyubi says something of it by itself.
//!
//! Component 125 of [verification.md](../../../docs/verification.md),
//! properties MX-1 to MX-15 (D580 to D582, D584). The shell
//!
//! - asks [`look`] of each message with a file that is drawn, and reads the
//!   file, or downloads it for this alone, only as the answer says;
//! - puts each picture that is to be downloaded into the account's [`Checks`],
//!   takes one at a time out of it, waits [`check_wait_ms`], and asks [`look`]
//!   again before it downloads;
//! - asks [`exif_kind`] for the kind of each EXIF tag a file holds, and
//!   [`track_kind`] for that of each entry of a video's track metadata;
//! - asks [`value_shown`] of each thing found, in the account's actor, so that
//!   a value that may not be shown never reaches the window;
//! - asks [`warns`] for the line under a message of the user's own, [`marks`]
//!   for the note a moderator sees, and [`may_tell`] for the draft to the
//!   sender;
//! - counts for the privacy dashboard with [`tally`].
//!
//! While a check of older pictures that the user started runs (D584), the shell
//! asks [`check_own_counted`] what the setting counts as for a picture the check
//! covers, gives that to [`look`], and waits [`older_wait_ms`] before each
//! download. It asks so only for the check's own list: the list of messages that
//! are drawn asks as if no check ran, also for a picture one covers. Such a
//! check has a [`Checks`] of its own, and [`Checks::left`] says how many of its
//! pictures are left.
//!
//! Right before each download for a look alone, a check's or not, the shell asks
//! [`may_fetch`], with what it keeps of the file as a [`Tried`]. When the
//! download has ended, [`kept_after`] says what it keeps from then on.
//!
//! No text and no value comes here, only which kinds of thing a file holds. A
//! list of kinds may name one more than once and in any order: only which are
//! in it counts. What says nothing of anybody (orientation, resolution, colour
//! profile, format versions) is not a kind, and the shell leaves it out. A file
//! whose metadata cannot be read holds [`TraceKind::Other`], never nothing.
//!
//! "Own" is said of the panel's account. A message of another account of the
//! same profile is somebody else's (D11).
use vstd::prelude::*;

verus! {

/// MX-1. Whether the value of a kind is shown of somebody else's file: it
/// tells which device was used, and nothing of a person, a place or a time.
pub closed spec fn spec_shown_of_others(kind: TraceKind) -> bool {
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

/// MX-1. Whether the value of a kind is shown.
pub closed spec fn spec_value_shown(kind: TraceKind, own: bool) -> bool {
    own || spec_shown_of_others(kind)
}

/// MX-9. The tags of the exposure, in the picture's own directory as in the
/// EXIF one.
pub closed spec fn spec_exposure_tag(tag: u16) -> bool {
    ||| tag == 0x829a
    ||| tag == 0x829d
    ||| tag == 0x8822
    ||| tag == 0x8827
    ||| 0x8830 <= tag <= 0x8835
    ||| 0x9201 <= tag <= 0x920a
    ||| tag == 0x9214
    ||| tag == 0xa20b
    ||| 0xa20e <= tag <= 0xa210
    ||| 0xa214 <= tag <= 0xa215
    ||| 0xa402 <= tag <= 0xa40a
    ||| tag == 0xa40c
}

/// MX-9. The tags that say nothing of anybody, in the picture's own directory
/// as in one after it: its size, its colours, its orientation, its resolution,
/// and where the EXIF and GPS directories stand.
pub closed spec fn spec_unnamed_tag(tag: u16) -> bool {
    ||| 0x100 <= tag <= 0x103
    ||| tag == 0x106
    ||| tag == 0x112
    ||| 0x115 <= tag <= 0x116
    ||| 0x11a <= tag <= 0x11c
    ||| tag == 0x128
    ||| tag == 0x12d
    ||| 0x13d <= tag <= 0x13f
    ||| 0x142 <= tag <= 0x143
    ||| 0x211 <= tag <= 0x214
    ||| tag == 0x8769
    ||| tag == 0x8825
}

/// MX-9. The kinds in the picture's own directory. A small copy may be named
/// there too, by where it stands and how long it is.
pub closed spec fn spec_image_kind(tag: u16) -> Option<TraceKind> {
    if tag == 0x10f || tag == 0x110 || tag == 0xc614 || tag == 0xc615 {
        Some(TraceKind::Camera)
    } else if tag == 0x132 {
        Some(TraceKind::Time)
    } else if tag == 0x13b || tag == 0x8298 || tag == 0x9c9d {
        Some(TraceKind::Person)
    } else if tag == 0x131 || tag == 0x13c {
        Some(TraceKind::Software)
    } else if tag == 0xc62f {
        Some(TraceKind::Serial)
    } else if spec_exposure_tag(tag) {
        Some(TraceKind::Exposure)
    } else if 0x201 <= tag <= 0x202 {
        Some(TraceKind::Thumbnail)
    } else if spec_unnamed_tag(tag) {
        None
    } else {
        Some(TraceKind::Other)
    }
}

/// MX-9. The kinds in the EXIF directory.
pub closed spec fn spec_exif_directory_kind(tag: u16) -> Option<TraceKind> {
    if spec_exposure_tag(tag) {
        Some(TraceKind::Exposure)
    } else if 0xa432 <= tag <= 0xa434 {
        Some(TraceKind::Lens)
    } else if tag == 0xa420 || tag == 0xa431 || tag == 0xa435 {
        Some(TraceKind::Serial)
    } else if tag == 0x882a || 0x9003 <= tag <= 0x9004 || 0x9010 <= tag <= 0x9012 || 0x9290 <= tag
        <= 0x9292 {
        Some(TraceKind::Time)
    } else if tag == 0xa430 || 0xa437 <= tag <= 0xa438 {
        Some(TraceKind::Person)
    } else if 0xa439 <= tag <= 0xa43c {
        Some(TraceKind::Software)
    } else if tag == 0x9000 || 0x9101 <= tag <= 0x9102 || 0xa000 <= tag <= 0xa003 || tag == 0xa005
        || tag == 0xa217 || 0xa300 <= tag <= 0xa302 || tag == 0xa401 || tag == 0xa500 {
        None
    } else {
        Some(TraceKind::Other)
    }
}

/// MX-9. The kinds in the GPS directory. An altitude is no place: phones write
/// an altitude of 0 where they write no place.
pub closed spec fn spec_gps_kind(tag: u16) -> Option<TraceKind> {
    if tag == 0x2 || tag == 0x4 || tag == 0x14 || tag == 0x16 || tag == 0x1c {
        Some(TraceKind::Place)
    } else if tag == 0x7 || tag == 0x1d {
        Some(TraceKind::Time)
    } else if tag <= 0x1 || tag == 0x3 || tag == 0x5 || 0x9 <= tag <= 0xa || tag == 0xc || tag
        == 0xe || tag == 0x10 || 0x12 <= tag <= 0x13 || tag == 0x15 || tag == 0x17 || tag == 0x19
        || tag == 0x1e {
        None
    } else {
        Some(TraceKind::Other)
    }
}

/// MX-9. The kinds in the interoperability directory.
pub closed spec fn spec_interop_kind(tag: u16) -> Option<TraceKind> {
    if 0x1 <= tag <= 0x2 || 0x1000 <= tag <= 0x1002 {
        None
    } else {
        Some(TraceKind::Other)
    }
}

/// MX-9. The kinds in a directory after the first and in what hangs from one.
/// The small copy is there where its data is: its strips, or its JPEG.
pub closed spec fn spec_later_kind(tag: u16) -> Option<TraceKind> {
    if tag == 0x111 || tag == 0x117 || 0x201 <= tag <= 0x202 {
        Some(TraceKind::Thumbnail)
    } else if spec_unnamed_tag(tag) {
        None
    } else {
        Some(TraceKind::Other)
    }
}

/// MX-9. The kind of an EXIF tag, by the directory it stands in; `None` for a
/// tag that says nothing of anybody.
pub closed spec fn spec_exif_kind(group: TagGroup, tag: u16) -> Option<TraceKind> {
    match group {
        TagGroup::Image => spec_image_kind(tag),
        TagGroup::Exif => spec_exif_directory_kind(tag),
        TagGroup::Gps => spec_gps_kind(tag),
        TagGroup::Interop => spec_interop_kind(tag),
        TagGroup::Thumbnail => spec_later_kind(tag),
    }
}

/// MX-9. The kind of an entry of a video's track metadata; `None` for one that
/// says nothing of anybody.
pub closed spec fn spec_track_kind(tag: TrackTag) -> Option<TraceKind> {
    match tag {
        TrackTag::Make | TrackTag::Model => Some(TraceKind::Camera),
        TrackTag::Software => Some(TraceKind::Software),
        TrackTag::CreateDate => Some(TraceKind::Time),
        TrackTag::DurationMs | TrackTag::Width | TrackTag::Height => None,
        TrackTag::Place => Some(TraceKind::Place),
        TrackTag::Author => Some(TraceKind::Person),
        TrackTag::Unknown => Some(TraceKind::Other),
    }
}

/// MX-2 and MX-4. Whether the account's own files are checked at all. A
/// setting that cannot be read counts as `downloaded`.
pub closed spec fn spec_checks_own(check_own: Option<CheckOwn>) -> bool {
    match check_own {
        Some(CheckOwn::Never) => false,
        Some(CheckOwn::Downloaded) | Some(CheckOwn::Fetch) | None => true,
    }
}

/// MX-2 and MX-3. How a file is looked at for kyubi's own warnings and marks,
/// whether or not the user has asked about it.
pub closed spec fn spec_looked_at_unasked(facts: LookFacts) -> Look {
    if facts.own {
        if !spec_checks_own(facts.check_own) {
            Look::No
        } else if facts.check_own == Some(CheckOwn::Fetch) && facts.image && match facts.size {
            Some(size) => size <= OWN_FETCH_BYTES,
            None => false,
        } && facts.loads && !facts.pending {
            Look::Fetch
        } else {
            Look::Here
        }
    } else if facts.mark == Some(true) && facts.may_delete {
        Look::Here
    } else {
        Look::No
    }
}

/// MX-2 and MX-3. How a file is looked at.
pub closed spec fn spec_look(facts: LookFacts) -> Look {
    let unasked = spec_looked_at_unasked(facts);
    if facts.asked && unasked is No {
        Look::Here
    } else {
        unasked
    }
}

/// MX-4. Whether a line under the message warns the user.
pub closed spec fn spec_warns(
    own: bool,
    check_own: Option<CheckOwn>,
    hidden: bool,
    kinds: Seq<TraceKind>,
) -> bool {
    own && spec_checks_own(check_own) && !hidden && kinds.len() > 0
}

/// MX-5. Whether a note in the message's head marks it for a moderator: a
/// kind is there whose value is held back.
pub closed spec fn spec_marks(
    own: bool,
    mark: Option<bool>,
    may_delete: bool,
    kinds: Seq<TraceKind>,
) -> bool {
    &&& mark == Some(true)
    &&& may_delete
    &&& exists|i: int| 0 <= i < kinds.len() && !spec_value_shown(#[trigger] kinds[i], own)
}

/// MX-6. Whether the user may start a draft to the sender.
pub closed spec fn spec_may_tell(
    own: bool,
    asked: bool,
    sender_known: bool,
    kinds: Seq<TraceKind>,
) -> bool {
    !own && asked && sender_known && kinds.len() > 0
}

/// The lists of kinds, one for each file, as sequences.
pub open spec fn spec_lists(files: Seq<Vec<TraceKind>>) -> Seq<Seq<TraceKind>> {
    Seq::new(files.len(), |i: int| files[i]@)
}

/// MX-7. How many of the files hold a place.
pub closed spec fn spec_places(files: Seq<Seq<TraceKind>>) -> nat
    decreases files.len(),
{
    if files.len() == 0 {
        0
    } else if files.last().contains(TraceKind::Place) {
        spec_places(files.drop_last()) + 1
    } else {
        spec_places(files.drop_last())
    }
}

/// MX-7. How many of the files hold something, and no place.
pub closed spec fn spec_others(files: Seq<Seq<TraceKind>>) -> nat
    decreases files.len(),
{
    if files.len() == 0 {
        0
    } else if files.last().len() > 0 && !files.last().contains(TraceKind::Place) {
        spec_others(files.drop_last()) + 1
    } else {
        spec_others(files.drop_last())
    }
}

/// MX-10. The queue after a file was asked for: at its end, unless the queue
/// holds it, it is under way, or a download was started for it before.
pub closed spec fn spec_after_want(checks: ChecksModel, id: u64) -> ChecksModel {
    if checks.queued.contains(id) || checks.asked.contains(id) || checks.running == Some(id) {
        checks
    } else {
        ChecksModel { queued: checks.queued.push(id), ..checks }
    }
}

/// MX-10. The file that is given out next: none while one is under way or
/// nothing is queued, and otherwise the one that was queued first.
pub closed spec fn spec_given(checks: ChecksModel) -> Option<u64> {
    if checks.running is None && checks.queued.len() > 0 {
        Some(checks.queued.first())
    } else {
        None
    }
}

/// MX-10. The queue after the next file was asked for.
pub closed spec fn spec_after_next(checks: ChecksModel) -> ChecksModel {
    match spec_given(checks) {
        Some(id) => ChecksModel { queued: checks.queued.drop_first(), running: Some(id), ..checks },
        None => checks,
    }
}

/// MX-10. The queue after a file was said to have ended: the same, unless it is
/// the one under way.
pub closed spec fn spec_after_end(checks: ChecksModel, id: u64, asked_server: bool) -> ChecksModel {
    if checks.running != Some(id) {
        checks
    } else if asked_server {
        ChecksModel { running: None, asked: checks.asked.push(id), ..checks }
    } else {
        ChecksModel { running: None, ..checks }
    }
}

/// MX-10. The queue after some calls, in order.
pub closed spec fn spec_after(checks: ChecksModel, calls: Seq<CheckCall>) -> ChecksModel
    decreases calls.len(),
{
    if calls.len() == 0 {
        checks
    } else {
        let before = spec_after(checks, calls.drop_last());
        match calls.last() {
            CheckCall::Want(id) => spec_after_want(before, id),
            CheckCall::Next => spec_after_next(before),
            CheckCall::Ended(id, asked_server) => spec_after_end(before, id, asked_server),
        }
    }
}

/// MX-10. The files that some calls gave out, in order.
pub closed spec fn spec_all_given(checks: ChecksModel, calls: Seq<CheckCall>) -> Seq<u64>
    decreases calls.len(),
{
    if calls.len() == 0 {
        Seq::empty()
    } else {
        let given = spec_all_given(checks, calls.drop_last());
        match (calls.last(), spec_given(spec_after(checks, calls.drop_last()))) {
            (CheckCall::Next, Some(id)) => given.push(id),
            _ => given,
        }
    }
}

/// MX-10. The files that some calls put into the queue, in order: those that
/// were asked for when they were neither queued, nor under way, nor known.
pub closed spec fn spec_all_queued(checks: ChecksModel, calls: Seq<CheckCall>) -> Seq<u64>
    decreases calls.len(),
{
    if calls.len() == 0 {
        Seq::empty()
    } else {
        let queued = spec_all_queued(checks, calls.drop_last());
        let before = spec_after(checks, calls.drop_last());
        match calls.last() {
            CheckCall::Want(id) if !before.queued.contains(id) && before.running != Some(id)
                && !before.asked.contains(id) => queued.push(id),
            _ => queued,
        }
    }
}

/// MX-11. The wait before a download, in milliseconds.
pub closed spec fn spec_check_wait_ms(random: u64) -> int {
    30_000 + random as int % 270_001
}

/// MX-12. What `check_own` counts as for one picture. `covered` says that a
/// check the user started runs and covers it.
pub closed spec fn spec_check_own_counted(check_own: Option<CheckOwn>, covered: bool) -> Option<
    CheckOwn,
> {
    match check_own {
        Some(CheckOwn::Downloaded) if covered => Some(CheckOwn::Fetch),
        other => other,
    }
}

/// MX-13. The wait before a download of a check the user started, in
/// milliseconds.
pub closed spec fn spec_older_wait_ms(random: u64) -> int {
    2_000 + random as int % 8_001
}

/// MX-14. Whether a download for a look alone may start: one at a time, as
/// [`look`] says, by who asks for it.
pub closed spec fn spec_may_fetch(how: Look, tried: Tried, asker: Asker, busy: bool) -> bool {
    &&& how is Fetch
    &&& !busy
    &&& match asker {
        Asker::Drawn { .. } => tried is No,
        Asker::Older { check, runs } => runs && match tried {
            Tried::No => true,
            Tried::Failed { check: failed } => failed < check,
            Tried::Running | Tried::Done => false,
        },
    }
}

/// MX-14. The number a download is kept under when it fails: that of the check
/// it was for, and for a message that is drawn that of the newest check when the
/// download was started, so that only a later check tries it again.
pub closed spec fn spec_number(asker: Asker) -> u64 {
    match asker {
        Asker::Drawn { newest } => newest,
        Asker::Older { check, .. } => check,
    }
}

/// MX-14. What the shell keeps of a file whose download has ended.
pub closed spec fn spec_kept_after(asker: Asker, end: End) -> Tried {
    match end {
        End::Failed => Tried::Failed { check: spec_number(asker) },
        End::Arrived | End::TooLarge => Tried::Done,
    }
}

/// MX-14. What the shell keeps of one file after some calls, in order, from
/// when no download was started for it: [`Tried::Running`] as soon as one may
/// start, and what [`kept_after`] says when it ends.
pub closed spec fn spec_kept(calls: Seq<FetchCall>) -> Kept
    decreases calls.len(),
{
    if calls.len() == 0 {
        Kept { tried: Tried::No, asker: Asker::Drawn { newest: 0 } }
    } else {
        let before = spec_kept(calls.drop_last());
        match calls.last() {
            FetchCall::Asked { how, asker, busy } => if spec_may_fetch(
                how,
                before.tried,
                asker,
                busy,
            ) {
                Kept { tried: Tried::Running, asker }
            } else {
                before
            },
            FetchCall::Ended { end } => if before.tried is Running {
                Kept { tried: spec_kept_after(before.asker, end), ..before }
            } else {
                before
            },
        }
    }
}

/// MX-14. Whether the call at `at` starts a download of the file.
pub closed spec fn spec_starts(calls: Seq<FetchCall>, at: int) -> bool {
    match calls[at] {
        FetchCall::Asked { how, asker, busy } => spec_may_fetch(
            how,
            spec_kept(calls.take(at)).tried,
            asker,
            busy,
        ),
        FetchCall::Ended { .. } => false,
    }
}

/// MX-15. How many files of a queue have not ended: those that wait, and the
/// one under way.
pub closed spec fn spec_left(checks: ChecksModel) -> nat {
    match checks.running {
        Some(_) => checks.queued.len() + 1,
        None => checks.queued.len(),
    }
}

/// The most bytes a picture of the account's own has, as declared and as it
/// arrives, when it is downloaded only to be looked at (D581): 8 MiB, as for a
/// preview without a click. [`look`] sees only what is declared; the shell
/// holds the body to it.
pub const OWN_FETCH_BYTES: u64 = 8 * 1024 * 1024;

/// A kind of thing a file can give away (D580).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    /// Where it was made.
    Place,
    /// When it was made or changed.
    Time,
    /// A serial number, of a camera, a lens or a body.
    Serial,
    /// A person: an artist, an owner, a copyright.
    Person,
    /// The software that wrote it.
    Software,
    /// A small copy of the picture, which may show what was cut from it.
    Thumbnail,
    /// Other data, which kyubi names and does not read.
    Other,
    /// The camera's or phone's make and model.
    Camera,
    /// The lens.
    Lens,
    /// The exposure.
    Exposure,
}

/// Where an EXIF tag stands: one number means different things in different
/// directories.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TagGroup {
    /// The TIFF directory of the picture itself (IFD0).
    Image,
    /// The EXIF directory.
    Exif,
    /// The GPS directory.
    Gps,
    /// The interoperability directory.
    Interop,
    /// Every directory after the first, and what hangs from one: IFD1, which
    /// describes the small copy of the picture, any that follows it, and an
    /// EXIF, GPS or interoperability directory that one of them points to.
    Thumbnail,
}

/// An entry of a video's track metadata (MP4 and `QuickTime`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrackTag {
    /// The maker of the camera or phone.
    Make,
    /// Its model.
    Model,
    /// The software that wrote it.
    Software,
    /// When it was made.
    CreateDate,
    /// How long it is.
    DurationMs,
    /// How wide it is.
    Width,
    /// How high it is.
    Height,
    /// Where it was made.
    Place,
    /// Who made it.
    Author,
    /// Any other entry.
    Unknown,
}

/// What `privacy.media.check_own` says of the account's own files (D581).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CheckOwn {
    /// They are not checked.
    Never,
    /// Those that are on this computer anyway are.
    Downloaded,
    /// The account's own pictures are downloaded for it too.
    Fetch,
}

/// What [`look`] is asked about a message with a file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LookFacts {
    /// The message is one of the panel's own account.
    pub own: bool,
    /// The user has the file's details open.
    pub asked: bool,
    /// `privacy.media.check_own`; `None` when it cannot be read.
    pub check_own: Option<CheckOwn>,
    /// `privacy.media.mark_exposed`; `None` when it cannot be read.
    pub mark: Option<bool>,
    /// The account may delete other people's messages in the room.
    pub may_delete: bool,
    /// The message is a picture: an image message, or a file message that
    /// declares an image type, unless it declares a type kyubi does not read
    /// for this. It reads JPEG, PNG, WebP, HEIC and AVIF. An image message that
    /// declares no type counts.
    pub image: bool,
    /// The size its event declares, in bytes; `None` when it declares none.
    pub size: Option<u64>,
    /// `egress::media_loads` lets the room's media load without a click. It is
    /// asked with `clicked: false`, also while the details are open. Only a
    /// check the user started, while it runs and for its own list, asks with
    /// `clicked: true`, since starting it is the click (D584).
    pub loads: bool,
    /// The message is still being sent, so that the server has nothing to
    /// download yet.
    pub pending: bool,
}

/// How a message's file is looked at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Not at all.
    No,
    /// Only if this computer has it whole. Nothing is downloaded for it.
    Here,
    /// If this computer has it whole, and otherwise it is downloaded.
    Fetch,
}

/// What the shell keeps of a file of the account's own: whether a download for
/// a look alone was started for it, and what came of it. It keeps one for each
/// file for as long as the account's actor lives, whoever asked for the
/// download, and nothing but a download changes it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tried {
    /// None was started.
    No,
    /// One is under way.
    Running,
    /// One arrived, or was too large. Another would bring the same.
    Done,
    /// The last one failed.
    Failed {
        /// The number of the check it was for; for a message that is drawn, that
        /// of the newest check started when the download was. Only a check with
        /// a higher number tries the file again.
        check: u64,
    },
}

/// How a download for a look alone ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It arrived whole.
    Arrived,
    /// It brought more than [`OWN_FETCH_BYTES`], and nothing of it was kept.
    TooLarge,
    /// It failed in any other way.
    Failed,
}

/// For whom a file would be downloaded to be looked at.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    /// For a message that is drawn, under `fetch` (D581).
    Drawn {
        /// The number of the newest check of older pictures started since the
        /// account's actor started, whether it runs or not; 0 before the first.
        newest: u64,
    },
    /// For a check of older pictures that the user started (D584).
    Older {
        /// The number of the check: 1 for the first since the account's actor
        /// started, and one more for each that follows.
        check: u64,
        /// It runs: it has neither been stopped nor ended.
        runs: bool,
    },
}

/// What is kept of one file, for the properties of a whole run of calls.
pub ghost struct Kept {
    /// What [`may_fetch`] is told.
    pub tried: Tried,
    /// For whom the last download was started, as [`may_fetch`] was told.
    pub asker: Asker,
}

/// One thing that happens to a file, for the properties of a whole run of them.
pub ghost enum FetchCall {
    /// [`may_fetch`] is asked, and the download is started if it says so.
    Asked {
        /// What [`look`] says of the file then.
        how: Look,
        /// Who asks.
        asker: Asker,
        /// Whether a download for a look is under way for the account.
        busy: bool,
    },
    /// The download under way has ended, and what [`kept_after`] says is kept.
    Ended {
        /// How it ended.
        end: End,
    },
}

/// How many of the account's own files were looked at, and what they hold.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    /// How many were looked at.
    pub looked: usize,
    /// How many of these hold a place.
    pub places: usize,
    /// How many of these hold something else, and no place.
    pub others: usize,
}

/// The account's own pictures that are to be downloaded to be looked at
/// (D581): those that wait, the one under way, and those a download was started
/// for. Each account has one for the messages that are drawn, for as long as its
/// actor lives, and one more for each check of older pictures, until that ends
/// (D584). A new one starts empty, and none knows of another: that a file is
/// not downloaded for both is [`may_fetch`]'s. A file is named by a number that
/// the shell gives it, the same one for as long as the `Checks` lives.
pub struct Checks {
    /// Those that wait, the oldest first.
    queued: Vec<u64>,
    /// The one under way.
    running: Option<u64>,
    /// Those a download was started for, in the order in which that ended.
    asked: Vec<u64>,
}

/// A [`Checks`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct ChecksModel {
    /// Those that wait, the oldest first.
    pub queued: Seq<u64>,
    /// The one under way.
    pub running: Option<u64>,
    /// Those a download was started for.
    pub asked: Seq<u64>,
}

/// One call of a [`Checks`], for the properties of a whole run of them.
pub ghost enum CheckCall {
    /// [`Checks::want`], of this file.
    Want(u64),
    /// [`Checks::next`].
    Next,
    /// [`Checks::ended`], of this file, with whether a download was started.
    Ended(u64, bool),
}

impl View for Checks {
    type V = ChecksModel;

    closed spec fn view(&self) -> ChecksModel {
        ChecksModel { queued: self.queued@, running: self.running, asked: self.asked@ }
    }
}

impl Checks {
    /// MX-10. No file is queued twice, and none is queued that is under way or
    /// that a download was started for. None was started before for the one
    /// under way.
    #[verifier::type_invariant]
    closed spec fn inv(&self) -> bool {
        &&& self@.queued.no_duplicates()
        &&& forall|id: u64| #[trigger]
            self@.queued.contains(id) ==> !self@.asked.contains(id) && self@.running != Some(id)
        &&& self@.running matches Some(id) ==> !self@.asked.contains(id)
    }

    /// MX-10. Nothing is queued, under way or known, as when kyubi starts.
    #[expect(
        clippy::new_without_default,
        reason = "the shell makes one for each account, and asks for it by name"
    )]
    pub fn new() -> (r: Checks)
        ensures
            r@.queued == Seq::<u64>::empty(),
            r@.running is None,
            r@.asked == Seq::<u64>::empty(),
    {
        Checks { queued: Vec::new(), running: None, asked: Vec::new() }
    }

    /// Asks for a file to be downloaded, when its turn comes.
    ///
    /// - MX-10: it goes to the end of the queue, unless it is queued already,
    ///   is under way, or a download was started for it before. Nothing else
    ///   changes.
    /// - MX-8: the function has no precondition and never panics.
    pub fn want(&mut self, id: u64)
        ensures
            final(self)@ == spec_after_want(old(self)@, id),
            // MX-10. Queued, exactly when it is new,
            !old(self)@.queued.contains(id) && !old(self)@.asked.contains(id) && old(self)@.running
                != Some(id) ==> final(self)@.queued == old(self)@.queued.push(id),
            old(self)@.queued.contains(id) || old(self)@.asked.contains(id) || old(self)@.running
                == Some(id) ==> final(self)@.queued == old(self)@.queued,
            // and nothing else changes.
            final(self)@.running == old(self)@.running,
            final(self)@.asked == old(self)@.asked,
    {
        proof {
            use_type_invariant(&*self);
            lemma_queued_once_more(self@.queued, id);
        }
        let known = holds(self.queued.as_slice(), id) || holds(self.asked.as_slice(), id)
            || is_file(self.running, id);
        if !known {
            let mut queued: Vec<u64> = Vec::new();
            core::mem::swap(&mut queued, &mut self.queued);
            queued.push(id);
            self.queued = queued;
        }
    }

    /// Takes the file whose turn it is. The shell then waits
    /// [`check_wait_ms`], or [`older_wait_ms`] for a check the user started,
    /// asks `egress::media_loads` and [`look`] once more and then
    /// [`may_fetch`], downloads the file if that allows it, and calls
    /// [`Checks::ended`] with the same number, whatever came of it.
    ///
    /// - MX-10: `None` while one is under way, and when nothing is queued.
    ///   Otherwise the one that was queued first, which is then under way. No
    ///   download was ever started for it before.
    /// - MX-8: the function has no precondition and never panics.
    #[expect(
        clippy::should_implement_trait,
        reason = "it is no iterator: after `None` it may give a file again"
    )]
    pub fn next(&mut self) -> (r: Option<u64>)
        ensures
            r == spec_given(old(self)@),
            final(self)@ == spec_after_next(old(self)@),
            // MX-10. One at a time.
            old(self)@.running is Some ==> r is None && final(self)@.running == old(self)@.running,
            r is None <==> old(self)@.running is Some || old(self)@.queued.len() == 0,
            r is None ==> final(self)@.queued == old(self)@.queued && final(self)@.running == old(
                self,
            )@.running,
            // The oldest, and the others stay in their order.
            r matches Some(id) ==> old(self)@.queued == seq![id] + final(self)@.queued
                && final(self)@.running == Some(id),
            // Never one a download was started for, and never one still queued.
            r matches Some(id) ==> !old(self)@.asked.contains(id) && !final(self)@.queued.contains(
                id,
            ),
            final(self)@.asked == old(self)@.asked,
    {
        if self.running.is_some() || self.queued.is_empty() {
            return None;
        }
        proof {
            use_type_invariant(&*self);
            lemma_first_taken_out(self@.queued);
        }
        let mut queued: Vec<u64> = Vec::new();
        core::mem::swap(&mut queued, &mut self.queued);
        let id = queued.remove(0);
        self.running = Some(id);
        self.queued = queued;
        Some(id)
    }

    /// Says that the file `id` has ended. `asked_server` says that a download
    /// was started for it, whatever came of it, also when no server was reached.
    /// It is false only when none was started, because the rules had changed or
    /// the file was here after all.
    ///
    /// - MX-10: nothing changes unless `id` is the one under way. If it is,
    ///   nothing is under way any more. If a download was started, the file is
    ///   never given out again; otherwise it is forgotten, and may be asked for
    ///   once more. What is queued stays.
    /// - MX-8: the function has no precondition and never panics.
    pub fn ended(&mut self, id: u64, asked_server: bool)
        ensures
            final(self)@ == spec_after_end(old(self)@, id, asked_server),
            // MX-10. Another file, or none under way: nothing changes.
            old(self)@.running != Some(id) ==> final(self)@.running == old(self)@.running
                && final(self)@.asked == old(self)@.asked,
            // The one under way.
            old(self)@.running == Some(id) ==> final(self)@.running is None,
            old(self)@.running == Some(id) && asked_server ==> final(self)@.asked == old(
                self,
            )@.asked.push(id),
            old(self)@.running == Some(id) && !asked_server ==> final(self)@.asked == old(
                self,
            )@.asked,
            // What is queued stays in any case.
            final(self)@.queued == old(self)@.queued,
    {
        proof {
            use_type_invariant(&*self);
        }
        if is_file(self.running, id) {
            self.running = None;
            if asked_server {
                let mut asked: Vec<u64> = Vec::new();
                core::mem::swap(&mut asked, &mut self.asked);
                asked.push(id);
                self.asked = asked;
            }
        }
    }

    /// Counts the files that have not ended, for what the user sees of a check
    /// they started.
    ///
    /// - MX-15: those that wait, and the one under way. A count that no `usize`
    ///   holds, which no memory holds either, is the largest there is.
    /// - MX-8: the function has no precondition and never panics.
    pub fn left(&self) -> (n: usize)
        ensures
            spec_left(self@) <= usize::MAX ==> n == spec_left(self@),
            spec_left(self@) > usize::MAX ==> n == usize::MAX,
            // MX-15. In the lists,
            self@.running is None ==> n == self@.queued.len(),
            self@.running is Some && self@.queued.len() < usize::MAX ==> n == self@.queued.len()
                + 1,
            // and none exactly when nothing waits and nothing is under way.
            n == 0 <==> self@.queued == Seq::<u64>::empty() && self@.running is None,
    {
        assert(self@.queued.len() == 0 <==> self@.queued =~= Seq::<u64>::empty());
        if self.running.is_some() {
            self.queued.len().saturating_add(1)
        } else {
            self.queued.len()
        }
    }
}

/// Whether `list` holds the file `id`.
fn holds(list: &[u64], id: u64) -> (found: bool)
    ensures
        found == list@.contains(id),
{
    let mut i: usize = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|j: int| 0 <= j < i ==> list@[j] != id,
        decreases list@.len() - i,
    {
        if list[i] == id {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the file under way, if there is one, is `id`.
fn is_file(running: Option<u64>, id: u64) -> (r: bool)
    ensures
        r == (running == Some(id)),
{
    match running {
        Some(other) => other == id,
        None => false,
    }
}

/// MX-10. A file that is not queued goes to the end, and none is queued twice.
proof fn lemma_queued_once_more(queued: Seq<u64>, id: u64)
    requires
        queued.no_duplicates(),
    ensures
        !queued.contains(id) ==> queued.push(id).no_duplicates(),
        forall|x: u64| #[trigger] queued.push(id).contains(x) <==> x == id || queued.contains(x),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

}

/// MX-10. The first of a queue is no longer in it once it is taken out, and
/// the others stay as they were.
proof fn lemma_first_taken_out(queued: Seq<u64>)
    requires
        queued.no_duplicates(),
        queued.len() > 0,
    ensures
        queued.remove(0) == queued.drop_first(),
        queued == seq![queued[0]] + queued.drop_first(),
        queued.contains(queued[0]),
        queued.drop_first().no_duplicates(),
        !queued.drop_first().contains(queued[0]),
        forall|x: u64| #[trigger] queued.drop_first().contains(x) ==> queued.contains(x),
{
}

/// Decides how long the shell waits before it downloads a picture of the
/// account's own to look at it, in milliseconds, from a number it drew from the
/// operating system.
///
/// - MX-11: from half a minute to five minutes, both included, and each wait
///   between them is some number's.
/// - MX-8: the function has no precondition and never panics.
pub fn check_wait_ms(random: u64) -> (r: u64)
    ensures
        r == spec_check_wait_ms(random),
        30_000 <= r <= 300_000,
        random <= 270_000 ==> r == random + 30_000,
{
    30_000 + random % 270_001
}

/// Decides how long the shell waits before each download of a check the user
/// started, in milliseconds, from a number it drew from the operating system.
///
/// - MX-13: from two to ten seconds, both included, and each wait between them
///   is some number's.
/// - MX-8: the function has no precondition and never panics.
pub fn older_wait_ms(random: u64) -> (r: u64)
    ensures
        r == spec_older_wait_ms(random),
        2_000 <= r <= 10_000,
        random <= 8_000 ==> r == random + 2_000,
{
    2_000 + random % 8_001
}

/// Decides which kind of thing an EXIF tag gives away, by the directory it
/// stands in. The shell drops a tag without a value before it asks.
///
/// - MX-9: `None` only for what says nothing of anybody. A tag that is in no
///   list below is [`TraceKind::Other`], so that a value kyubi does not know
///   is never one that is shown (MX-1).
/// - MX-8: the function has no precondition and never panics.
pub fn exif_kind(group: TagGroup, tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_exif_kind(group, tag),
        // MX-9. The three kinds whose value is shown of somebody else's file.
        r == Some(TraceKind::Camera) <==> group is Image && (tag == 0x10f || tag == 0x110 || tag
            == 0xc614 || tag == 0xc615),
        r == Some(TraceKind::Lens) <==> group is Exif && (tag == 0xa432 || tag == 0xa433 || tag
            == 0xa434),
        r == Some(TraceKind::Exposure) <==> (group is Exif || group is Image) && (tag == 0x829a
            || tag == 0x829d || tag == 0x8822 || tag == 0x8827 || tag == 0x8830 || tag == 0x8831
            || tag == 0x8832 || tag == 0x8833 || tag == 0x8834 || tag == 0x8835 || tag == 0x9201
            || tag == 0x9202 || tag == 0x9203 || tag == 0x9204 || tag == 0x9205 || tag == 0x9206
            || tag == 0x9207 || tag == 0x9208 || tag == 0x9209 || tag == 0x920a || tag == 0x9214
            || tag == 0xa20b || tag == 0xa20e || tag == 0xa20f || tag == 0xa210 || tag == 0xa214
            || tag == 0xa215 || tag == 0xa402 || tag == 0xa403 || tag == 0xa404 || tag == 0xa405
            || tag == 0xa406 || tag == 0xa407 || tag == 0xa408 || tag == 0xa409 || tag == 0xa40a
            || tag == 0xa40c),
        // The kinds that are held back.
        r == Some(TraceKind::Place) <==> group is Gps && (tag == 0x2 || tag == 0x4 || tag == 0x14
            || tag == 0x16 || tag == 0x1c),
        r == Some(TraceKind::Time) <==> {
            ||| group is Image && tag == 0x132
            ||| group is Exif && (tag == 0x882a || tag == 0x9003 || tag == 0x9004 || tag == 0x9010
                || tag == 0x9011 || tag == 0x9012 || tag == 0x9290 || tag == 0x9291 || tag
                == 0x9292)
            ||| group is Gps && (tag == 0x7 || tag == 0x1d)
        },
        r == Some(TraceKind::Serial) <==> {
            ||| group is Image && tag == 0xc62f
            ||| group is Exif && (tag == 0xa420 || tag == 0xa431 || tag == 0xa435)
        },
        r == Some(TraceKind::Person) <==> {
            ||| group is Image && (tag == 0x13b || tag == 0x8298 || tag == 0x9c9d)
            ||| group is Exif && (tag == 0xa430 || tag == 0xa437 || tag == 0xa438)
        },
        r == Some(TraceKind::Software) <==> {
            ||| group is Image && (tag == 0x131 || tag == 0x13c)
            ||| group is Exif && (tag == 0xa439 || tag == 0xa43a || tag == 0xa43b || tag == 0xa43c)
        },
        // The small copy, where its data is said to be. Everything else of a
        // directory after the first is `Other` or says nothing.
        r == Some(TraceKind::Thumbnail) <==> {
            ||| group is Image && (tag == 0x201 || tag == 0x202)
            ||| group is Thumbnail && (tag == 0x111 || tag == 0x117 || tag == 0x201 || tag == 0x202)
        },
        // What says nothing of anybody. Every other tag is `Other`.
        r is None <==> {
            ||| (group is Image || group is Thumbnail) && (tag == 0x100 || tag == 0x101 || tag
                == 0x102 || tag == 0x103 || tag == 0x106 || tag == 0x112 || tag == 0x115 || tag
                == 0x116 || tag == 0x11a || tag == 0x11b || tag == 0x11c || tag == 0x128 || tag
                == 0x12d || tag == 0x13d || tag == 0x13e || tag == 0x13f || tag == 0x142 || tag
                == 0x143 || tag == 0x211 || tag == 0x212 || tag == 0x213 || tag == 0x214 || tag
                == 0x8769 || tag == 0x8825)
            ||| group is Exif && (tag == 0x9000 || tag == 0x9101 || tag == 0x9102 || tag == 0xa000
                || tag == 0xa001 || tag == 0xa002 || tag == 0xa003 || tag == 0xa005 || tag == 0xa217
                || tag == 0xa300 || tag == 0xa301 || tag == 0xa302 || tag == 0xa401 || tag
                == 0xa500)
            ||| group is Gps && (tag == 0x0 || tag == 0x1 || tag == 0x3 || tag == 0x5 || tag == 0x9
                || tag == 0xa || tag == 0xc || tag == 0xe || tag == 0x10 || tag == 0x12 || tag
                == 0x13 || tag == 0x15 || tag == 0x17 || tag == 0x19 || tag == 0x1e)
            ||| group is Interop && (tag == 0x1 || tag == 0x2 || tag == 0x1000 || tag == 0x1001
                || tag == 0x1002)
        },
{
    match group {
        TagGroup::Image => image_kind(tag),
        TagGroup::Exif => exif_directory_kind(tag),
        TagGroup::Gps => gps_kind(tag),
        TagGroup::Interop => interop_kind(tag),
        TagGroup::Thumbnail => later_kind(tag),
    }
}

/// MX-9. Whether a tag is one of the exposure's.
fn is_exposure_tag(tag: u16) -> (r: bool)
    ensures
        r == spec_exposure_tag(tag),
{
    matches!(
        tag,
        0x829a | 0x829d | 0x8822 | 0x8827 | 0x8830..=0x8835 | 0x9201..=0x920a | 0x9214 | 0xa20b
            | 0xa20e..=0xa210 | 0xa214 | 0xa215 | 0xa402..=0xa40a | 0xa40c
    )
}

/// MX-9. Whether a tag of the picture's own directory, or of one after it,
/// says nothing of anybody.
fn is_unnamed_tag(tag: u16) -> (r: bool)
    ensures
        r == spec_unnamed_tag(tag),
{
    matches!(
        tag,
        0x100..=0x103 | 0x106 | 0x112 | 0x115 | 0x116 | 0x11a..=0x11c | 0x128 | 0x12d
            | 0x13d..=0x13f | 0x142 | 0x143 | 0x211..=0x214 | 0x8769 | 0x8825
    )
}

/// MX-9. The kind of a tag in the picture's own directory.
fn image_kind(tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_image_kind(tag),
{
    match tag {
        0x10f | 0x110 | 0xc614 | 0xc615 => Some(TraceKind::Camera),
        0x132 => Some(TraceKind::Time),
        0x13b | 0x8298 | 0x9c9d => Some(TraceKind::Person),
        0x131 | 0x13c => Some(TraceKind::Software),
        0xc62f => Some(TraceKind::Serial),
        0x201 | 0x202 => Some(TraceKind::Thumbnail),
        _ if is_exposure_tag(tag) => Some(TraceKind::Exposure),
        _ if is_unnamed_tag(tag) => None,
        _ => Some(TraceKind::Other),
    }
}

/// MX-9. The kind of a tag in the EXIF directory.
fn exif_directory_kind(tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_exif_directory_kind(tag),
{
    match tag {
        0xa432..=0xa434 => Some(TraceKind::Lens),
        0xa420 | 0xa431 | 0xa435 => Some(TraceKind::Serial),
        0x882a | 0x9003 | 0x9004 | 0x9010 | 0x9011 | 0x9012 | 0x9290 | 0x9291 | 0x9292 => Some(
            TraceKind::Time,
        ),
        0xa430 | 0xa437 | 0xa438 => Some(TraceKind::Person),
        0xa439..=0xa43c => Some(TraceKind::Software),
        0x9000
        | 0x9101
        | 0x9102
        | 0xa000
        | 0xa001
        | 0xa002
        | 0xa003
        | 0xa005
        | 0xa217
        | 0xa300
        | 0xa301
        | 0xa302
        | 0xa401
        | 0xa500 => None,
        _ if is_exposure_tag(tag) => Some(TraceKind::Exposure),
        _ => Some(TraceKind::Other),
    }
}

/// MX-9. The kind of a tag in the GPS directory.
fn gps_kind(tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_gps_kind(tag),
{
    match tag {
        0x2 | 0x4 | 0x14 | 0x16 | 0x1c => Some(TraceKind::Place),
        0x7 | 0x1d => Some(TraceKind::Time),
        0x0
        | 0x1
        | 0x3
        | 0x5
        | 0x9
        | 0xa
        | 0xc
        | 0xe
        | 0x10
        | 0x12
        | 0x13
        | 0x15
        | 0x17
        | 0x19
        | 0x1e => None,
        _ => Some(TraceKind::Other),
    }
}

/// MX-9. The kind of a tag in the interoperability directory.
fn interop_kind(tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_interop_kind(tag),
{
    match tag {
        0x1 | 0x2 | 0x1000 | 0x1001 | 0x1002 => None,
        _ => Some(TraceKind::Other),
    }
}

/// MX-9. The kind of a tag in a directory after the first.
fn later_kind(tag: u16) -> (r: Option<TraceKind>)
    ensures
        r == spec_later_kind(tag),
{
    match tag {
        0x111 | 0x117 | 0x201 | 0x202 => Some(TraceKind::Thumbnail),
        _ if is_unnamed_tag(tag) => None,
        _ => Some(TraceKind::Other),
    }
}

/// Decides which kind of thing an entry of a video's track metadata gives away.
/// The shell drops an entry without a value before it asks.
///
/// - MX-9: `None` only for how long, how wide and how high the video is. An
///   entry kyubi does not know is [`TraceKind::Other`].
/// - MX-8: the function has no precondition and never panics.
pub fn track_kind(tag: TrackTag) -> (r: Option<TraceKind>)
    ensures
        r == spec_track_kind(tag),
        // MX-9. The one kind whose value is shown of somebody else's file.
        r == Some(TraceKind::Camera) <==> tag == TrackTag::Make || tag == TrackTag::Model,
        // The kinds that are held back.
        r == Some(TraceKind::Place) <==> tag == TrackTag::Place,
        r == Some(TraceKind::Time) <==> tag == TrackTag::CreateDate,
        r == Some(TraceKind::Person) <==> tag == TrackTag::Author,
        r == Some(TraceKind::Software) <==> tag == TrackTag::Software,
        r == Some(TraceKind::Other) <==> tag == TrackTag::Unknown,
        // What says nothing of anybody.
        r is None <==> tag == TrackTag::DurationMs || tag == TrackTag::Width || tag
            == TrackTag::Height,
{
    match tag {
        TrackTag::Make | TrackTag::Model => Some(TraceKind::Camera),
        TrackTag::Software => Some(TraceKind::Software),
        TrackTag::CreateDate => Some(TraceKind::Time),
        TrackTag::DurationMs | TrackTag::Width | TrackTag::Height => None,
        TrackTag::Place => Some(TraceKind::Place),
        TrackTag::Author => Some(TraceKind::Person),
        TrackTag::Unknown => Some(TraceKind::Other),
    }
}

/// Decides whether a value found in a file may leave the account's actor for
/// the window. `own` says that the message is one of the panel's own account.
///
/// - MX-1: every value of an own file is shown. Of somebody else's the camera,
///   the lens and the exposure are, and nothing else.
/// - MX-8: the function has no precondition and never panics.
pub fn value_shown(kind: TraceKind, own: bool) -> (r: bool)
    ensures
        r == spec_value_shown(kind, own),
        // MX-1. What is shown,
        r <==> own || kind == TraceKind::Camera || kind == TraceKind::Lens || kind
            == TraceKind::Exposure,
        // and what is held back, each kind by its name.
        !r <==> !own && (kind == TraceKind::Place || kind == TraceKind::Time || kind
            == TraceKind::Serial || kind == TraceKind::Person || kind == TraceKind::Software || kind
            == TraceKind::Thumbnail || kind == TraceKind::Other),
{
    own || is_shown_of_others(kind)
}

/// MX-1. Whether the value of a kind is shown of somebody else's file.
fn is_shown_of_others(kind: TraceKind) -> (r: bool)
    ensures
        r == spec_shown_of_others(kind),
{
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

/// Decides whether the file of a message that is drawn is looked at, and
/// whether it may be downloaded for that alone.
///
/// - MX-2: a file is looked at when the user has its details open, when it is
///   the account's own and `check_own` is not `never`, and when it is somebody
///   else's, `mark` is on and the account may delete it. No other is.
/// - MX-3: it is downloaded for that only when it is the account's own and has
///   been sent, it is a picture, `check_own` is `fetch`, media loads there
///   without a click, and its declared size is known and at most 8 MiB.
///   Somebody else's file never is.
/// - MX-8: the function has no precondition and never panics.
pub fn look(facts: &LookFacts) -> (r: Look)
    ensures
        r == spec_look(*facts),
        // MX-2. Not looked at, exactly when.
        r is No <==> {
            &&& !facts.asked
            &&& facts.own ==> facts.check_own == Some(CheckOwn::Never)
            &&& !facts.own ==> !(facts.mark == Some(true) && facts.may_delete)
        },
        // MX-3. Downloaded, exactly when.
        r is Fetch <==> {
            &&& facts.own
            &&& facts.image
            &&& facts.check_own == Some(CheckOwn::Fetch)
            &&& facts.size is Some
            &&& facts.size->0 <= 8_388_608
            &&& facts.loads
            &&& !facts.pending
        },
{
    let marked = facts.mark.unwrap_or(false) && facts.may_delete;
    let unasked = if facts.own {
        match facts.check_own {
            Some(CheckOwn::Never) => Look::No,
            Some(CheckOwn::Fetch) if may_be_fetched(facts) => Look::Fetch,
            Some(CheckOwn::Fetch | CheckOwn::Downloaded) | None => Look::Here,
        }
    } else if marked {
        Look::Here
    } else {
        Look::No
    };
    match unasked {
        Look::No if facts.asked => Look::Here,
        answer => answer,
    }
}

/// MX-3. Whether an own file may be downloaded to be looked at, where the
/// setting is `fetch`: a picture that has been sent, of a declared size within
/// the limit, where media loads without a click.
fn may_be_fetched(facts: &LookFacts) -> (r: bool)
    ensures
        r == (facts.image && facts.loads && !facts.pending && facts.size is Some && facts.size->0
            <= OWN_FETCH_BYTES),
{
    match facts.size {
        Some(size) => { facts.image && facts.loads && !facts.pending && size <= OWN_FETCH_BYTES },
        None => false,
    }
}

/// MX-2 and MX-4. Whether the account's own files are checked at all.
fn checks_own(check_own: Option<CheckOwn>) -> (r: bool)
    ensures
        r == spec_checks_own(check_own),
{
    match check_own {
        Some(CheckOwn::Never) => false,
        Some(CheckOwn::Downloaded | CheckOwn::Fetch) | None => true,
    }
}

/// Decides what `privacy.media.check_own` counts as for one picture. `covered`
/// says that a check the user started runs now and covers the picture, and that
/// the question is of that check's own list (D584). The list of messages that
/// are drawn always asks with `false`, also for such a picture. The shell gives
/// the answer to [`look`] as `check_own`.
///
/// - MX-12: `downloaded` counts as `fetch` for a picture that is covered.
///   Nothing else changes: `never`, `fetch` and a setting that cannot be read
///   stay what they are, and so does every setting for any other picture.
/// - MX-8: the function has no precondition and never panics.
pub fn check_own_counted(check_own: Option<CheckOwn>, covered: bool) -> (r: Option<CheckOwn>)
    ensures
        r == spec_check_own_counted(check_own, covered),
        // MX-12. Another answer than the setting, exactly when,
        r != check_own <==> covered && check_own == Some(CheckOwn::Downloaded),
        // and which.
        r != check_own ==> r == Some(CheckOwn::Fetch),
{
    match check_own {
        Some(CheckOwn::Downloaded) if covered => Some(CheckOwn::Fetch),
        other => other,
    }
}

/// Decides whether a file is downloaded now to be looked at. The shell asks it
/// right before each such download, after the wait, for a message that is drawn
/// and for a check of older pictures alike. `how` is what [`look`] says of the
/// file now, `tried` what the shell keeps of it, `asker` who asks, and `busy`
/// says that a download for a look is under way for the account, whoever asked
/// for it. If the answer is yes, the shell keeps [`Tried::Running`] of the file
/// before anything else can ask.
///
/// - MX-14: only where [`look`] says so, one at a time for the account, and
///   nothing for a check that was stopped. A file for which none was started
///   may be downloaded; one whose download failed only for a check with a
///   higher number than the failure is kept under ([`kept_after`]); and one
///   that is under way, arrived or was too large never.
/// - MX-8: the function has no precondition and never panics.
pub fn may_fetch(how: Look, tried: Tried, asker: Asker, busy: bool) -> (r: bool)
    ensures
        r == spec_may_fetch(how, tried, asker, busy),
        // MX-14. By what is kept of the file. Never tried,
        tried is No ==> (r <==> {
            &&& how is Fetch
            &&& !busy
            &&& asker is Older ==> asker->runs
        }),
        // failed,
        tried is Failed ==> (r <==> {
            &&& how is Fetch
            &&& !busy
            &&& asker is Older
            &&& asker->runs
            &&& asker->check > tried->check
        }),
        // and under way, here or too large.
        tried is Running || tried is Done ==> !r,
{
    if busy || !matches!(how, Look::Fetch) {
        return false;
    }
    match asker {
        Asker::Drawn { .. } => matches!(tried, Tried::No),
        Asker::Older { check, runs } => runs && match tried {
            Tried::No => true,
            Tried::Failed { check: failed } => failed < check,
            Tried::Running | Tried::Done => false,
        },
    }
}

/// Says what the shell keeps of a file from the end of its download on, in place
/// of [`Tried::Running`]. `asker` is the one [`may_fetch`] was told when the
/// download was started, and `end` how it ended.
///
/// - MX-14: a failure is kept with the number of the check the download was for,
///   or for a message that is drawn with that of the newest check when it was
///   started. So no check tries again what failed for itself, nor what was
///   started for a drawn message after the check was. A file that arrived, or
///   that is too large, is done with: another download would bring the same.
/// - MX-8: the function has no precondition and never panics.
pub fn kept_after(asker: Asker, end: End) -> (r: Tried)
    ensures
        r == spec_kept_after(asker, end),
        // MX-14. A failure, and nothing else, is kept as one,
        r is Failed <==> end is Failed,
        // under the number the asker holds;
        end is Failed && asker is Older ==> r == (Tried::Failed { check: asker->check }),
        end is Failed && asker is Drawn ==> r == (Tried::Failed { check: asker->newest }),
        // and what arrived or is too large is done with.
        end is Arrived || end is TooLarge ==> r is Done,
{
    match end {
        End::Failed => match asker {
            Asker::Drawn { newest } => Tried::Failed { check: newest },
            Asker::Older { check, .. } => Tried::Failed { check },
        },
        End::Arrived | End::TooLarge => Tried::Done,
    }
}

/// Decides whether a line under the message tells the user what their own file
/// gives away. `hidden` says that the user has hidden this line, and `kinds`
/// what the file was found to hold.
///
/// - MX-4: exactly for a message of the account's own whose file holds
///   anything, the camera, the lens and the exposure included, unless the user
///   hid the line or `check_own` is `never`.
/// - MX-8: the function has no precondition and never panics.
pub fn warns(own: bool, check_own: Option<CheckOwn>, hidden: bool, kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == spec_warns(own, check_own, hidden, kinds@),
        r <==> {
            &&& own
            &&& !hidden
            &&& kinds@ != Seq::<TraceKind>::empty()
            &&& check_own is None || check_own == Some(CheckOwn::Downloaded) || check_own == Some(
                CheckOwn::Fetch,
            )
        },
{
    proof {
        lemma_empty_list(kinds@);
    }
    own && !hidden && !kinds.is_empty() && checks_own(check_own)
}

/// A list without an item is the empty one.
proof fn lemma_empty_list(kinds: Seq<TraceKind>)
    ensures
        kinds.len() == 0 <==> kinds == Seq::<TraceKind>::empty(),
{
    if kinds.len() == 0 {
        assert(kinds =~= Seq::<TraceKind>::empty());
    }
}

/// Decides whether a note in the message's head tells a moderator that the
/// file gives something away.
///
/// - MX-5: exactly where `mark` is on and the account may delete the messages
///   of others, for a message of somebody else whose file holds a kind that is
///   not shown of it (MX-1). The camera, the lens and the exposure alone give
///   no mark, and a setting that cannot be read gives none.
/// - MX-8: the function has no precondition and never panics.
pub fn marks(own: bool, mark: Option<bool>, may_delete: bool, kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == spec_marks(own, mark, may_delete, kinds@),
        r <==> {
            &&& !own
            &&& mark == Some(true)
            &&& may_delete
            &&& {
                ||| kinds@.contains(TraceKind::Place)
                ||| kinds@.contains(TraceKind::Time)
                ||| kinds@.contains(TraceKind::Serial)
                ||| kinds@.contains(TraceKind::Person)
                ||| kinds@.contains(TraceKind::Software)
                ||| kinds@.contains(TraceKind::Thumbnail)
                ||| kinds@.contains(TraceKind::Other)
            }
        },
{
    !own && may_delete && mark.unwrap_or(false) && holds_one_held_back(kinds)
}

/// MX-5. Whether a list names a kind whose value is not shown of somebody
/// else's file.
fn holds_one_held_back(kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == exists|i: int| 0 <= i < kinds@.len() && !spec_value_shown(#[trigger] kinds@[i], false),
{
    let mut at: usize = 0;
    while at < kinds.len()
        invariant
            at <= kinds@.len(),
            forall|i: int| 0 <= i < at ==> spec_value_shown(#[trigger] kinds@[i], false),
        decreases kinds@.len() - at,
    {
        if !value_shown(kinds[at], false) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides whether the user may start a draft that tells the sender what their
/// file gives away. `asked` says that the user has the message's details open,
/// and `sender_known` that there is a user to write to.
///
/// - MX-6: exactly for a file of somebody else that holds anything, while its
///   details are open and when the sender is known. The draft names the kinds,
///   none of the values, and nothing is sent by it.
/// - MX-8: the function has no precondition and never panics.
pub fn may_tell(own: bool, asked: bool, sender_known: bool, kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == spec_may_tell(own, asked, sender_known, kinds@),
        !r <==> own || !asked || !sender_known || kinds@ == Seq::<TraceKind>::empty(),
{
    proof {
        lemma_empty_list(kinds@);
    }
    !own && asked && sender_known && !kinds.is_empty()
}

/// Counts the account's own files that were looked at. `files` holds, for each
/// of them, the kinds it was found to hold: an empty list for one in which
/// nothing was found, and [`TraceKind::Other`] for one that could not be read. A
/// file of a type kyubi does not read is not among them.
///
/// - MX-7: a file with a place counts under `places` alone, whatever else it
///   holds; one with anything else under `others`; one with nothing under
///   neither. Every file counts once under `looked`.
/// - MX-8: the function has no precondition and never panics.
pub fn tally(files: &[Vec<TraceKind>]) -> (r: Tally)
    ensures
        r.looked == files@.len(),
        r.places == spec_places(spec_lists(files@)),
        r.others == spec_others(spec_lists(files@)),
        // MX-7. No file counts twice,
        r.places + r.others <= r.looked,
        // and the ends of each count, in the terms of the files.
        r.places == 0 <==> forall|i: int|
            0 <= i < files@.len() ==> !(#[trigger] files@[i])@.contains(TraceKind::Place),
        r.places == r.looked <==> forall|i: int|
            0 <= i < files@.len() ==> (#[trigger] files@[i])@.contains(TraceKind::Place),
        r.others == 0 <==> forall|i: int|
            0 <= i < files@.len() ==> (#[trigger] files@[i])@.len() == 0 || files@[i]@.contains(
                TraceKind::Place,
            ),
        r.places + r.others == r.looked <==> forall|i: int|
            0 <= i < files@.len() ==> (#[trigger] files@[i])@.len() > 0,
{
    let ghost lists = spec_lists(files@);
    let mut places: usize = 0;
    let mut others: usize = 0;
    let mut at: usize = 0;
    while at < files.len()
        invariant
            at <= files@.len(),
            lists == spec_lists(files@),
            places == spec_places(lists.take(at as int)),
            others == spec_others(lists.take(at as int)),
            places + others <= at,
        decreases files@.len() - at,
    {
        proof {
            lemma_mx7_one_more(lists.take(at as int), lists[at as int]);
            assert(lists.take(at + 1) =~= lists.take(at as int).push(lists[at as int]));
        }
        let kinds = files[at].as_slice();
        if holds_place(kinds) {
            places += 1;
        } else if !kinds.is_empty() {
            others += 1;
        }
        at += 1;
    }
    proof {
        assert(lists.take(at as int) =~= lists);
        lemma_mx7_the_ends(lists);
        assert forall|i: int|
            #![trigger files@[i]]
            #![trigger lists[i]]
            0 <= i < files@.len() implies lists[i] == files@[i]@ by {}
    }
    Tally { looked: files.len(), places, others }
}

/// MX-7. Whether a file's list names a place.
fn holds_place(kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == kinds@.contains(TraceKind::Place),
{
    let mut at: usize = 0;
    while at < kinds.len()
        invariant
            at <= kinds@.len(),
            forall|i: int| 0 <= i < at ==> kinds@[i] != TraceKind::Place,
        decreases kinds@.len() - at,
    {
        if matches!(kinds[at], TraceKind::Place) {
            return true;
        }
        at += 1;
    }
    false
}

/// MX-7. What one file more adds to the two counts.
proof fn lemma_mx7_one_more(files: Seq<Seq<TraceKind>>, file: Seq<TraceKind>)
    ensures
        spec_places(files.push(file)) == spec_places(files) + if file.contains(TraceKind::Place) {
            1nat
        } else {
            0nat
        },
        spec_others(files.push(file)) == spec_others(files) + if file.len() > 0 && !file.contains(
            TraceKind::Place,
        ) {
            1nat
        } else {
            0nat
        },
{
    assert(files.push(file).drop_last() =~= files);
}

/// MX-7. When each count is none, and when it is all.
proof fn lemma_mx7_the_ends(files: Seq<Seq<TraceKind>>)
    ensures
        spec_places(files) + spec_others(files) <= files.len(),
        spec_places(files) == 0 <==> forall|i: int|
            0 <= i < files.len() ==> !(#[trigger] files[i]).contains(TraceKind::Place),
        spec_places(files) == files.len() <==> forall|i: int|
            0 <= i < files.len() ==> (#[trigger] files[i]).contains(TraceKind::Place),
        spec_others(files) == 0 <==> forall|i: int|
            0 <= i < files.len() ==> (#[trigger] files[i]).len() == 0 || files[i].contains(
                TraceKind::Place,
            ),
        spec_places(files) + spec_others(files) == files.len() <==> forall|i: int|
            0 <= i < files.len() ==> (#[trigger] files[i]).len() > 0,
    decreases files.len(),
{
    if files.len() > 0 {
        let rest = files.drop_last();
        lemma_mx7_the_ends(rest);
        assert forall|i: int|
            #![trigger rest[i]]
            #![trigger files[i]]
            0 <= i < rest.len() implies rest[i] == files[i] by {}
    }
}

/// MX-2. A file is looked at exactly when something can come of it: the user
/// asked, or for some of what it may hold there would be a warning or a mark.
pub proof fn lemma_mx2_no_file_is_looked_at_for_nothing(facts: LookFacts)
    ensures
        spec_look(facts) is No <==> !facts.asked && forall|kinds: Seq<TraceKind>|
            !(#[trigger] spec_warns(facts.own, facts.check_own, false, kinds)) && !spec_marks(
                facts.own,
                facts.mark,
                facts.may_delete,
                kinds,
            ),
{
    // What there would be a warning or a mark for: one place.
    let one = seq![TraceKind::Place];
    assert(!spec_value_shown(one[0], false));
    if !(spec_looked_at_unasked(facts) is No) {
        assert(spec_warns(facts.own, facts.check_own, false, one) || spec_marks(
            facts.own,
            facts.mark,
            facts.may_delete,
            one,
        ));
    }
}

/// MX-3. Where media does not load without a click, and while a message is
/// still being sent, a file is looked at just as otherwise, but only here.
pub proof fn lemma_mx3_what_may_not_load_is_read_here(facts: LookFacts)
    ensures
        ({
            let free = spec_look(LookFacts { loads: true, pending: false, ..facts });
            let here = if free is Fetch {
                Look::Here
            } else {
                free
            };
            &&& spec_look(LookFacts { loads: false, ..facts }) == here
            &&& spec_look(LookFacts { pending: true, ..facts }) == here
        }),
{
}

/// MX-3. That the user asks downloads nothing: it only has a file looked at
/// that would not have been, if it is here.
pub proof fn lemma_mx3_asking_downloads_nothing(facts: LookFacts)
    ensures
        ({
            let asked = spec_look(LookFacts { asked: true, ..facts });
            let unasked = spec_look(LookFacts { asked: false, ..facts });
            asked == if unasked is No {
                Look::Here
            } else {
                unasked
            }
        }),
{
}

/// MX-2 and MX-3, in values: a picture of the account's own of 8 MiB, 8,388,608
/// bytes, under `fetch`, and what each fact changes.
pub proof fn lemma_mx3_looks_in_values()
    ensures
        ({
            let own = LookFacts {
                own: true,
                asked: false,
                check_own: Some(CheckOwn::Fetch),
                mark: Some(false),
                may_delete: false,
                image: true,
                size: Some(8_388_608u64),
                loads: true,
                pending: false,
            };
            let theirs = LookFacts { own: false, ..own };
            &&& spec_look(own) is Fetch
            &&& spec_look(LookFacts { asked: true, ..own }) is Fetch
            &&& spec_look(
                LookFacts { size: Some(0u64), ..own },
            ) is Fetch
            // One byte more, no size at all, and a video.
            &&& spec_look(LookFacts { size: Some(8_388_609u64), ..own }) is Here
            &&& spec_look(LookFacts { size: None, ..own }) is Here
            &&& spec_look(
                LookFacts { image: false, ..own },
            ) is Here
            // Media waits for a click there, and a message on its way.
            &&& spec_look(LookFacts { loads: false, ..own }) is Here
            &&& spec_look(
                LookFacts { pending: true, ..own },
            ) is Here
            // The setting's other values.
            &&& spec_look(LookFacts { check_own: Some(CheckOwn::Downloaded), ..own }) is Here
            &&& spec_look(LookFacts { check_own: None, ..own }) is Here
            &&& spec_look(LookFacts { check_own: Some(CheckOwn::Never), ..own }) is No
            &&& spec_look(
                LookFacts { check_own: Some(CheckOwn::Never), asked: true, ..own },
            ) is Here
            // A mark is for the messages of others.
            &&& spec_look(
                LookFacts {
                    check_own: Some(CheckOwn::Never),
                    mark: Some(true),
                    may_delete: true,
                    ..own
                },
            ) is No
            // The same picture of somebody else, never downloaded.
            &&& spec_look(theirs) is No
            &&& spec_look(LookFacts { asked: true, ..theirs }) is Here
            &&& spec_look(LookFacts { mark: Some(true), may_delete: true, ..theirs }) is Here
            &&& spec_look(LookFacts { mark: Some(true), ..theirs }) is No
            &&& spec_look(LookFacts { may_delete: true, ..theirs }) is No
            &&& spec_look(LookFacts { mark: None, may_delete: true, ..theirs }) is No
        }),
{
}

/// MX-3 and MX-4. Where `check_own` cannot be read, all is as under
/// `downloaded`: the user is warned, and no request is made.
pub proof fn lemma_mx4_unread_is_as_downloaded(
    facts: LookFacts,
    hidden: bool,
    kinds: Seq<TraceKind>,
)
    ensures
        spec_look(LookFacts { check_own: None, ..facts }) == spec_look(
            LookFacts { check_own: Some(CheckOwn::Downloaded), ..facts },
        ),
        !(spec_look(LookFacts { check_own: None, ..facts }) is Fetch),
        spec_warns(facts.own, None, hidden, kinds) == spec_warns(
            facts.own,
            Some(CheckOwn::Downloaded),
            hidden,
            kinds,
        ),
{
}

/// MX-4, in values: the camera alone is warned of, and nothing is no reason.
pub proof fn lemma_mx4_warnings_in_values()
    ensures
        spec_warns(true, Some(CheckOwn::Downloaded), false, seq![TraceKind::Camera]),
        spec_warns(true, Some(CheckOwn::Fetch), false, seq![TraceKind::Other]),
        spec_warns(true, None, false, seq![TraceKind::Exposure]),
        !spec_warns(true, Some(CheckOwn::Fetch), false, Seq::<TraceKind>::empty()),
        !spec_warns(true, Some(CheckOwn::Fetch), true, seq![TraceKind::Place]),
        !spec_warns(true, Some(CheckOwn::Never), false, seq![TraceKind::Place]),
        !spec_warns(false, Some(CheckOwn::Fetch), false, seq![TraceKind::Place]),
{
}

/// MX-5, by MX-1. A file that holds one thing is marked exactly when a
/// moderator is not shown that thing's value; and a file is marked for what
/// one of two lists holds, whichever comes first.
pub proof fn lemma_mx5_a_mark_says_that_something_is_held_back(
    kind: TraceKind,
    a: Seq<TraceKind>,
    b: Seq<TraceKind>,
)
    ensures
        spec_marks(false, Some(true), true, seq![kind]) == !spec_value_shown(kind, false),
        spec_marks(false, Some(true), true, a + b) == (spec_marks(false, Some(true), true, a)
            || spec_marks(false, Some(true), true, b)),
{
    let one = seq![kind];
    assert(one[0] == kind);
    let both = a + b;
    if spec_marks(false, Some(true), true, a) {
        let i = choose|i: int| 0 <= i < a.len() && !spec_value_shown(#[trigger] a[i], false);
        assert(both[i] == a[i]);
    }
    if spec_marks(false, Some(true), true, b) {
        let i = choose|i: int| 0 <= i < b.len() && !spec_value_shown(#[trigger] b[i], false);
        assert(both[a.len() + i] == b[i]);
    }
}

/// MX-5, in values: the camera, the lens and the exposure alone give no mark,
/// and beside them a place does.
pub proof fn lemma_mx5_marks_in_values()
    ensures
        ({
            let device = seq![TraceKind::Camera, TraceKind::Lens, TraceKind::Exposure];
            &&& !spec_marks(false, Some(true), true, device)
            &&& spec_marks(false, Some(true), true, device.push(TraceKind::Place))
            &&& spec_marks(false, Some(true), true, seq![TraceKind::Software])
            &&& !spec_marks(false, Some(true), true, Seq::<TraceKind>::empty())
            &&& !spec_marks(true, Some(true), true, seq![TraceKind::Place])
        }),
{
    let device = seq![TraceKind::Camera, TraceKind::Lens, TraceKind::Exposure];
    assert(device.push(TraceKind::Place)[3] == TraceKind::Place);
    assert(seq![TraceKind::Software][0] == TraceKind::Software);
}

/// MX-6, by MX-4 and MX-2. In the open details the sender may be told of exactly
/// what kyubi would warn the user of in a file of their own. No message has both
/// the warning and the offer, and without the details open there is no offer, so
/// that it marks no message (D581).
pub proof fn lemma_mx6_a_friend_is_told_what_kyubi_would_warn_of(
    own: bool,
    asked: bool,
    sender_known: bool,
    check_own: Option<CheckOwn>,
    hidden: bool,
    kinds: Seq<TraceKind>,
)
    ensures
        spec_may_tell(false, true, true, kinds) == spec_warns(
            true,
            Some(CheckOwn::Fetch),
            false,
            kinds,
        ),
        !(spec_warns(own, check_own, hidden, kinds) && spec_may_tell(
            own,
            asked,
            sender_known,
            kinds,
        )),
        !spec_may_tell(own, false, sender_known, kinds),
{
}

/// MX-7. The files counted in two parts give the same as all at once, so their
/// order does not matter.
pub proof fn lemma_mx7_two_parts_add_up(a: Seq<Seq<TraceKind>>, b: Seq<Seq<TraceKind>>)
    ensures
        spec_places(a + b) == spec_places(a) + spec_places(b),
        spec_others(a + b) == spec_others(a) + spec_others(b),
    decreases b.len(),
{
    if b.len() > 0 {
        lemma_mx7_two_parts_add_up(a, b.drop_last());
        assert((a + b).drop_last() =~= a + b.drop_last());
    }
}

/// MX-7, in values: a file with a place, one with a place behind the camera,
/// one with the camera alone, one with nothing, one that names a place twice,
/// and one with two other things.
pub proof fn lemma_mx7_a_tally_in_values()
    ensures
        ({
            let files = seq![
                seq![TraceKind::Place],
                seq![TraceKind::Camera, TraceKind::Place],
                seq![TraceKind::Camera],
                Seq::<TraceKind>::empty(),
                seq![TraceKind::Place, TraceKind::Place],
                seq![TraceKind::Software, TraceKind::Time],
            ];
            &&& spec_places(files) == 3
            &&& spec_others(files) == 2
        }),
{
    let place = seq![TraceKind::Place];
    let behind = seq![TraceKind::Camera, TraceKind::Place];
    let camera = seq![TraceKind::Camera];
    let nothing = Seq::<TraceKind>::empty();
    let twice = seq![TraceKind::Place, TraceKind::Place];
    let two = seq![TraceKind::Software, TraceKind::Time];
    assert(place[0] == TraceKind::Place);
    let none = Seq::<Seq<TraceKind>>::empty();
    let files = none.push(place).push(behind).push(camera).push(nothing).push(twice).push(two);
    lemma_mx7_one_more(none, place);
    lemma_mx7_one_more(none.push(place), behind);
    lemma_mx7_one_more(none.push(place).push(behind), camera);
    lemma_mx7_one_more(none.push(place).push(behind).push(camera), nothing);
    lemma_mx7_one_more(none.push(place).push(behind).push(camera).push(nothing), twice);
    lemma_mx7_one_more(none.push(place).push(behind).push(camera).push(nothing).push(twice), two);
    assert(files =~= seq![place, behind, camera, nothing, twice, two]);
}

/// MX-9, by MX-1. An EXIF tag whose value is shown of somebody else's file
/// stands in the picture's own directory or in the EXIF one, and is not the
/// maker's note, the comment or a serial number. What the maker and the model of
/// a camera or a lens say is shown, and is text the file's writer chose. No tag
/// of the GPS directory, of the interoperability one or of a directory after the
/// first is ever shown, whatever its number. Of a video's track metadata the
/// maker and the model are shown, and nothing else.
pub proof fn lemma_mx9_only_listed_tags_are_shown(group: TagGroup, tag: u16, entry: TrackTag)
    ensures
        spec_exif_kind(group, tag) matches Some(kind) ==> spec_value_shown(kind, false) ==> {
            &&& group is Image || group is Exif
            &&& tag == 0x10f || tag == 0x110 || 0x829a <= tag
                <= 0xc615
            // Not the maker's note, the comment, or a serial number.
            &&& tag != 0x927c && tag != 0x9286 && tag != 0xa420 && tag != 0xa431 && tag != 0xa435
                && tag != 0xc62f
        },
        spec_exif_kind(TagGroup::Image, tag) == Some(TraceKind::Exposure) <==> spec_exif_kind(
            TagGroup::Exif,
            tag,
        ) == Some(TraceKind::Exposure),
        // What says nothing in the first directory says nothing in a later one.
        spec_exif_kind(TagGroup::Image, tag) is None <==> spec_exif_kind(
            TagGroup::Thumbnail,
            tag,
        ) is None,
        spec_track_kind(entry) is Some && spec_value_shown(spec_track_kind(entry)->0, false)
            <==> entry is Make || entry is Model,
{
}

/// MX-9. An entry of a video's track metadata has the kind of the EXIF tag that
/// says the same of a picture: Make, Model, Software, DateTime and
/// DateTimeOriginal, ImageWidth and ImageLength, GPSLatitude, Artist, and a tag
/// nobody has defined.
pub proof fn lemma_mx9_a_video_is_named_as_a_picture()
    ensures
        ({
            let image = |tag: u16| spec_exif_kind(TagGroup::Image, tag);
            &&& spec_track_kind(TrackTag::Make) == image(271)
            &&& spec_track_kind(TrackTag::Model) == image(272)
            &&& spec_track_kind(TrackTag::Software) == image(305)
            &&& spec_track_kind(TrackTag::CreateDate) == image(306)
            &&& spec_track_kind(TrackTag::CreateDate) == spec_exif_kind(TagGroup::Exif, 36867)
            &&& spec_track_kind(TrackTag::Width) == image(256)
            &&& spec_track_kind(TrackTag::Height) == image(257)
            &&& spec_track_kind(TrackTag::DurationMs) is None
            &&& spec_track_kind(TrackTag::Place) == spec_exif_kind(TagGroup::Gps, 2)
            &&& spec_track_kind(TrackTag::Author) == image(315)
            &&& spec_track_kind(TrackTag::Unknown) == image(65535)
        }),
{
}

/// MX-9, in values: tags by the names the EXIF and TIFF standards, Microsoft and
/// Adobe's DNG give them, in particular those beside the end of a list.
pub proof fn lemma_mx9_tags_in_values()
    ensures
        ({
            let image = |tag: u16| spec_exif_kind(TagGroup::Image, tag);
            let exif = |tag: u16| spec_exif_kind(TagGroup::Exif, tag);
            let gps = |tag: u16| spec_exif_kind(TagGroup::Gps, tag);
            let later = |tag: u16| spec_exif_kind(TagGroup::Thumbnail, tag);
            // Make, Model, Orientation, XResolution, DateTime, Artist, Copyright,
            // XPAuthor, HostComputer, CameraSerialNumber.
            &&& image(271) == Some(TraceKind::Camera)
            &&& image(272) == Some(TraceKind::Camera)
            &&& image(274) is None
            &&& image(282) is None
            &&& image(306) == Some(TraceKind::Time)
            &&& image(315) == Some(TraceKind::Person)
            &&& image(33432) == Some(TraceKind::Person)
            &&& image(40093) == Some(TraceKind::Person)
            &&& image(316) == Some(TraceKind::Software)
            &&& image(50735) == Some(
                TraceKind::Serial,
            )
            // DocumentName, ImageDescription, XPTitle, XPComment, XPKeywords,
            // XPSubject, XMP, IPTC and a number nobody has defined.
            &&& image(269) == Some(TraceKind::Other)
            &&& image(270) == Some(TraceKind::Other)
            &&& image(40091) == Some(TraceKind::Other)
            &&& image(40092) == Some(TraceKind::Other)
            &&& image(40094) == Some(TraceKind::Other)
            &&& image(40095) == Some(TraceKind::Other)
            &&& image(700) == Some(TraceKind::Other)
            &&& image(33723) == Some(TraceKind::Other)
            &&& image(65535) == Some(
                TraceKind::Other,
            )
            // StripOffsets, StripByteCounts, TileOffsets, TileByteCounts and
            // InteroperabilityIFDPointer, which have no place there, and
            // JPEGInterchangeFormat and its length, which name a small copy.
            &&& image(273) == Some(TraceKind::Other)
            &&& image(279) == Some(TraceKind::Other)
            &&& image(324) == Some(TraceKind::Other)
            &&& image(325) == Some(TraceKind::Other)
            &&& image(40965) == Some(TraceKind::Other)
            &&& exif(40965) is None
            &&& image(513) == Some(TraceKind::Thumbnail)
            &&& image(514) == Some(
                TraceKind::Thumbnail,
            )
            // ExposureTime, FNumber, PhotographicSensitivity, FocalLength,
            // Flash, FocalLengthIn35mmFilm, SubjectDistanceRange.
            &&& exif(33434) == Some(TraceKind::Exposure)
            &&& exif(33437) == Some(TraceKind::Exposure)
            &&& exif(34855) == Some(TraceKind::Exposure)
            &&& exif(37386) == Some(TraceKind::Exposure)
            &&& exif(37385) == Some(TraceKind::Exposure)
            &&& exif(41989) == Some(TraceKind::Exposure)
            &&& exif(41996) == Some(
                TraceKind::Exposure,
            )
            // SpectralSensitivity, MakerNote, UserComment, RelatedSoundFile,
            // DeviceSettingDescription, ImageTitle.
            &&& exif(34852) == Some(TraceKind::Other)
            &&& exif(37500) == Some(TraceKind::Other)
            &&& exif(37510) == Some(TraceKind::Other)
            &&& exif(40964) == Some(TraceKind::Other)
            &&& exif(41995) == Some(TraceKind::Other)
            &&& exif(42038) == Some(
                TraceKind::Other,
            )
            // DateTimeOriginal, OffsetTime, SubSecTimeOriginal,
            // CameraOwnerName, Photographer, BodySerialNumber,
            // LensSpecification, LensModel, LensSerialNumber, CameraFirmware,
            // ColorSpace.
            &&& exif(36867) == Some(TraceKind::Time)
            &&& exif(36880) == Some(TraceKind::Time)
            &&& exif(37521) == Some(TraceKind::Time)
            &&& exif(42032) == Some(TraceKind::Person)
            &&& exif(42039) == Some(TraceKind::Person)
            &&& exif(42033) == Some(TraceKind::Serial)
            &&& exif(42034) == Some(TraceKind::Lens)
            &&& exif(42036) == Some(TraceKind::Lens)
            &&& exif(42037) == Some(TraceKind::Serial)
            &&& exif(42041) == Some(TraceKind::Software)
            &&& exif(
                40961,
            ) is None
            // GPSLatitudeRef, GPSLatitude, GPSLongitude, GPSAltitude,
            // GPSTimeStamp, GPSImgDirection, GPSProcessingMethod,
            // GPSAreaInformation, GPSDateStamp, GPSHPositioningError.
            &&& gps(1) is None
            &&& gps(2) == Some(TraceKind::Place)
            &&& gps(4) == Some(TraceKind::Place)
            &&& gps(6) == Some(TraceKind::Other)
            &&& gps(7) == Some(TraceKind::Time)
            &&& gps(17) == Some(TraceKind::Other)
            &&& gps(27) == Some(TraceKind::Other)
            &&& gps(28) == Some(TraceKind::Place)
            &&& gps(29) == Some(TraceKind::Time)
            &&& gps(31) == Some(
                TraceKind::Other,
            )
            // One number in five directories.
            &&& spec_exif_kind(TagGroup::Interop, 2) is None
            &&& image(2) == Some(TraceKind::Other)
            &&& exif(2) == Some(TraceKind::Other)
            &&& later(2) == Some(
                TraceKind::Other,
            )
            // In a directory after the first: Compression, Orientation,
            // XResolution and ExifIFDPointer; the four that say where the small
            // copy is; and Make, DateTime, TileOffsets, ExposureTime and
            // InteroperabilityIFDPointer.
            &&& later(259) is None
            &&& later(274) is None
            &&& later(282) is None
            &&& later(34665) is None
            &&& later(273) == Some(TraceKind::Thumbnail)
            &&& later(279) == Some(TraceKind::Thumbnail)
            &&& later(513) == Some(TraceKind::Thumbnail)
            &&& later(514) == Some(TraceKind::Thumbnail)
            &&& later(271) == Some(TraceKind::Other)
            &&& later(306) == Some(TraceKind::Other)
            &&& later(324) == Some(TraceKind::Other)
            &&& later(33434) == Some(TraceKind::Other)
            &&& later(40965) == Some(TraceKind::Other)
        }),
{
}

/// MX-10. First in, first out, and nothing is lost: after any calls, what was
/// given out and then what still waits is what waited before and then what the
/// calls queued, in that order.
pub proof fn lemma_mx10_first_in_first_out_and_nothing_is_lost(
    checks: ChecksModel,
    calls: Seq<CheckCall>,
)
    ensures
        spec_all_given(checks, calls) + spec_after(checks, calls).queued == checks.queued
            + spec_all_queued(checks, calls),
    decreases calls.len(),
{
    if calls.len() > 0 {
        let earlier = calls.drop_last();
        lemma_mx10_first_in_first_out_and_nothing_is_lost(checks, earlier);
        if let CheckCall::Want(id) = calls.last() {
            let given = spec_all_given(checks, earlier);
            let waits = spec_after(checks, earlier).queued;
            assert(given + waits.push(id) =~= (given + waits).push(id));
        }
    }
}

/// MX-10. A file a download was started for is never given out again, whatever is
/// called afterwards.
pub proof fn lemma_mx10_never_asked_for_again(checks: ChecksModel, calls: Seq<CheckCall>, id: u64)
    requires
        checks.asked.contains(id),
        !checks.queued.contains(id),
    ensures
        !spec_all_given(checks, calls).contains(id),
        !spec_after(checks, calls).queued.contains(id),
        spec_after(checks, calls).asked.contains(id),
    decreases calls.len(),
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if calls.len() > 0 {
        lemma_mx10_never_asked_for_again(checks, calls.drop_last(), id);
    }
}

/// MX-10. At most one is under way: until the one under way is said to have
/// ended, calls give out one file at the most, and none if one was under way
/// before, whatever is said of other files.
pub proof fn lemma_mx10_one_at_a_time(checks: ChecksModel, calls: Seq<CheckCall>)
    requires
        forall|i: int|
            0 <= i < calls.len() ==> ((#[trigger] calls[i]) matches CheckCall::Ended(id, _)
                ==> checks.running is Some && checks.running != Some(id)),
    ensures
        spec_all_given(checks, calls).len() <= 1,
        checks.running is Some ==> spec_all_given(checks, calls).len() == 0,
    decreases calls.len(),
{
    lemma_mx10_the_one_under_way_stays(checks, calls);
}

/// MX-10. While only other files are said to have ended, the one under way
/// stays, and nothing more is given out; and where none was under way, nothing
/// was given out for as long as none is.
proof fn lemma_mx10_the_one_under_way_stays(checks: ChecksModel, calls: Seq<CheckCall>)
    requires
        forall|i: int|
            0 <= i < calls.len() ==> ((#[trigger] calls[i]) matches CheckCall::Ended(id, _)
                ==> checks.running is Some && checks.running != Some(id)),
    ensures
        spec_all_given(checks, calls).len() <= 1,
        checks.running is Some ==> spec_all_given(checks, calls).len() == 0 && spec_after(
            checks,
            calls,
        ).running == checks.running,
        spec_after(checks, calls).running is None ==> spec_all_given(checks, calls).len() == 0,
    decreases calls.len(),
{
    if calls.len() > 0 {
        lemma_mx10_the_one_under_way_stays(checks, calls.drop_last());
    }
}

/// MX-10, in values. Two files, the first asked for before, while and after it
/// is downloaded. That the second has ended is said too early, and that the first
/// has is said twice: neither changes anything. No download is started for the
/// second at its first turn, since the rules had changed, and it is given out
/// again when it is asked for again.
pub proof fn lemma_mx10_a_queue_in_values()
    ensures
        ({
            let start = ChecksModel { queued: Seq::empty(), running: None, asked: Seq::empty() };
            let first = seq![
                CheckCall::Next,
                CheckCall::Want(7),
                CheckCall::Want(7),
                CheckCall::Want(9),
                CheckCall::Next,
                CheckCall::Next,
                CheckCall::Want(7),
            ];
            let then = seq![
                CheckCall::Ended(9, true),
                CheckCall::Ended(7, true),
                CheckCall::Want(7),
                CheckCall::Next,
                CheckCall::Ended(7, true),
                CheckCall::Ended(9, false),
                CheckCall::Next,
                CheckCall::Want(9),
                CheckCall::Next,
            ];
            &&& spec_all_given(start, first) == seq![7u64]
            &&& spec_after(start, first).queued == seq![9u64]
            &&& spec_after(start, first).running == Some(7u64)
            &&& spec_all_given(start, first + then) == seq![7u64, 9u64, 9u64]
            &&& spec_after(start, first + then).queued == Seq::<u64>::empty()
            &&& spec_after(start, first + then).running == Some(9u64)
            &&& spec_after(start, first + then).asked == seq![7u64]
        }),
{
    let start = ChecksModel { queued: Seq::empty(), running: None, asked: Seq::empty() };
    let first = seq![
        CheckCall::Next,
        CheckCall::Want(7),
        CheckCall::Want(7),
        CheckCall::Want(9),
        CheckCall::Next,
        CheckCall::Next,
        CheckCall::Want(7),
    ];
    let then = seq![
        CheckCall::Ended(9, true),
        CheckCall::Ended(7, true),
        CheckCall::Want(7),
        CheckCall::Next,
        CheckCall::Ended(7, true),
        CheckCall::Ended(9, false),
        CheckCall::Next,
        CheckCall::Want(9),
        CheckCall::Next,
    ];
    let all = first + then;
    // One call after another; the statement itself takes the sixteenth.
    lemma_mx10_one_call_more(start, all, 0);
    lemma_mx10_one_call_more(start, all, 1);
    lemma_mx10_one_call_more(start, all, 2);
    lemma_mx10_one_call_more(start, all, 3);
    lemma_mx10_one_call_more(start, all, 4);
    lemma_mx10_one_call_more(start, all, 5);
    lemma_mx10_one_call_more(start, all, 6);
    lemma_mx10_one_call_more(start, all, 7);
    lemma_mx10_one_call_more(start, all, 8);
    lemma_mx10_one_call_more(start, all, 9);
    lemma_mx10_one_call_more(start, all, 10);
    lemma_mx10_one_call_more(start, all, 11);
    lemma_mx10_one_call_more(start, all, 12);
    lemma_mx10_one_call_more(start, all, 13);
    lemma_mx10_one_call_more(start, all, 14);

    assert(all.take(7) =~= first);
}

/// MX-10. What one call more does, in a list of calls.
proof fn lemma_mx10_one_call_more(checks: ChecksModel, calls: Seq<CheckCall>, n: int)
    requires
        0 <= n < calls.len(),
    ensures
        ({
            let before = spec_after(checks, calls.take(n));
            let given = spec_all_given(checks, calls.take(n));
            &&& spec_after(checks, calls.take(n + 1)) == match calls[n] {
                CheckCall::Want(id) => spec_after_want(before, id),
                CheckCall::Next => spec_after_next(before),
                CheckCall::Ended(id, asked_server) => spec_after_end(before, id, asked_server),
            }
            &&& spec_all_given(checks, calls.take(n + 1)) == match (calls[n], spec_given(before)) {
                (CheckCall::Next, Some(id)) => given.push(id),
                _ => given,
            }
        }),
{
    assert(calls.take(n + 1).drop_last() =~= calls.take(n));
}

/// MX-11. Every wait from half a minute to five minutes is reached, to the
/// millisecond, and the numbers beside the ends.
pub proof fn lemma_mx11_every_wait_is_reached(wait: u64)
    requires
        30_000 <= wait <= 300_000,
    ensures
        spec_check_wait_ms((wait - 30_000) as u64) == wait,
        spec_check_wait_ms(0) == 30_000,
        spec_check_wait_ms(270_000) == 300_000,
        spec_check_wait_ms(270_001) == 30_000,
{
}

/// MX-12, with MX-3 and MX-4. What a check that the user started changes of how
/// a file is looked at. For a picture it covers the shell asks whether media
/// loads as if the user had clicked, `loads_clicked`, which allows whatever is
/// allowed without a click (EG-24). An own picture that would only be read if
/// it is here is then downloaded, within every other bound of MX-3, under
/// `downloaded`, and under `fetch` where media waits for a click. No other look
/// changes, and no warning.
pub proof fn lemma_mx12_what_a_started_check_changes(
    facts: LookFacts,
    covered: bool,
    loads_clicked: bool,
    hidden: bool,
    kinds: Seq<TraceKind>,
)
    requires
        facts.loads ==> loads_clicked,
    ensures
        ({
            let counted = spec_check_own_counted(facts.check_own, covered);
            let loads = if covered {
                loads_clicked
            } else {
                facts.loads
            };
            let before = spec_look(facts);
            let during = spec_look(LookFacts { check_own: counted, loads: loads, ..facts });
            // It only ever turns "if it is here" into a download,
            &&& during != before ==> before is Here
                && during is Fetch
            // and does so exactly when.
            &&& during != before <==> {
                &&& covered
                &&& facts.own
                &&& facts.image
                &&& !facts.pending
                &&& facts.size is Some
                &&& facts.size->0 <= 8_388_608
                &&& loads_clicked
                &&& {
                    ||| facts.check_own == Some(CheckOwn::Downloaded)
                    ||| facts.check_own == Some(CheckOwn::Fetch) && !facts.loads
                }
            }
            // Nobody else's file is downloaded, and none where the setting is
            // `never` or cannot be read.
            &&& !facts.own ==> !(during is Fetch)
            &&& facts.check_own == Some(CheckOwn::Never) || facts.check_own is None ==> !(
            during is Fetch)
            // The user is warned as without it.
            &&& spec_warns(facts.own, counted, hidden, kinds) == spec_warns(
                facts.own,
                facts.check_own,
                hidden,
                kinds,
            )
        }),
{
}

/// MX-13. Every wait from two to ten seconds is reached, to the millisecond,
/// and the numbers beside the ends. Each is shorter than any wait of MX-11.
pub proof fn lemma_mx13_every_wait_is_reached(wait: u64, random: u64, other: u64)
    requires
        2_000 <= wait <= 10_000,
    ensures
        spec_older_wait_ms((wait - 2_000) as u64) == wait,
        spec_older_wait_ms(0) == 2_000,
        spec_older_wait_ms(8_000) == 10_000,
        spec_older_wait_ms(8_001) == 2_000,
        spec_older_wait_ms(random) < spec_check_wait_ms(other),
{
}

/// MX-14, for the lemma below. From the call after a start on, a file is never
/// again as if no download was started for it, what is under way or failed is
/// kept under no lower number, and a failure was one of the calls since.
proof fn lemma_kept_since_a_start(calls: Seq<FetchCall>, first: int, n: int)
    requires
        0 <= first < n <= calls.len(),
        spec_starts(calls, first),
    ensures
        ({
            let kept = spec_kept(calls.take(n));
            &&& !(kept.tried is No)
            &&& kept.tried is Running ==> spec_number(calls[first]->asker) <= spec_number(
                kept.asker,
            )
            &&& kept.tried is Failed ==> {
                &&& spec_number(calls[first]->asker) <= kept.tried->check
                &&& exists|k: int|
                    first < k < n && (#[trigger] calls[k]) == (FetchCall::Ended {
                        end: End::Failed,
                    })
            }
        }),
    decreases n,
{
    assert(calls.take(n).drop_last() =~= calls.take(n - 1));
    assert(calls.take(n).last() == calls[n - 1]);
    if n > first + 1 {
        lemma_kept_since_a_start(calls, first, n - 1);
    }
}

/// MX-14. Over any calls for one file, in any order and whoever asks: a second
/// download is started only for a check that runs, and only after a download
/// failed in between. The check's number is higher than that of the check the
/// first one was for, or, if that was for a message that is drawn, than that of
/// the newest check known then. So a message that is drawn starts one at the
/// most, and so does each check; and no check tries again what was started for a
/// drawn message after the check was.
pub proof fn lemma_mx14_a_second_download_needs_a_failure_and_a_later_check(
    calls: Seq<FetchCall>,
    first: int,
    second: int,
)
    requires
        0 <= first < second < calls.len(),
        spec_starts(calls, first),
        spec_starts(calls, second),
    ensures
        calls[second]->asker is Older,
        calls[second]->asker->runs,
        calls[first]->asker is Older ==> calls[first]->asker->check < calls[second]->asker->check,
        calls[first]->asker is Drawn ==> calls[first]->asker->newest < calls[second]->asker->check,
        exists|k: int|
            first < k < second && (#[trigger] calls[k]) == (FetchCall::Ended { end: End::Failed }),
{
    lemma_kept_since_a_start(calls, first, second);
}

/// MX-14, in values. A picture whose download failed for its message, and what
/// drawing it again, a first check, a stop and a second check then start; and
/// one whose download for its message failed while the first check ran. A press
/// alone starts nothing for a message that is drawn.
pub proof fn lemma_mx14_a_picture_in_values()
    ensures
        ({
            let drawn = Asker::Drawn { newest: 0 };
            let drawn_later = Asker::Drawn { newest: 1 };
            let first = Asker::Older { check: 1, runs: true };
            let first_stopped = Asker::Older { check: 1, runs: false };
            let second = Asker::Older { check: 2, runs: true };
            let failed_drawn = spec_kept_after(drawn, End::Failed);
            let failed_first = spec_kept_after(first, End::Failed);
            let failed_later = spec_kept_after(drawn_later, End::Failed);
            // What is kept of each failure, and of the other two ends.
            &&& failed_drawn == (Tried::Failed { check: 0 })
            &&& failed_first == (Tried::Failed { check: 1 })
            &&& failed_later == (Tried::Failed { check: 1 })
            &&& spec_kept_after(first_stopped, End::Failed) == failed_first
            &&& spec_kept_after(drawn, End::Arrived) == Tried::Done
            &&& spec_kept_after(first, End::Arrived) == Tried::Done
            &&& spec_kept_after(drawn, End::TooLarge) == Tried::Done
            &&& spec_kept_after(first, End::TooLarge)
                == Tried::Done
            // It is drawn, and drawn again after its download failed.
            &&& spec_may_fetch(Look::Fetch, Tried::No, drawn, false)
            &&& !spec_may_fetch(Look::Fetch, Tried::Running, drawn, false)
            &&& !spec_may_fetch(
                Look::Fetch,
                failed_drawn,
                drawn,
                false,
            )
            // The first check tries it, once.
            &&& spec_may_fetch(Look::Fetch, failed_drawn, first, false)
            &&& !spec_may_fetch(Look::Fetch, Tried::Running, first, false)
            &&& !spec_may_fetch(
                Look::Fetch,
                failed_first,
                first,
                false,
            )
            // Stopped before its turn, the check starts nothing, also for a
            // picture never tried, and what is drawn is as before the press.
            &&& !spec_may_fetch(Look::Fetch, failed_drawn, first_stopped, false)
            &&& !spec_may_fetch(Look::Fetch, Tried::No, first_stopped, false)
            &&& !spec_may_fetch(Look::Fetch, failed_drawn, drawn_later, false)
            &&& spec_may_fetch(
                Look::Fetch,
                Tried::No,
                drawn_later,
                false,
            )
            // One that failed for its message while the first check ran is tried
            // neither by that check nor when it is drawn again.
            &&& !spec_may_fetch(Look::Fetch, failed_later, first, false)
            &&& !spec_may_fetch(
                Look::Fetch,
                failed_later,
                drawn_later,
                false,
            )
            // The second check tries it whichever download failed, and nothing
            // that arrived or was too large.
            &&& spec_may_fetch(Look::Fetch, failed_drawn, second, false)
            &&& spec_may_fetch(Look::Fetch, failed_first, second, false)
            &&& spec_may_fetch(Look::Fetch, failed_later, second, false)
            &&& !spec_may_fetch(Look::Fetch, Tried::Done, second, false)
            &&& !spec_may_fetch(
                Look::Fetch,
                Tried::Done,
                drawn,
                false,
            )
            // Nothing beside another download, and nothing `look` forbids.
            &&& !spec_may_fetch(Look::Fetch, Tried::No, drawn, true)
            &&& !spec_may_fetch(Look::Fetch, Tried::No, second, true)
            &&& !spec_may_fetch(Look::Here, Tried::No, second, false)
            &&& !spec_may_fetch(Look::No, Tried::No, second, false)
        }),
{
}

/// MX-15, with MX-10. What each call changes of how many are left: a new file
/// is one more, taking one changes nothing, and the end of the one under way is
/// one less, whatever came of it. Where none is left, none is given out.
pub proof fn lemma_mx15_what_each_call_changes(checks: ChecksModel, id: u64, asked_server: bool)
    ensures
        checks.queued.contains(id) || checks.asked.contains(id) || checks.running == Some(id)
            ==> spec_left(spec_after_want(checks, id)) == spec_left(checks),
        !checks.queued.contains(id) && !checks.asked.contains(id) && checks.running != Some(id)
            ==> spec_left(spec_after_want(checks, id)) == spec_left(checks) + 1,
        spec_left(spec_after_next(checks)) == spec_left(checks),
        checks.running == Some(id) ==> spec_left(spec_after_end(checks, id, asked_server)) + 1
            == spec_left(checks),
        checks.running != Some(id) ==> spec_left(spec_after_end(checks, id, asked_server))
            == spec_left(checks),
        spec_left(checks) == 0 ==> spec_given(checks) is None,
{
}

} // verus!
