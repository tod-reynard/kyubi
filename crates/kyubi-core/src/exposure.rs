// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a file gives away: which files are looked at for metadata, which of
//! what they hold is shown, and when kyubi says something of it by itself.
//!
//! Component 125 of [verification.md](../../../docs/verification.md),
//! properties MX-1 to MX-8 (D580 to D582). The shell
//!
//! - asks [`look`] of each message with a file that is drawn, and reads the
//!   file, or downloads it for this alone, only as the answer says;
//! - asks [`value_shown`] of each thing found, in the account's actor, so that
//!   a value that may not be shown never reaches the window;
//! - asks [`warns`] for the line under a message of the user's own, [`marks`]
//!   for the note a moderator sees, and [`may_tell`] for the draft to the
//!   sender;
//! - counts for the privacy dashboard with [`tally`].
//!
//! No text and no value comes here, only which kinds of thing a file holds. A
//! list of kinds may name one more than once and in any order: only which are
//! in it counts. What says nothing of anybody (orientation, resolution, colour
//! profile, format versions) is not a kind, and the shell leaves it out.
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
        } {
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
pub closed spec fn spec_may_tell(own: bool, sender_known: bool, kinds: Seq<TraceKind>) -> bool {
    !own && sender_known && kinds.len() > 0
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

/// The most bytes a picture of the account's own is *declared* to have when it
/// is downloaded only to be looked at (D581): 8 MiB, as for a preview without
/// a click.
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
    /// The message is an image message.
    pub image: bool,
    /// The size its event declares, in bytes; `None` when it declares none.
    pub size: Option<u64>,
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
    let _ = (kind, own);
    false
}

/// Decides whether the file of a message that is drawn is looked at, and
/// whether it may be downloaded for that alone.
///
/// - MX-2: a file is looked at when the user has its details open, when it is
///   the account's own and `check_own` is not `never`, and when it is somebody
///   else's, `mark` is on and the account may delete it. No other is.
/// - MX-3: it is downloaded for that only when it is the account's own, it is
///   a picture, `check_own` is `fetch`, and its declared size is known and at
///   most 8 MiB. Somebody else's file never is.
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
        },
{
    let _ = facts;
    Look::No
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
    let _ = (own, check_own, hidden, kinds);
    false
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
    let _ = (own, mark, may_delete, kinds);
    false
}

/// Decides whether the user may start a draft that tells the sender what their
/// file gives away. `sender_known` says that there is a user to write to.
///
/// - MX-6: exactly for a file of somebody else that holds anything, when the
///   sender is known. The draft names the kinds, none of the values, and
///   nothing is sent by it.
/// - MX-8: the function has no precondition and never panics.
pub fn may_tell(own: bool, sender_known: bool, kinds: &[TraceKind]) -> (r: bool)
    ensures
        r == spec_may_tell(own, sender_known, kinds@),
        !r <==> own || !sender_known || kinds@ == Seq::<TraceKind>::empty(),
{
    let _ = (own, sender_known, kinds);
    false
}

/// Counts the account's own files that were looked at. `files` holds, for each
/// of them, the kinds it was found to hold, and an empty list for one in which
/// nothing was found.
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
    let _ = files;
    Tally { looked: 0, places: 0, others: 0 }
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
}

/// MX-6, by MX-4. The sender may be told of exactly what kyubi would warn the
/// user of in a file of their own, and no message has both the warning and the
/// offer.
pub proof fn lemma_mx6_a_friend_is_told_what_kyubi_would_warn_of(
    own: bool,
    sender_known: bool,
    check_own: Option<CheckOwn>,
    hidden: bool,
    kinds: Seq<TraceKind>,
)
    ensures
        spec_may_tell(false, true, kinds) == spec_warns(true, Some(CheckOwn::Fetch), false, kinds),
        !(spec_warns(own, check_own, hidden, kinds) && spec_may_tell(own, sender_known, kinds)),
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
}

} // verus!
