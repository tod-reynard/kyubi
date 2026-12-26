// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharing a room's older messages with somebody who is already in it, and
//! taking them from somebody who offers (D1100 to D1103).
//!
//! Component 186 of [verification.md](../../../docs/verification.md),
//! properties HX-1 to HX-23.
//!
//! - [`share_history`]: whether the account may give a person the keys of a
//!   room, what the user is asked first, and the [`SharePermit`] to do it;
//! - [`device_gets`] and [`session_goes`]: which of the person's devices gets
//!   the file's key, and which sessions the file holds;
//! - [`Offers`]: the bundles that wait for the user's word, as a sans-IO step
//!   over what happens to them;
//! - [`Ahead`]: which bundles came for rooms the account has not joined yet, so
//!   that they become offers when it does;
//! - [`offer_judged`]: whether an offer is shown and may be approved, and how
//!   the user knows the person;
//! - [`download_goes_on`] and [`bundle_keys`]: how much of a bundle is read,
//!   and which of its keys are imported;
//! - [`row_says`]: what a message read with a shared key says.
//!
//! Rooms and people are the shell's interned keys, never Matrix identifiers.
//! What it does with an [`OfferAction`] is described in the component's section.
use crate::key_verification::PartyKind;
use crate::person::SendTo;
use crate::room_list::Membership;
use vstd::prelude::*;

verus! {

/// HX-8. How many offers wait for one account at most.
pub const MOST_OFFERS: usize = 32;

/// HX-8. How many offers wait for one room at most.
pub const MOST_ROOM_OFFERS: usize = 4;

/// HX-21. How many bundles are noted for rooms not joined yet at most.
pub const MOST_NOTES: usize = 512;

/// HX-21. How many of them may be one person's at most.
pub const MOST_SENDER_NOTES: usize = 128;

/// HX-7. For how many milliseconds after an accepted invitation matrix-sdk
/// takes a bundle of the person who invited: 24 hours, that moment itself not
/// among them.
pub const SDK_TAKES_MS: u64 = 86_400_000;

/// HX-16. How many bytes of a bundle are read at most: 32 MiB.
pub const MOST_BUNDLE_BYTES: u64 = 33_554_432;

/// HX-16. How many keys a bundle may hold at most.
pub const MOST_BUNDLE_KEYS: usize = 50_000;

// ---------------------------------------------------------------------------
// Sharing.
// ---------------------------------------------------------------------------
/// Who may read what was said in a room before they joined it: the room's
/// `m.room.history_visibility` as it is now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HistoryVisibility {
    /// Anybody. A room without the event is `Shared`, as the specification
    /// says.
    WorldReadable,
    /// Every member, from the room's beginning.
    Shared,
    /// Members, from their invitation on.
    Invited,
    /// Members, from their joining on.
    Joined,
    /// A value that kyubi does not know, or a room whose state was not read.
    Unknown,
}

/// The account's own cross-signing, as this device has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnSigning {
    /// The account has no cross-signing identity.
    NoIdentity,
    /// It has one, which did not sign this device.
    DeviceNotSigned,
    /// It has one, and this device is signed by it.
    DeviceSigned,
}

/// Another person's cross-signing identity, as the account's store has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PersonIdentity {
    /// There is none.
    Missing,
    /// It is another one than the user once verified, and that is not settled:
    /// matrix-sdk's verification violation.
    Changed,
    /// There is one, and the user has not compared keys with the person.
    NotVerified,
    /// There is one, and the user has compared keys with the person.
    Verified,
}

/// One device of the person.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TheirDevice {
    /// The person's own identity, as it is now, signed it.
    pub signed: bool,
    /// The user blocked it.
    pub blocked: bool,
}

/// One session whose key the account holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HeldSession {
    /// The room it is of.
    pub room: u64,
    /// Its creator marked it as one that later members may have
    /// (`shared_history`).
    pub shareable: bool,
}

/// What is known when history is to be shared, but for the person's devices.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShareFacts {
    /// The room.
    pub room: u64,
    /// The person.
    pub person: u64,
    /// Who the person is to the account: itself, another account kyubi holds,
    /// or anyone else (KV-13).
    pub whose: PartyKind,
    /// The account's membership of the room, `None` for a room it does not
    /// know.
    pub membership: Option<Membership>,
    /// Whether the room is encrypted, `None` while that is not known.
    pub encrypted: Option<bool>,
    /// Who may read the room's history.
    pub visibility: HistoryVisibility,
    /// The person's membership of the room, `None` for somebody who never had
    /// one.
    pub their_membership: Option<Membership>,
    /// The account's own cross-signing.
    pub signing: OwnSigning,
    /// The person's identity.
    pub identity: PersonIdentity,
    /// Which devices the account's setting lets have keys
    /// (`encryption.send_to`).
    pub send_to: SendTo,
    /// How many sessions the account holds that go along ([`session_goes`]).
    pub sessions: u64,
    /// Whether the account's key backup may hold more keys of the room, which
    /// were not downloaded yet.
    pub more_in_backup: bool,
    /// Whether another member of the room has the person's display name.
    pub same_name: bool,
    /// Whether the user said yes to the question, or asked for none
    /// (`--yes`).
    pub confirmed: bool,
}

/// Why nothing is shared. Where several hold, the first of this list is told.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShareRefusal {
    /// The person is the account itself.
    Yourself,
    /// The list of the accounts kyubi holds could not be read, so the person
    /// may be one of them.
    AccountsNotRead,
    /// The person is another account kyubi holds (D46, D821).
    OwnAccount,
    /// The account is not in the room.
    NotJoined,
    /// It is not known whether the room is encrypted.
    EncryptionUnknown,
    /// The room is not encrypted, so there are no keys to share.
    NotEncrypted,
    /// It is not known who may read the room's history.
    HistoryUnknown,
    /// The room's history is closed to new members.
    HistoryClosed,
    /// The person is invited and has not joined: they are invited again, with
    /// the history.
    OnlyInvited,
    /// The person is not in the room.
    PersonNotHere,
    /// The account has no cross-signing identity.
    NoOwnIdentity,
    /// The account's identity did not sign this device, so every receiver
    /// would refuse what it sends: the user verifies it first.
    ThisDeviceNotSigned,
    /// The person has no cross-signing identity.
    NoIdentity,
    /// The person's identity changed after the user verified them.
    IdentityChanged,
    /// The account gives keys to verified people only, and the user has not
    /// verified this one.
    VerifiedPeopleOnly,
    /// The person's identity signed none of their devices.
    NoSignedDevice,
    /// The user blocked every device that the person's identity signed.
    DevicesBlocked,
    /// The account holds no key to share, and the backup, which may have some,
    /// was not read.
    BackupNotRead,
    /// There is no key to share.
    NoKeys,
}

/// What the question has to say besides who, where and how far back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mentions {
    /// How many of the person's devices get nothing because the person's
    /// identity did not sign them.
    pub not_signed: usize,
    /// How many of the others get nothing because the user blocked them.
    pub blocked: usize,
    /// Another member of the room has the same display name.
    pub same_name: bool,
    /// The user has not compared keys with the person.
    pub not_verified: bool,
}

/// What a [`SharePermit`] names.
pub ghost struct SharePermitModel {
    /// The room whose keys may go.
    pub room: u64,
    /// The person they may go to.
    pub person: u64,
}

/// What a [`ShareAnswer`] says.
pub ghost enum ShareModel {
    /// Nothing is shared.
    Refused(ShareRefusal),
    /// The user is asked first.
    Ask(Mentions),
    /// It is shared.
    Go(SharePermitModel),
}

/// HX-5. Whether a device gets the key of the file: the person's own identity
/// signed it, the user did not block it, and that identity is one the account
/// gives keys to.
pub closed spec fn spec_device_gets(
    identity: PersonIdentity,
    send_to: SendTo,
    device: TheirDevice,
) -> bool {
    &&& device.signed
    &&& !device.blocked
    &&& match identity {
        PersonIdentity::Missing | PersonIdentity::Changed => false,
        PersonIdentity::NotVerified => send_to != SendTo::Verified,
        PersonIdentity::Verified => true,
    }
}

/// HX-6. Whether a session's key is in the file for a room.
pub closed spec fn spec_session_goes(room: u64, session: HeldSession) -> bool {
    session.room == room && session.shareable
}

/// HX-3. How many of the devices the person's identity did not sign.
pub closed spec fn spec_not_signed(devices: Seq<TheirDevice>) -> nat
    decreases devices.len(),
{
    if devices.len() == 0 {
        0
    } else {
        spec_not_signed(devices.drop_last()) + if devices.last().signed {
            0nat
        } else {
            1
        }
    }
}

/// HX-3. How many of the devices are signed and blocked.
pub closed spec fn spec_blocked(devices: Seq<TheirDevice>) -> nat
    decreases devices.len(),
{
    if devices.len() == 0 {
        0
    } else {
        spec_blocked(devices.drop_last()) + if devices.last().signed && devices.last().blocked {
            1nat
        } else {
            0
        }
    }
}

/// HX-1. Why nothing is shared, and `None` where nothing stands against it: who
/// the person is, then the account and the room, then the person's place in
/// it, then the identities, then the devices, then the keys.
pub closed spec fn spec_refusal(facts: ShareFacts, devices: Seq<TheirDevice>) -> Option<
    ShareRefusal,
> {
    if facts.whose is SameUser {
        Some(ShareRefusal::Yourself)
    } else if facts.whose is Unread {
        Some(ShareRefusal::AccountsNotRead)
    } else if facts.whose is OwnAccount {
        Some(ShareRefusal::OwnAccount)
    } else if facts.membership != Some(Membership::Joined) {
        Some(ShareRefusal::NotJoined)
    } else if facts.encrypted is None {
        Some(ShareRefusal::EncryptionUnknown)
    } else if facts.encrypted == Some(false) {
        Some(ShareRefusal::NotEncrypted)
    } else if facts.visibility is Unknown {
        Some(ShareRefusal::HistoryUnknown)
    } else if facts.visibility is Invited || facts.visibility is Joined {
        Some(ShareRefusal::HistoryClosed)
    } else if facts.their_membership == Some(Membership::Invited) {
        Some(ShareRefusal::OnlyInvited)
    } else if facts.their_membership != Some(Membership::Joined) {
        Some(ShareRefusal::PersonNotHere)
    } else if facts.signing is NoIdentity {
        Some(ShareRefusal::NoOwnIdentity)
    } else if facts.signing is DeviceNotSigned {
        Some(ShareRefusal::ThisDeviceNotSigned)
    } else if facts.identity is Missing {
        Some(ShareRefusal::NoIdentity)
    } else if facts.identity is Changed {
        Some(ShareRefusal::IdentityChanged)
    } else if facts.send_to is Verified && facts.identity is NotVerified {
        Some(ShareRefusal::VerifiedPeopleOnly)
    } else if spec_not_signed(devices) == devices.len() {
        Some(ShareRefusal::NoSignedDevice)
    } else if spec_not_signed(devices) + spec_blocked(devices) == devices.len() {
        Some(ShareRefusal::DevicesBlocked)
    } else if facts.sessions == 0 && !facts.more_in_backup {
        Some(ShareRefusal::NoKeys)
    } else if facts.sessions == 0 && facts.confirmed {
        Some(ShareRefusal::BackupNotRead)
    } else {
        None
    }
}

/// HX-1 to HX-4. What a wish to share leads to: a refusal, else the question
/// while the user has not said yes, else the permit for this room and person.
pub closed spec fn spec_share(facts: ShareFacts, devices: Seq<TheirDevice>) -> ShareModel {
    match spec_refusal(facts, devices) {
        Some(why) => ShareModel::Refused(why),
        None => if facts.confirmed {
            ShareModel::Go(SharePermitModel { room: facts.room, person: facts.person })
        } else {
            ShareModel::Ask(
                Mentions {
                    not_signed: spec_not_signed(devices) as usize,
                    blocked: spec_blocked(devices) as usize,
                    same_name: facts.same_name,
                    not_verified: facts.identity is NotVerified,
                },
            )
        },
    }
}

/// HX-1 a second time. Whether a reason holds, each by itself and without
/// regard to the others.
pub closed spec fn spec_stands(
    facts: ShareFacts,
    devices: Seq<TheirDevice>,
    why: ShareRefusal,
) -> bool {
    match why {
        ShareRefusal::Yourself => facts.whose == PartyKind::SameUser,
        ShareRefusal::AccountsNotRead => facts.whose == PartyKind::Unread,
        ShareRefusal::OwnAccount => facts.whose == PartyKind::OwnAccount,
        ShareRefusal::NotJoined => !(facts.membership matches Some(Membership::Joined)),
        ShareRefusal::EncryptionUnknown => facts.encrypted is None,
        ShareRefusal::NotEncrypted => facts.encrypted matches Some(encrypted) && !encrypted,
        ShareRefusal::HistoryUnknown => facts.visibility == HistoryVisibility::Unknown,
        ShareRefusal::HistoryClosed => facts.visibility == HistoryVisibility::Invited
            || facts.visibility == HistoryVisibility::Joined,
        ShareRefusal::OnlyInvited => facts.their_membership matches Some(Membership::Invited),
        ShareRefusal::PersonNotHere => match facts.their_membership {
            None | Some(Membership::Left | Membership::Knocked | Membership::Banned) => true,
            Some(Membership::Joined | Membership::Invited) => false,
        },
        ShareRefusal::NoOwnIdentity => facts.signing == OwnSigning::NoIdentity,
        ShareRefusal::ThisDeviceNotSigned => facts.signing == OwnSigning::DeviceNotSigned,
        ShareRefusal::NoIdentity => facts.identity == PersonIdentity::Missing,
        ShareRefusal::IdentityChanged => facts.identity == PersonIdentity::Changed,
        ShareRefusal::VerifiedPeopleOnly => facts.send_to == SendTo::Verified && facts.identity
            != PersonIdentity::Verified,
        ShareRefusal::NoSignedDevice => forall|i: int|
            0 <= i < devices.len() ==> !(#[trigger] devices[i]).signed,
        ShareRefusal::DevicesBlocked => forall|i: int|
            0 <= i < devices.len() ==> (#[trigger] devices[i]).signed ==> devices[i].blocked,
        ShareRefusal::BackupNotRead => facts.sessions == 0 && facts.more_in_backup
            && facts.confirmed,
        ShareRefusal::NoKeys => facts.sessions == 0 && !facts.more_in_backup,
    }
}

/// HX-1 a second time. The place of a reason in the list: of several that
/// hold, the one with the lowest is told.
pub closed spec fn spec_rank(why: ShareRefusal) -> int {
    match why {
        ShareRefusal::Yourself => 1,
        ShareRefusal::AccountsNotRead => 2,
        ShareRefusal::OwnAccount => 3,
        ShareRefusal::NotJoined => 4,
        ShareRefusal::EncryptionUnknown => 5,
        ShareRefusal::NotEncrypted => 6,
        ShareRefusal::HistoryUnknown => 7,
        ShareRefusal::HistoryClosed => 8,
        ShareRefusal::OnlyInvited => 9,
        ShareRefusal::PersonNotHere => 10,
        ShareRefusal::NoOwnIdentity => 11,
        ShareRefusal::ThisDeviceNotSigned => 12,
        ShareRefusal::NoIdentity => 13,
        ShareRefusal::IdentityChanged => 14,
        ShareRefusal::VerifiedPeopleOnly => 15,
        ShareRefusal::NoSignedDevice => 16,
        ShareRefusal::DevicesBlocked => 17,
        ShareRefusal::BackupNotRead => 18,
        ShareRefusal::NoKeys => 19,
    }
}

/// The permission to send one person the keys of one room. Its fields are
/// private and it cannot be copied: only [`share_history`] makes one, and the
/// call that uploads the file and sends its key takes it by value, so one yes
/// shares once (HX-4).
pub struct SharePermit {
    /// The room whose keys may go.
    room: u64,
    /// The person they may go to.
    person: u64,
    /// The facts the permit was issued under. Ghost state, erased from the
    /// built code; the underscore tells rustc that the field is unread there on
    /// purpose.
    _issued: Ghost<(ShareFacts, Seq<TheirDevice>)>,
}

impl View for SharePermit {
    type V = SharePermitModel;

    closed spec fn view(&self) -> SharePermitModel {
        SharePermitModel { room: self.room, person: self.person }
    }
}

impl SharePermit {
    /// The facts this permit was issued under.
    pub closed spec fn issued_under(self) -> (ShareFacts, Seq<TheirDevice>) {
        self._issued@
    }

    /// HX-4. The facts the permit was issued under lead to this permit.
    #[verifier::type_invariant]
    spec fn issued_for_this_share(self) -> bool {
        spec_share(self._issued@.0, self._issued@.1) == ShareModel::Go(self@)
    }

    /// The room whose keys may go. The call that takes the permit puts the
    /// sessions of this room in the file, by [`session_goes`].
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_share(self.issued_under().0, self.issued_under().1) == ShareModel::Go(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The person they may go to. The call that takes the permit sends the
    /// file's key to devices of this person, by [`device_gets`].
    pub fn person(&self) -> (person: u64)
        ensures
            person == self@.person,
            spec_share(self.issued_under().0, self.issued_under().1) == ShareModel::Go(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.person
    }
}

/// What a wish to share leads to. It is not `Copy` and not `Clone`, since it
/// may carry a permit.
pub enum ShareAnswer {
    /// Nothing is shared, and the user is told why.
    Refused(ShareRefusal),
    /// Nothing is shared yet: the user is asked, and when they say yes it is
    /// judged again, with facts read then.
    Ask(Mentions),
    /// Share the keys of the room that the permit names with the person that it
    /// names.
    Go(SharePermit),
}

impl View for ShareAnswer {
    type V = ShareModel;

    closed spec fn view(&self) -> ShareModel {
        match self {
            ShareAnswer::Refused(why) => ShareModel::Refused(*why),
            ShareAnswer::Ask(mentions) => ShareModel::Ask(*mentions),
            ShareAnswer::Go(permit) => ShareModel::Go(permit@),
        }
    }
}

/// Decides whether the account shares a room's older messages with a person.
/// `devices` are the person's, as the account's store has them now. It is asked
/// for the question, and again once the user said yes, each time with facts read
/// for it: it remembers nothing.
///
/// - HX-1: refused exactly when a [`ShareRefusal`] holds, and the first of the
///   list that does is told.
/// - HX-2: what is not refused is asked about until the user has said yes, and
///   nothing goes without that yes.
/// - HX-3: the question says how many devices get nothing and why, whether
///   another member has the same name, and whether the person is not verified.
/// - HX-4: the permit is for this room and this person.
/// - HX-19: the function has no precondition and never panics.
pub fn share_history(facts: ShareFacts, devices: &[TheirDevice]) -> (answer: ShareAnswer)
    ensures
        answer@ == spec_share(facts, devices@),
        // HX-1. The reason that is told holds, and none before it does.
        answer matches ShareAnswer::Refused(why) ==> spec_stands(facts, devices@, why),
        answer matches ShareAnswer::Refused(why) ==> forall|other: ShareRefusal| #[trigger]
            spec_stands(facts, devices@, other) ==> spec_rank(why) <= spec_rank(other),
        // HX-1. Where one holds, nothing is asked and nothing goes.
        !(answer is Refused) ==> forall|why: ShareRefusal|
            !#[trigger] spec_stands(facts, devices@, why),
        // HX-2.
        !facts.confirmed ==> !(answer is Go),
        facts.confirmed ==> !(answer is Ask),
        // HX-2. All that has to hold before a key goes, in one place.
        answer is Go <==> {
            &&& facts.confirmed
            &&& facts.whose == PartyKind::Other
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& facts.encrypted == Some(true)
            &&& facts.visibility == HistoryVisibility::Shared || facts.visibility
                == HistoryVisibility::WorldReadable
            &&& facts.signing == OwnSigning::DeviceSigned
            &&& facts.identity == PersonIdentity::Verified || (facts.identity
                == PersonIdentity::NotVerified && facts.send_to != SendTo::Verified)
            &&& exists|i: int|
                0 <= i < devices@.len() && (#[trigger] devices@[i]).signed && !devices@[i].blocked
            &&& facts.sessions > 0
        },
        // HX-3.
        answer matches ShareAnswer::Ask(mentions) ==> {
            &&& mentions.same_name == facts.same_name
            &&& mentions.not_verified <==> facts.identity == PersonIdentity::NotVerified
            &&& mentions.not_signed == 0 <==> forall|i: int|
                0 <= i < devices@.len() ==> (#[trigger] devices@[i]).signed
            &&& mentions.blocked == 0 <==> forall|i: int|
                0 <= i < devices@.len() ==> !((#[trigger] devices@[i]).signed
                    && devices@[i].blocked)
            &&& mentions.not_signed + mentions.blocked < devices@.len()
        },
        // HX-4.
        answer matches ShareAnswer::Go(permit) ==> permit@.room == facts.room && permit@.person
            == facts.person && permit.issued_under() == (facts, devices@),
{
    let _ = (facts, devices);
    ShareAnswer::Refused(ShareRefusal::NoKeys)
}

/// Decides whether one of the person's devices gets the key of the file. The
/// shell asks it for each device once the homeserver was asked for them anew,
/// with the identity as it is then.
///
/// - HX-5: exactly a device that the person's identity signed and the user did
///   not block, of a person whose identity is there and has not changed since
///   the user verified it; and under `verified-devices` only of a person the
///   user verified. A device that is only marked as verified by hand gets
///   nothing, whatever the setting.
/// - HX-19: the function has no precondition and never panics.
pub fn device_gets(identity: PersonIdentity, send_to: SendTo, device: TheirDevice) -> (gets: bool)
    ensures
        gets == spec_device_gets(identity, send_to, device),
        // HX-5.
        !device.signed || device.blocked ==> !gets,
        identity == PersonIdentity::Missing || identity == PersonIdentity::Changed ==> !gets,
        device.signed && !device.blocked && identity == PersonIdentity::Verified ==> gets,
        device.signed && !device.blocked && identity == PersonIdentity::NotVerified ==> (gets
            <==> send_to == SendTo::All || send_to == SendTo::CrossSigned),
{
    let _ = (identity, send_to, device);
    false
}

/// Decides whether the key of a session is in the file for `room`. The shell
/// counts [`ShareFacts::sessions`] by it, and fills the file by it.
///
/// - HX-6: exactly a session of this room that its creator marked as shareable.
/// - HX-19: the function has no precondition and never panics.
pub fn session_goes(room: u64, session: HeldSession) -> (goes: bool)
    ensures
        goes == spec_session_goes(room, session),
        // HX-6.
        session.room != room ==> !goes,
        !session.shareable ==> !goes,
        goes || session.room != room || !session.shareable,
{
    let _ = (room, session);
    false
}

// ---------------------------------------------------------------------------
// Offers.
// ---------------------------------------------------------------------------
/// The device that sent a bundle's details, as the account's store has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SenderDevice {
    /// The store has no such device of the sender.
    Unknown,
    /// The sender's identity did not sign it, or there is none.
    NotSigned,
    /// The sender's identity, as it is now, signed it.
    Signed,
}

/// What decides whether an offer is shown and may be approved.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OfferFacts {
    /// The account's membership of the room, `None` for a room it does not know.
    pub membership: Option<Membership>,
    /// The sender's membership of the room, `None` where it is not known.
    pub their_membership: Option<Membership>,
    /// The account ignores the sender.
    pub ignored: bool,
    /// The device that sent the offer.
    pub device: SenderDevice,
    /// The sender's identity.
    pub identity: PersonIdentity,
}

/// How the user knows the person whose offer they may approve.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KnownAs {
    /// The user has not compared keys with them, and is told so.
    NotVerified,
    /// The user has compared keys with them.
    Verified,
}

/// Why an offer is not shown and not approved. Where several hold, the first of
/// this list is told.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferRefusal {
    /// The account is not in the room, or not yet.
    NotJoined,
    /// The sender is not in the room.
    SenderNotHere,
    /// The account ignores the sender.
    Ignored,
    /// The device that sent it is not known.
    DeviceUnknown,
    /// The sender did not sign the device that sent it.
    DeviceNotSigned,
    /// The sender's identity changed after the user verified them.
    IdentityChanged,
}

/// An invitation to the room that the account accepted on this device, as
/// matrix-sdk has it written down (`RoomPendingKeyBundleDetails`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InviteTaken {
    /// Who invited the account.
    pub by: u64,
    /// How long ago it was accepted, in whole milliseconds, `None` when the
    /// clock says that it is still to come.
    pub ms_ago: Option<u64>,
}

/// What is known when the details of a bundle arrive.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArrivalFacts {
    /// The account's membership of the room, `None` for a room it does not know.
    pub membership: Option<Membership>,
    /// The sender is the account's own user, on another device.
    pub own: bool,
    /// The account ignores the sender.
    pub ignored: bool,
    /// The invitation matrix-sdk waits for a bundle of, if there is one for the
    /// room.
    pub invite: Option<InviteTaken>,
}

/// Where an offer stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferPhase {
    /// It waits for the user.
    Waiting,
    /// The user approved it, and its bundle is being fetched and imported.
    Fetching,
    /// The last fetch failed in a way that can pass. It waits for the user
    /// again.
    Failed,
}

/// One offer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// Its key, which no other offer of the same [`Offers`] ever has.
    pub key: u64,
    /// The room the older messages are of.
    pub room: u64,
    /// Who offers them.
    pub sender: u64,
    /// Where it stands.
    pub phase: OfferPhase,
}

/// What is written down of an offer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SavedOffer {
    /// The room.
    pub room: u64,
    /// Who offers.
    pub sender: u64,
}

/// How a fetch and its import ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchEnd {
    /// The keys were taken.
    Done,
    /// It failed in a way that can pass, such as the network.
    FailedForNow,
    /// It failed for good: the file is gone, too large, not a bundle or without
    /// a usable key.
    FailedForGood,
}

/// What happened to an account's offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferInput {
    /// The details of a bundle arrived.
    Arrived {
        /// The room.
        room: u64,
        /// Who sent it.
        sender: u64,
        /// What is known of them.
        facts: ArrivalFacts,
    },
    /// The user approves an offer.
    Approved {
        /// The offer.
        key: u64,
        /// What is known of the sender, asked for after the press.
        now: OfferFacts,
    },
    /// The user does not want an offer now.
    NotNow {
        /// The offer.
        key: u64,
    },
    /// A fetch the shell was told to make has ended.
    Ended {
        /// The offer of the [`OfferAction::Fetch`].
        key: u64,
        /// How.
        end: FetchEnd,
    },
    /// The account accepted an invitation on this device, so matrix-sdk takes
    /// this person's bundle by itself.
    InvitationAccepted {
        /// The room.
        room: u64,
        /// Who invited.
        sender: u64,
    },
    /// The account is no longer in a room.
    Left {
        /// The room.
        room: u64,
    },
    /// The account ignores a person.
    Ignored {
        /// The person.
        sender: u64,
    },
}

/// What the shell does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferAction {
    /// Nothing but writing the offers down, where they changed.
    Nothing,
    /// Fetch the bundle that this person sent for this room, and import it. The
    /// shell asks [`Offers::wanted`] right before the import, and reports the
    /// end under the same key.
    Fetch {
        /// The offer.
        key: u64,
        /// The room.
        room: u64,
        /// Who offered.
        sender: u64,
    },
    /// Tell the user why the offer cannot be approved. It stays as it is.
    Refused {
        /// The offer.
        key: u64,
        /// Why.
        why: OfferRefusal,
    },
    /// Tell the user how the fetch ended.
    Ended {
        /// The offer. It is gone unless the end is
        /// [`FetchEnd::FailedForNow`].
        key: u64,
        /// The room.
        room: u64,
        /// Who offered.
        sender: u64,
        /// How it ended.
        end: FetchEnd,
    },
}

/// The offers of an account, as the rule sees them.
pub ghost struct OffersModel {
    /// The key the next offer gets.
    pub next: u64,
    /// The offers, the oldest first.
    pub offers: Seq<Offer>,
}

/// Which offers go.
pub ghost enum Gone {
    /// That of this person for this room.
    Pair(u64, u64),
    /// The one with this key.
    Key(u64),
    /// All of this room.
    Room(u64),
    /// All of this person.
    Sender(u64),
}

/// Whether an offer is among those that go.
pub closed spec fn spec_goes(gone: Gone, offer: Offer) -> bool {
    match gone {
        Gone::Pair(room, sender) => offer.room == room && offer.sender == sender,
        Gone::Key(key) => offer.key == key,
        Gone::Room(room) => offer.room == room,
        Gone::Sender(sender) => offer.sender == sender,
    }
}

/// The offers that are left, in their order.
pub closed spec fn spec_without(offers: Seq<Offer>, gone: Gone) -> Seq<Offer>
    decreases offers.len(),
{
    if offers.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_without(offers.drop_last(), gone);
        if spec_goes(gone, offers.last()) {
            before
        } else {
            before.push(offers.last())
        }
    }
}

/// How many offers are of a room.
pub closed spec fn spec_in_room(offers: Seq<Offer>, room: u64) -> nat
    decreases offers.len(),
{
    if offers.len() == 0 {
        0
    } else {
        spec_in_room(offers.drop_last(), room) + if offers.last().room == room {
            1nat
        } else {
            0
        }
    }
}

/// The offer with a key, if there is one.
pub closed spec fn spec_offer(offers: Seq<Offer>, key: u64) -> Option<Offer>
    decreases offers.len(),
{
    if offers.len() == 0 {
        None
    } else if offers.last().key == key {
        Some(offers.last())
    } else {
        spec_offer(offers.drop_last(), key)
    }
}

/// The offers with that of a key in another phase.
pub closed spec fn spec_phased(offers: Seq<Offer>, key: u64, phase: OfferPhase) -> Seq<Offer> {
    Seq::new(
        offers.len(),
        |i: int|
            if offers[i].key == key {
                Offer { phase, ..offers[i] }
            } else {
                offers[i]
            },
    )
}

/// HX-8, HX-9. The offers are such as an account may have: their keys ascend
/// and lie below the counter, no person has two for one room, and there are not
/// more than there may be.
pub closed spec fn spec_sound(m: OffersModel) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < m.offers.len() ==> (#[trigger] m.offers[i]).key < (#[trigger] m.offers[j]).key
    &&& forall|i: int| 0 <= i < m.offers.len() ==> (#[trigger] m.offers[i]).key < m.next
    &&& forall|i: int, j: int|
        0 <= i < j < m.offers.len() ==> !((#[trigger] m.offers[i]).room == (
        #[trigger] m.offers[j]).room && m.offers[i].sender == m.offers[j].sender)
    &&& m.offers.len() <= 32
    &&& forall|room: u64| #[trigger] spec_in_room(m.offers, room) <= 4
}

/// HX-7. Whether matrix-sdk takes a bundle of this person by itself: they
/// invited the account, which accepted on this device less than 24 hours ago.
pub closed spec fn spec_sdk_takes(sender: u64, invite: Option<InviteTaken>) -> bool {
    match invite {
        Some(InviteTaken { by, ms_ago: Some(ms_ago) }) => by == sender && ms_ago < SDK_TAKES_MS,
        _ => false,
    }
}

/// HX-8. The offers once a person's newest for a room is there: their older one
/// is gone, and the new one stands last under the next key, where there is room
/// for it and a key is left.
pub closed spec fn spec_taken(m: OffersModel, room: u64, sender: u64) -> OffersModel {
    let others = spec_without(m.offers, Gone::Pair(room, sender));
    if others.len() < MOST_OFFERS && spec_in_room(others, room) < MOST_ROOM_OFFERS && m.next
        < u64::MAX {
        OffersModel {
            next: (m.next + 1) as u64,
            offers: others.push(Offer { key: m.next, room, sender, phase: OfferPhase::Waiting }),
        }
    } else {
        OffersModel { next: m.next, offers: others }
    }
}

/// HX-7, HX-8. The offers once the details of a bundle arrived. One for a room
/// the account has not joined is no offer; [`Ahead`] notes it. The store keeps
/// one bundle of a person for a room, so an older offer is of nothing any more,
/// also where the new one is no offer.
pub closed spec fn spec_arrived(
    m: OffersModel,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
) -> OffersModel {
    if facts.membership != Some(Membership::Joined) || facts.own || facts.ignored || spec_sdk_takes(
        sender,
        facts.invite,
    ) {
        OffersModel { next: m.next, offers: spec_without(m.offers, Gone::Pair(room, sender)) }
    } else {
        spec_taken(m, room, sender)
    }
}

/// HX-14. Whether an offer is shown and may be approved, and why not.
pub closed spec fn spec_judged(facts: OfferFacts) -> Result<KnownAs, OfferRefusal> {
    if facts.membership != Some(Membership::Joined) {
        Err(OfferRefusal::NotJoined)
    } else if facts.their_membership != Some(Membership::Joined) {
        Err(OfferRefusal::SenderNotHere)
    } else if facts.ignored {
        Err(OfferRefusal::Ignored)
    } else if facts.device is Unknown {
        Err(OfferRefusal::DeviceUnknown)
    } else if facts.device is NotSigned || facts.identity is Missing {
        Err(OfferRefusal::DeviceNotSigned)
    } else if facts.identity is Changed {
        Err(OfferRefusal::IdentityChanged)
    } else if facts.identity is NotVerified {
        Ok(KnownAs::NotVerified)
    } else {
        Ok(KnownAs::Verified)
    }
}

/// HX-10. An approval: an offer that waits is fetched where it may be, and
/// anything else changes nothing.
pub closed spec fn spec_approved(m: OffersModel, key: u64, facts: OfferFacts) -> (
    OffersModel,
    OfferAction,
) {
    match spec_offer(m.offers, key) {
        None => (m, OfferAction::Nothing),
        Some(offer) => if offer.phase is Fetching {
            (m, OfferAction::Nothing)
        } else {
            match spec_judged(facts) {
                Err(why) => (m, OfferAction::Refused { key, why }),
                Ok(_) => (
                    OffersModel {
                        next: m.next,
                        offers: spec_phased(m.offers, key, OfferPhase::Fetching),
                    },
                    OfferAction::Fetch { key, room: offer.room, sender: offer.sender },
                ),
            }
        },
    }
}

/// HX-11. The end of a fetch: one that can be tried again leaves the offer, and
/// any other ends it. An end for an offer that is not being fetched is none.
pub closed spec fn spec_ended(m: OffersModel, key: u64, end: FetchEnd) -> (
    OffersModel,
    OfferAction,
) {
    match spec_offer(m.offers, key) {
        None => (m, OfferAction::Nothing),
        Some(offer) => if !(offer.phase is Fetching) {
            (m, OfferAction::Nothing)
        } else {
            let offers = if end is FailedForNow {
                spec_phased(m.offers, key, OfferPhase::Failed)
            } else {
                spec_without(m.offers, Gone::Key(key))
            };
            (
                OffersModel { next: m.next, offers },
                OfferAction::Ended { key, room: offer.room, sender: offer.sender, end },
            )
        },
    }
}

/// HX-7 to HX-12. The whole rule: the offers after one input, and what the
/// shell does.
pub closed spec fn spec_step(m: OffersModel, input: OfferInput) -> (OffersModel, OfferAction) {
    let after = |gone: Gone|
        (OffersModel { next: m.next, offers: spec_without(m.offers, gone) }, OfferAction::Nothing);
    match input {
        OfferInput::Arrived { room, sender, facts } => (
            spec_arrived(m, room, sender, facts),
            OfferAction::Nothing,
        ),
        OfferInput::Approved { key, now } => spec_approved(m, key, now),
        OfferInput::NotNow { key } => after(Gone::Key(key)),
        OfferInput::Ended { key, end } => spec_ended(m, key, end),
        OfferInput::InvitationAccepted { room, sender } => after(Gone::Pair(room, sender)),
        OfferInput::Left { room } => after(Gone::Room(room)),
        OfferInput::Ignored { sender } => after(Gone::Sender(sender)),
    }
}

/// HX-15. Whether the offer with a key is being fetched, so that its bundle may
/// be imported.
pub closed spec fn spec_wanted(m: OffersModel, key: u64) -> bool {
    spec_offer(m.offers, key) matches Some(offer) && offer.phase is Fetching
}

/// HX-13. The offers from a list that was written down, each taken as if its
/// details had arrived now, one after the other.
pub closed spec fn spec_restored(saved: Seq<SavedOffer>, first: u64) -> OffersModel
    decreases saved.len(),
{
    if saved.len() == 0 {
        OffersModel { next: first, offers: Seq::empty() }
    } else {
        spec_taken(spec_restored(saved.drop_last(), first), saved.last().room, saved.last().sender)
    }
}

/// HX-13. How many entries of a list are of a room.
pub closed spec fn spec_saved_in_room(saved: Seq<SavedOffer>, room: u64) -> nat
    decreases saved.len(),
{
    if saved.len() == 0 {
        0
    } else {
        spec_saved_in_room(saved.drop_last(), room) + if saved.last().room == room {
            1nat
        } else {
            0
        }
    }
}

/// HX-13. Whether a list is one that kyubi may have written.
pub closed spec fn spec_as_written(saved: Seq<SavedOffer>) -> bool {
    &&& saved.no_duplicates()
    &&& saved.len() <= 32
    &&& forall|room: u64| #[trigger] spec_saved_in_room(saved, room) <= 4
}

/// The offers after a run of inputs.
pub closed spec fn spec_run(m: OffersModel, inputs: Seq<OfferInput>) -> OffersModel
    decreases inputs.len(),
{
    if inputs.len() == 0 {
        m
    } else {
        spec_step(spec_run(m, inputs.drop_last()), inputs.last()).0
    }
}

/// What the input at a place of a run gets.
pub closed spec fn spec_action_at(m: OffersModel, inputs: Seq<OfferInput>, i: int) -> OfferAction {
    spec_step(spec_run(m, inputs.take(i)), inputs[i]).1
}

/// HX-8 a second time. Whether some offer is this person's for this room.
pub closed spec fn spec_offers(offers: Seq<Offer>, room: u64, sender: u64) -> bool {
    exists|i: int|
        0 <= i < offers.len() && (#[trigger] offers[i]).room == room && offers[i].sender == sender
}

/// HX-7, HX-8 a second time, by who is in and who is not: what an arrival does.
/// `one` is 1 where the person had an offer for the room already, whose place
/// the new one can take.
pub closed spec fn spec_arrival_in_words(
    before: OffersModel,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
    after: OffersModel,
) -> bool {
    let one: int = if spec_offers(before.offers, room, sender) {
        1
    } else {
        0
    };
    // Everybody else's offers stay, and none is added.
    &&& forall|offer: Offer|
        offer.room != room || offer.sender != sender ==> (#[trigger] after.offers.contains(offer)
            <==> before.offers.contains(
            offer,
        ))
        // The person's own is the new one, never the older.
    &&& forall|offer: Offer| #[trigger]
        after.offers.contains(offer) && offer.room == room && offer.sender == sender ==> offer.key
            == before.next && offer.phase == OfferPhase::Waiting
    &&& spec_offers(after.offers, room, sender) <==> {
        &&& facts.membership == Some(Membership::Joined)
        &&& !facts.own
        &&& !facts.ignored
        &&& facts.invite matches Some(invite) ==> invite.by != sender || (
        invite.ms_ago matches Some(ms_ago) ==> ms_ago >= 24 * 60 * 60 * 1000)
        &&& before.offers.len() - one < 32
        &&& spec_in_room(before.offers, room) - one < 4
        &&& before.next < u64::MAX
    }
    &&& after.next == before.next + if spec_offers(after.offers, room, sender) {
        1int
    } else {
        0
    }
}

/// HX-10 a second time: what an approval does, by the offer's place in the list.
pub closed spec fn spec_approval_in_words(
    before: OffersModel,
    key: u64,
    facts: OfferFacts,
    after: OffersModel,
    action: OfferAction,
) -> bool {
    match action {
        OfferAction::Fetch { key: named, room, sender } => {
            &&& named == key
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& !facts.ignored
            &&& facts.device == SenderDevice::Signed
            &&& facts.identity == PersonIdentity::NotVerified || facts.identity
                == PersonIdentity::Verified
            &&& after.next == before.next
            &&& exists|i: int|
                {
                    &&& 0 <= i < before.offers.len()
                    &&& (#[trigger] before.offers[i]).key == key
                    &&& before.offers[i].room == room
                    &&& before.offers[i].sender == sender
                    &&& before.offers[i].phase != OfferPhase::Fetching
                    &&& after.offers =~= before.offers.update(
                        i,
                        Offer { key, room, sender, phase: OfferPhase::Fetching },
                    )
                }
        },
        OfferAction::Refused { key: named, why } => {
            &&& named == key
            &&& after == before
            &&& exists|i: int|
                0 <= i < before.offers.len() && (#[trigger] before.offers[i]).key == key
                    && before.offers[i].phase != OfferPhase::Fetching
            &&& facts.membership != Some(Membership::Joined) || facts.their_membership != Some(
                Membership::Joined,
            ) || facts.ignored || facts.device != SenderDevice::Signed || facts.identity
                == PersonIdentity::Missing || facts.identity == PersonIdentity::Changed
        },
        // Approved twice, or gone.
        OfferAction::Nothing => {
            &&& after == before
            &&& forall|i: int|
                0 <= i < before.offers.len() && (#[trigger] before.offers[i]).key == key
                    ==> before.offers[i].phase == OfferPhase::Fetching
        },
        OfferAction::Ended { .. } => false,
    }
}

/// HX-11 a second time: what the end of a fetch does, by the offer's place in
/// the list.
pub closed spec fn spec_end_in_words(
    before: OffersModel,
    key: u64,
    end: FetchEnd,
    after: OffersModel,
    action: OfferAction,
) -> bool {
    match action {
        OfferAction::Ended { key: named, room, sender, end: told } => {
            &&& named == key
            &&& told == end
            &&& after.next == before.next
            &&& exists|i: int|
                {
                    &&& 0 <= i < before.offers.len()
                    &&& #[trigger] before.offers[i] == (Offer {
                        key,
                        room,
                        sender,
                        phase: OfferPhase::Fetching,
                    })
                    &&& end == FetchEnd::FailedForNow ==> after.offers =~= before.offers.update(
                        i,
                        Offer { key, room, sender, phase: OfferPhase::Failed },
                    )
                    &&& end != FetchEnd::FailedForNow ==> after.offers =~= before.offers.remove(i)
                }
        },
        OfferAction::Nothing => {
            &&& after == before
            &&& forall|i: int|
                0 <= i < before.offers.len() && (#[trigger] before.offers[i]).key == key
                    ==> before.offers[i].phase != OfferPhase::Fetching
        },
        OfferAction::Fetch { .. } | OfferAction::Refused { .. } => false,
    }
}

/// HX-11, HX-12 a second time: exactly the offers for which `goes` holds are
/// gone, and nothing else changed. That they keep their order follows from
/// their keys, which ascend.
spec fn spec_only_these_went(
    before: OffersModel,
    after: OffersModel,
    goes: spec_fn(Offer) -> bool,
) -> bool {
    &&& after.next == before.next
    &&& forall|offer: Offer| #[trigger]
        after.offers.contains(offer) <==> before.offers.contains(offer) && !goes(offer)
}

/// HX-7 to HX-12 a second time: what a step does, by who is in the list before
/// and after it.
pub closed spec fn spec_step_in_words(
    before: OffersModel,
    input: OfferInput,
    after: OffersModel,
    action: OfferAction,
) -> bool {
    match input {
        OfferInput::Arrived { room, sender, facts } => spec_arrival_in_words(
            before,
            room,
            sender,
            facts,
            after,
        ) && action == OfferAction::Nothing,
        OfferInput::Approved { key, now } => spec_approval_in_words(
            before,
            key,
            now,
            after,
            action,
        ),
        OfferInput::NotNow { key } => spec_only_these_went(before, after, |o: Offer| o.key == key)
            && action == OfferAction::Nothing,
        OfferInput::Ended { key, end } => spec_end_in_words(before, key, end, after, action),
        OfferInput::InvitationAccepted { room, sender } => spec_only_these_went(
            before,
            after,
            |o: Offer| o.room == room && o.sender == sender,
        ) && action == OfferAction::Nothing,
        OfferInput::Left { room } => spec_only_these_went(before, after, |o: Offer| o.room == room)
            && action == OfferAction::Nothing,
        OfferInput::Ignored { sender } => spec_only_these_went(
            before,
            after,
            |o: Offer| o.sender == sender,
        ) && action == OfferAction::Nothing,
    }
}

/// The offers of one account that wait for the user, or are being fetched. Only
/// [`Offers::none`] and [`Offers::restored`] make one, and only
/// [`Offers::step`] changes it.
pub struct Offers {
    /// The key the next offer gets.
    next: u64,
    /// The offers, the oldest first.
    offers: Vec<Offer>,
}

impl View for Offers {
    type V = OffersModel;

    closed spec fn view(&self) -> OffersModel {
        OffersModel { next: self.next, offers: self.offers@ }
    }
}

impl Offers {
    /// HX-8, HX-9. The offers are such as an account may have.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        spec_sound(self@)
    }

    /// No offers, for an account that never had one.
    pub fn none() -> (offers: Offers)
        ensures
            offers@.next == 0,
            offers@.offers.len() == 0,
    {
        Offers { next: 0, offers: Vec::new() }
    }

    /// The offers from the list that was written down, whatever it holds.
    /// `first` is the key the first of them gets: 0 at the start of kyubi, and
    /// what [`Offers::next_key`] of the account's offers before said where the
    /// account starts again in the same run, so that a key which a window still
    /// has names none of the new ones.
    ///
    /// - HX-13: a list that kyubi wrote comes back as it was, every offer
    ///   waiting for the user, also one that was being fetched. Of any other
    ///   list each entry is taken as if it arrived now, so the limits hold and
    ///   the last of several of one person for one room counts.
    /// - HX-19: the function has no precondition and never panics.
    pub fn restored(saved: &[SavedOffer], first: u64) -> (offers: Offers)
        ensures
            offers@ == spec_restored(saved@, first),
            spec_sound(offers@),
            offers@.next >= first,
            // HX-13. Nothing is made up, and nothing is fetched.
            forall|i: int|
                0 <= i < offers@.offers.len() ==> {
                    let offer = #[trigger] offers@.offers[i];
                    &&& offer.phase == OfferPhase::Waiting
                    &&& first <= offer.key
                    &&& saved@.contains(SavedOffer { room: offer.room, sender: offer.sender })
                },
            // HX-13. What kyubi wrote comes back whole and in its order.
            spec_as_written(saved@) && first + saved@.len() <= u64::MAX ==> {
                &&& offers@.next == first + saved@.len()
                &&& offers@.offers.len() == saved@.len()
                &&& forall|i: int|
                    0 <= i < saved@.len() ==> #[trigger] offers@.offers[i] == (Offer {
                        key: (first + i) as u64,
                        room: saved@[i].room,
                        sender: saved@[i].sender,
                        phase: OfferPhase::Waiting,
                    })
            },
    {
        let _ = saved;
        Offers { next: first, offers: Vec::new() }
    }

    /// The offers, the oldest first. What is written down of them is each one's
    /// room and sender, in this order.
    pub fn offers(&self) -> (offers: &[Offer])
        ensures
            offers@ == self@.offers,
            spec_sound(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.offers.as_slice()
    }

    /// The key the next offer gets. Every key that ever named an offer of this
    /// account is below it.
    pub fn next_key(&self) -> (next: u64)
        ensures
            next == self@.next,
            spec_sound(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.next
    }

    /// Decides whether what was fetched for the offer `key` may still be
    /// imported. The shell asks right before the import, in the same turn of the
    /// account's task.
    ///
    /// - HX-15: exactly while the offer is there and being fetched. So nothing
    ///   is imported once the user said not now, a newer bundle came, the
    ///   account left the room or ignored the person, or matrix-sdk took over.
    /// - HX-19: the function has no precondition and never panics.
    pub fn wanted(&self, key: u64) -> (wanted: bool)
        ensures
            wanted == spec_wanted(self@, key),
            // HX-15.
            wanted <==> exists|i: int|
                0 <= i < self@.offers.len() && (#[trigger] self@.offers[i]).key == key
                    && self@.offers[i].phase == OfferPhase::Fetching,
    {
        let _ = key;
        false
    }

    /// Takes one input, and says what the shell does.
    ///
    /// - HX-7: the details of a bundle become an offer where the account is in
    ///   the room, unless the sender is the account's own user or ignored, or
    ///   matrix-sdk takes the bundle by itself.
    /// - HX-8: a person has one offer for a room, the newest, under a new key;
    ///   there are at most 4 for a room and 32 for an account, and a further one
    ///   is not taken. Nobody's offer goes because of another person's.
    /// - HX-9: a key is the counter's, and no two offers ever have the same.
    /// - HX-10: an approval starts one fetch, of an offer that waits and may be
    ///   approved with these facts. Any other changes nothing.
    /// - HX-11: not now ends an offer. So does the end of its fetch, unless it
    ///   can be tried again; and an end for an offer that is not being fetched
    ///   changes nothing.
    /// - HX-12: an accepted invitation ends the offer of the person who invited,
    ///   leaving a room all of the room, and ignoring somebody all of theirs.
    /// - HX-19: the function has no precondition and never panics.
    pub fn step(&mut self, input: OfferInput) -> (action: OfferAction)
        ensures
            (final(self)@, action) == spec_step(old(self)@, input),
            spec_sound(old(self)@),
            spec_sound(final(self)@),
            // HX-7 to HX-12, by who is in the list before and after.
            spec_step_in_words(old(self)@, input, final(self)@, action),
            // HX-9.
            old(self)@.next <= final(self)@.next,
            // HX-10. Only the user's approval starts a fetch.
            action is Fetch ==> input is Approved,
    {
        let _ = input;
        proof {
            use_type_invariant(&*self);
        }
        OfferAction::Nothing
    }
}

/// Decides whether an offer is shown, and how the user knows who offers. An
/// approval is judged by the same rule, with facts read after the press.
///
/// - HX-14: shown exactly when the account and the sender are both in the room,
///   the sender is not ignored, the sender's identity signed the device that
///   sent it, and that identity did not change after the user verified it. A
///   person the user has not verified is told apart from one they have.
/// - HX-19: the function has no precondition and never panics.
pub fn offer_judged(facts: OfferFacts) -> (judged: Result<KnownAs, OfferRefusal>)
    ensures
        judged == spec_judged(facts),
        // HX-14.
        judged == Ok::<KnownAs, OfferRefusal>(KnownAs::Verified) <==> facts.membership == Some(
            Membership::Joined,
        ) && facts.their_membership == Some(Membership::Joined) && !facts.ignored && facts.device
            == SenderDevice::Signed && facts.identity == PersonIdentity::Verified,
        judged == Ok::<KnownAs, OfferRefusal>(KnownAs::NotVerified) <==> facts.membership == Some(
            Membership::Joined,
        ) && facts.their_membership == Some(Membership::Joined) && !facts.ignored && facts.device
            == SenderDevice::Signed && facts.identity == PersonIdentity::NotVerified,
        // HX-14. The reason that is told holds, and those before it do not.
        judged matches Err(why) ==> match why {
            OfferRefusal::NotJoined => facts.membership != Some(Membership::Joined),
            OfferRefusal::SenderNotHere => facts.membership == Some(Membership::Joined)
                && facts.their_membership != Some(Membership::Joined),
            OfferRefusal::Ignored => facts.membership == Some(Membership::Joined)
                && facts.their_membership == Some(Membership::Joined) && facts.ignored,
            OfferRefusal::DeviceUnknown => !facts.ignored && facts.device == SenderDevice::Unknown,
            OfferRefusal::DeviceNotSigned => !facts.ignored && (facts.device
                == SenderDevice::NotSigned || (facts.device == SenderDevice::Signed
                && facts.identity == PersonIdentity::Missing)),
            OfferRefusal::IdentityChanged => !facts.ignored && facts.device == SenderDevice::Signed
                && facts.identity == PersonIdentity::Changed,
        },
{
    let _ = facts;
    Err(OfferRefusal::NotJoined)
}

// ---------------------------------------------------------------------------
// Bundles ahead of the joining.
// ---------------------------------------------------------------------------
/// The note that a bundle of a person came for a room that the account had not
/// joined. The bundle's details stay in matrix-sdk's store.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Note {
    /// The room.
    pub room: u64,
    /// Who sent it.
    pub sender: u64,
}

/// The notes that are not of a person for a room, in their order.
pub closed spec fn spec_not_of_pair(notes: Seq<Note>, room: u64, sender: u64) -> Seq<Note> {
    notes.filter(|note: Note| !(note.room == room && note.sender == sender))
}

/// HX-22. The notes that are of a room, in their order.
pub closed spec fn spec_of_room(notes: Seq<Note>, room: u64) -> Seq<Note> {
    notes.filter(|note: Note| note.room == room)
}

/// HX-22. The notes that are not of a room, in their order.
pub closed spec fn spec_not_of_room(notes: Seq<Note>, room: u64) -> Seq<Note> {
    notes.filter(|note: Note| note.room != room)
}

/// HX-22. The notes that are not of a person, in their order.
pub closed spec fn spec_not_of_sender(notes: Seq<Note>, sender: u64) -> Seq<Note> {
    notes.filter(|note: Note| note.sender != sender)
}

/// HX-21. How many notes are of a person.
pub closed spec fn spec_notes_of(notes: Seq<Note>, sender: u64) -> nat
    decreases notes.len(),
{
    if notes.len() == 0 {
        0
    } else {
        spec_notes_of(notes.drop_last(), sender) + if notes.last().sender == sender {
            1nat
        } else {
            0
        }
    }
}

/// HX-21. Whether nobody has more notes than this person.
pub closed spec fn spec_has_most(notes: Seq<Note>, sender: u64) -> bool {
    forall|i: int|
        0 <= i < notes.len() ==> spec_notes_of(notes, (#[trigger] notes[i]).sender)
            <= spec_notes_of(notes, sender)
}

/// HX-21. The place of a person's oldest note from `from` on, or the length
/// where they have none.
pub closed spec fn spec_oldest_of(notes: Seq<Note>, sender: u64, from: int) -> int
    decreases notes.len() - from,
{
    if from >= notes.len() || notes[from].sender == sender {
        from
    } else {
        spec_oldest_of(notes, sender, from + 1)
    }
}

/// HX-21. The place, from `from` on, of the oldest note of the people who have
/// the most.
pub closed spec fn spec_oldest_of_most(notes: Seq<Note>, from: int) -> int
    decreases notes.len() - from,
{
    if from >= notes.len() || spec_has_most(notes, notes[from].sender) {
        from
    } else {
        spec_oldest_of_most(notes, from + 1)
    }
}

/// HX-20, HX-21. The notes with one more, which stands last. The person's older
/// one for the room is gone. Where the person has too many now, their oldest
/// goes, and where there are too many of all, the oldest of whoever has the
/// most.
pub closed spec fn spec_noted(notes: Seq<Note>, room: u64, sender: u64) -> Seq<Note> {
    let next = spec_not_of_pair(notes, room, sender).push(Note { room, sender });
    if spec_notes_of(next, sender) > MOST_SENDER_NOTES {
        next.remove(spec_oldest_of(next, sender, 0))
    } else if next.len() > MOST_NOTES {
        next.remove(spec_oldest_of_most(next, 0))
    } else {
        next
    }
}

/// HX-20. The notes once the details of a bundle arrived. In a room the account
/// is in it is for [`Offers`] and not noted, and neither is one of the account's
/// own user or of somebody ignored; an older note of the same person and room
/// goes all the same, since the store keeps their newest bundle alone.
pub closed spec fn spec_ahead_arrived(
    notes: Seq<Note>,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
) -> Seq<Note> {
    if facts.membership == Some(Membership::Joined) || facts.own || facts.ignored {
        spec_not_of_pair(notes, room, sender)
    } else {
        spec_noted(notes, room, sender)
    }
}

/// HX-22. Whose bundles are noted for a room, the oldest first.
pub closed spec fn spec_senders(notes: Seq<Note>, room: u64) -> Seq<u64> {
    spec_of_room(notes, room).map_values(|note: Note| note.sender)
}

/// HX-23. The notes from a list that was written down, each taken as if its
/// bundle had come now, one after the other.
pub closed spec fn spec_ahead_restored(saved: Seq<Note>) -> Seq<Note>
    decreases saved.len(),
{
    if saved.len() == 0 {
        Seq::empty()
    } else {
        spec_noted(spec_ahead_restored(saved.drop_last()), saved.last().room, saved.last().sender)
    }
}

/// HX-20, HX-21. The notes are such as an account may have: none is there twice,
/// and there are not more than there may be.
pub closed spec fn spec_ahead_sound(notes: Seq<Note>) -> bool {
    &&& notes.no_duplicates()
    &&& notes.len() <= 512
    &&& forall|sender: u64| #[trigger] spec_notes_of(notes, sender) <= 128
}

/// HX-20 to HX-22 a second time. Whether one note is there and another after it.
pub closed spec fn spec_older(notes: Seq<Note>, older: Note, newer: Note) -> bool {
    exists|i: int, j: int|
        0 <= i < j < notes.len() && #[trigger] notes[i] == older && #[trigger] notes[j] == newer
}

/// HX-21 a second time: whether `gone` is the note that has to go for a new one
/// of `sender`, where there is no place. A person with 128 loses their own
/// oldest. Else it is one of a person of whom nobody has more, the new one
/// counted, and every older note is of a person who has fewer.
pub closed spec fn spec_has_to_go(before: Seq<Note>, sender: u64, gone: Note) -> bool {
    let has = |who: u64|
        spec_notes_of(before, who) + if who == sender {
            1int
        } else {
            0
        };
    if spec_notes_of(before, sender) == 128 {
        &&& gone.sender == sender
        &&& forall|older: Note| #[trigger]
            spec_older(before, older, gone) ==> older.sender != sender
    } else {
        &&& has(sender) <= has(gone.sender)
        &&& forall|other: Note| #[trigger]
            before.contains(other) ==> has(other.sender) <= has(gone.sender)
        &&& forall|older: Note| #[trigger]
            spec_older(before, older, gone) ==> has(older.sender) < has(gone.sender)
    }
}

/// HX-20, HX-21 a second time, by who is in and who is not: what an arrival does
/// to the notes. `one` is 1 where the person had a note for the room already.
pub closed spec fn spec_noting_in_words(
    before: Seq<Note>,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
    after: Seq<Note>,
) -> bool {
    let new = Note { room, sender };
    let one: int = if before.contains(new) {
        1
    } else {
        0
    };
    let noted = facts.membership != Some(Membership::Joined) && !facts.own && !facts.ignored;
    let full = noted && one == 0 && (spec_notes_of(before, sender) == 128 || before.len() == 512);
    // One goes where there is no place, and none where there is.
    let many: int = before.len() - one + if !noted || full {
        0int
    } else {
        1
    };
    // The new one is the newest, or not there. None is made up, and those that
    // stay keep their order.
    &&& noted ==> after.len() > 0 && after.last() == new
    &&& !noted ==> !after.contains(new)
    &&& forall|note: Note| #[trigger] after.contains(note) && note != new ==> before.contains(note)
    &&& forall|older: Note, newer: Note| #[trigger]
        spec_older(after, older, newer) && newer != new ==> spec_older(before, older, newer)
    &&& forall|gone: Note| #[trigger]
        before.contains(gone) && !after.contains(gone) && gone != new ==> full && spec_has_to_go(
            before,
            sender,
            gone,
        )
    &&& after.len() == many
}

/// HX-22 a second time: exactly the notes for which `goes` holds are gone, and
/// the others keep their order.
pub closed spec fn spec_only_these_notes_went(
    before: Seq<Note>,
    after: Seq<Note>,
    goes: spec_fn(Note) -> bool,
) -> bool {
    &&& forall|note: Note| #[trigger] after.contains(note) <==> before.contains(note) && !goes(note)
    &&& forall|older: Note, newer: Note| #[trigger]
        spec_older(after, older, newer) ==> spec_older(before, older, newer)
}

/// The bundles of an account that came for rooms it has not joined yet. Only
/// [`Ahead::none`] and [`Ahead::restored`] make one. A note is not shown, and
/// nothing is fetched for it.
pub struct Ahead {
    /// The notes, the oldest first.
    notes: Vec<Note>,
}

impl View for Ahead {
    type V = Seq<Note>;

    closed spec fn view(&self) -> Seq<Note> {
        self.notes@
    }
}

impl Ahead {
    /// HX-20, HX-21. The notes are such as an account may have.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        spec_ahead_sound(self@)
    }

    /// No notes, for an account that never had one.
    pub fn none() -> (ahead: Ahead)
        ensures
            ahead@.len() == 0,
    {
        Ahead { notes: Vec::new() }
    }

    /// The notes from the list that was written down, whatever it holds.
    ///
    /// - HX-23: a list that kyubi wrote comes back as it was. Of any other list
    ///   each entry is taken as if its bundle came now, so the limits hold and
    ///   the last of several of one person for one room counts.
    /// - HX-19: the function has no precondition and never panics.
    pub fn restored(saved: &[Note]) -> (ahead: Ahead)
        ensures
            ahead@ == spec_ahead_restored(saved@),
            spec_ahead_sound(ahead@),
            // HX-23. Nothing is made up.
            forall|note: Note| #[trigger] ahead@.contains(note) ==> saved@.contains(note),
            // HX-23. The last entry is always there.
            saved@.len() > 0 ==> ahead@.len() > 0 && ahead@.last() == saved@.last(),
            // HX-23. What kyubi wrote comes back whole and in its order.
            saved@.no_duplicates() && saved@.len() <= 512 && (forall|sender: u64| #[trigger]
                spec_notes_of(saved@, sender) <= 128) ==> ahead@ == saved@,
    {
        let _ = saved;
        Ahead { notes: Vec::new() }
    }

    /// The notes, the oldest first. They are written down as they are, in this
    /// order.
    pub fn notes(&self) -> (notes: &[Note])
        ensures
            notes@ == self@,
            spec_ahead_sound(self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.notes.as_slice()
    }

    /// Takes the details of a bundle that arrived. The shell gives every arrival
    /// to [`Offers::step`] and to this, with the same facts.
    ///
    /// - HX-20: noted is a bundle for a room the account is not in, unless the
    ///   sender is the account's own user or ignored. A person has one note for a
    ///   room, at the newest place. Whatever arrives, an older note of the same
    ///   person and room goes.
    /// - HX-21: at most 512 are noted, and 128 of one person. For one more than
    ///   128 of a person their oldest goes. For one more than 512 the oldest note
    ///   goes of the people who have the most, the new one counted.
    /// - HX-19: the function has no precondition and never panics.
    pub fn arrived(&mut self, room: u64, sender: u64, facts: ArrivalFacts)
        ensures
            final(self)@ == spec_ahead_arrived(old(self)@, room, sender, facts),
            spec_ahead_sound(old(self)@),
            spec_ahead_sound(final(self)@),
            // HX-20, HX-21, by who is in the list before and after.
            spec_noting_in_words(old(self)@, room, sender, facts, final(self)@),
    {
        proof {
            use_type_invariant(&*self);
        }
        let _ = (room, sender, facts);
    }

    /// The account joined a room. Takes its notes out and says whose bundles
    /// they are of, the oldest first. The shell gives each to [`Offers::step`]
    /// as an [`OfferInput::Arrived`], with facts read then.
    ///
    /// - HX-22: exactly the senders noted for this room, each once, the oldest
    ///   first; and exactly their notes go.
    /// - HX-19: the function has no precondition and never panics.
    pub fn joined(&mut self, room: u64) -> (senders: Vec<u64>)
        ensures
            final(self)@ == spec_not_of_room(old(self)@, room),
            senders@ == spec_senders(old(self)@, room),
            spec_ahead_sound(old(self)@),
            spec_ahead_sound(final(self)@),
            // HX-22.
            spec_only_these_notes_went(old(self)@, final(self)@, |note: Note| note.room == room),
            forall|sender: u64| #[trigger]
                senders@.contains(sender) <==> old(self)@.contains(Note { room, sender }),
            forall|i: int, j: int|
                0 <= i < j < senders@.len() ==> spec_older(
                    old(self)@,
                    Note { room, sender: #[trigger] senders@[i] },
                    Note { room, sender: #[trigger] senders@[j] },
                ),
    {
        let _ = room;
        proof {
            use_type_invariant(&*self);
        }
        Vec::new()
    }

    /// The account left a room, or declined its invitation.
    ///
    /// - HX-22: exactly the notes of this room go.
    /// - HX-19: the function has no precondition and never panics.
    pub fn left(&mut self, room: u64)
        ensures
            final(self)@ == spec_not_of_room(old(self)@, room),
            spec_ahead_sound(old(self)@),
            spec_ahead_sound(final(self)@),
            // HX-22.
            spec_only_these_notes_went(old(self)@, final(self)@, |note: Note| note.room == room),
    {
        proof {
            use_type_invariant(&*self);
        }
        let _ = room;
    }

    /// The account ignores a person.
    ///
    /// - HX-22: exactly the notes of this person go.
    /// - HX-19: the function has no precondition and never panics.
    pub fn ignored(&mut self, sender: u64)
        ensures
            final(self)@ == spec_not_of_sender(old(self)@, sender),
            spec_ahead_sound(old(self)@),
            spec_ahead_sound(final(self)@),
            // HX-22.
            spec_only_these_notes_went(
                old(self)@,
                final(self)@,
                |note: Note| note.sender == sender,
            ),
    {
        proof {
            use_type_invariant(&*self);
        }
        let _ = sender;
    }
}

// ---------------------------------------------------------------------------
// A downloaded bundle.
// ---------------------------------------------------------------------------
/// One key of a downloaded bundle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BundledKey {
    /// It is for the offer's room.
    pub for_room: bool,
    /// The bundle says that it came from a device with the Curve25519 key of one
    /// of the account's own devices.
    pub own_sender_key: bool,
    /// The bundle says that it came from a device with the Ed25519 key of one of
    /// the account's own devices.
    pub own_signing_key: bool,
    /// The session, as the shell's interned key of its ID.
    pub session: u64,
}

/// What is taken of a bundle.
pub enum BundleAnswer {
    /// It holds more keys than one may, and nothing of it is taken.
    TooManyKeys,
    /// It holds no key that can be taken.
    NothingUsable,
    /// The keys at these places are imported, in this order. The notice says how
    /// many they are.
    Take(Vec<usize>),
}

/// What a [`BundleAnswer`] says.
pub ghost enum BundleModel {
    /// [`BundleAnswer::TooManyKeys`].
    TooManyKeys,
    /// [`BundleAnswer::NothingUsable`].
    NothingUsable,
    /// [`BundleAnswer::Take`], with the places.
    Take(Seq<int>),
}

impl View for BundleAnswer {
    type V = BundleModel;

    closed spec fn view(&self) -> BundleModel {
        match self {
            BundleAnswer::TooManyKeys => BundleModel::TooManyKeys,
            BundleAnswer::NothingUsable => BundleModel::NothingUsable,
            BundleAnswer::Take(places) => BundleModel::Take(
                places@.map_values(|place: usize| place as int),
            ),
        }
    }
}

/// HX-17. Whether a key can be taken by itself: it is for the offer's room, and
/// not said to come from a device of the account.
pub closed spec fn spec_usable(key: BundledKey) -> bool {
    key.for_room && !key.own_sender_key && !key.own_signing_key
}

/// HX-17. Whether a session is among the usable keys.
pub closed spec fn spec_has_session(keys: Seq<BundledKey>, session: u64) -> bool {
    exists|i: int|
        0 <= i < keys.len() && spec_usable(#[trigger] keys[i]) && keys[i].session == session
}

/// HX-17. The places of the keys that are taken: each usable one whose session
/// no usable one before it has.
pub closed spec fn spec_places(keys: Seq<BundledKey>) -> Seq<int>
    decreases keys.len(),
{
    if keys.len() == 0 {
        Seq::empty()
    } else {
        let before = keys.drop_last();
        let key = keys.last();
        if spec_usable(key) && !spec_has_session(before, key.session) {
            spec_places(before).push(keys.len() - 1)
        } else {
            spec_places(before)
        }
    }
}

/// HX-16, HX-17. What is taken of a bundle.
pub closed spec fn spec_bundle(keys: Seq<BundledKey>) -> BundleModel {
    if keys.len() > MOST_BUNDLE_KEYS {
        BundleModel::TooManyKeys
    } else if spec_places(keys).len() == 0 {
        BundleModel::NothingUsable
    } else {
        BundleModel::Take(spec_places(keys))
    }
}

/// Decides whether the download of a bundle goes on. `read` is how many bytes
/// were read so far, those of the piece in hand among them. The shell may ask it
/// of the length the server names as well, before it reads.
///
/// - HX-16: exactly up to 32 MiB. A bundle that is read further is refused.
/// - HX-19: the function has no precondition and never panics.
pub fn download_goes_on(read: u64) -> (goes_on: bool)
    ensures
        goes_on == (read <= MOST_BUNDLE_BYTES),
        // HX-16.
        goes_on <==> read <= 32 * 1024 * 1024,
{
    let _ = read;
    false
}

/// Decides which keys of a downloaded bundle are imported, as places into
/// `keys`.
///
/// - HX-16: a bundle of more than 50,000 keys is refused whole.
/// - HX-17: taken is each key that is for the offer's room and is not said to
///   come from a device of the account, the first of each session, in the
///   bundle's order. A key that is not taken for its room or device does not
///   stand in the way of a later one of the same session.
/// - HX-19: the function has no precondition and never panics.
pub fn bundle_keys(keys: &[BundledKey]) -> (answer: BundleAnswer)
    ensures
        answer@ == spec_bundle(keys@),
        // HX-16.
        answer is TooManyKeys <==> keys@.len() > 50_000,
        // HX-17. Nothing is usable exactly where every key is for another room
        // or said to come from the account.
        answer is NothingUsable <==> keys@.len() <= 50_000 && forall|i: int|
            0 <= i < keys@.len() ==> !(#[trigger] keys@[i]).for_room || keys@[i].own_sender_key
                || keys@[i].own_signing_key,
        // HX-17. What is taken, and in which order.
        answer matches BundleAnswer::Take(places) ==> {
            &&& places@.len() > 0
            &&& forall|k: int|
                0 <= k < places@.len() ==> (#[trigger] places@[k]) < keys@.len()
                    && keys@[places@[k] as int].for_room && !keys@[places@[k] as int].own_sender_key
                    && !keys@[places@[k] as int].own_signing_key
            &&& forall|j: int, k: int|
                0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k])
                    && keys@[places@[j] as int].session != keys@[places@[k] as int].session
        },
        // HX-17. No session is left out, and its first usable key is the one.
        answer matches BundleAnswer::Take(places) ==> forall|i: int|
            0 <= i < keys@.len() && spec_usable(#[trigger] keys@[i]) ==> spec_taken_by(
                keys@,
                places@,
                i,
            ),
{
    let _ = keys;
    BundleAnswer::NothingUsable
}

/// HX-17 a second time. Whether some taken key is of the session of the key at
/// `i` and stands no later than it.
pub closed spec fn spec_taken_by(keys: Seq<BundledKey>, places: Seq<usize>, i: int) -> bool {
    exists|k: int|
        0 <= k < places.len() && (#[trigger] places[k]) <= i && keys[places[k] as int].session
            == keys[i].session
}

// ---------------------------------------------------------------------------
// A row.
// ---------------------------------------------------------------------------
/// Why matrix-sdk-ui gives a row a shield: its `TimelineEventShieldStateCode`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShieldCode {
    /// Nothing proves who sent the key.
    AuthenticityNotGuaranteed,
    /// The device that sent the message is not known.
    UnknownDevice,
    /// The sender did not sign that device.
    UnsignedDevice,
    /// The user has not verified the sender.
    UnverifiedIdentity,
    /// The sender was verified, and their identity changed.
    VerificationViolation,
    /// The message's sender is not who owns the device that made the key.
    MismatchedSender,
    /// The message was not encrypted.
    SentInClear,
}

/// The shield that matrix-sdk-ui gives a row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SdkShield {
    /// None.
    Nothing,
    /// A grey one.
    Grey(ShieldCode),
    /// A red one.
    Red(ShieldCode),
}

/// How a row's shield looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShieldLook {
    /// There is none.
    Nothing,
    /// Grey.
    Grey,
    /// Red.
    Red,
}

/// What a row says of the person who shared its key, whom it names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SharedWords {
    /// They shared the key, and kyubi cannot tell whether the sender wrote the
    /// message.
    CannotTell,
    /// They shared the key, and it says that the message is from the user.
    SaysFromYou,
}

/// What a row's shield shows and says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RowSays {
    /// How it looks.
    pub look: ShieldLook,
    /// The reason of matrix-sdk whose words are said, if any are.
    pub reason: Option<ShieldCode>,
    /// The words on who shared the key, if any are said. They come first of a
    /// grey shield's words, and after the reason of a red one.
    pub shared: Option<SharedWords>,
}

/// HX-18. What a row says.
pub closed spec fn spec_row_says(own: bool, shared: bool, shield: SdkShield) -> RowSays {
    let words = if !shared {
        None
    } else if own {
        Some(SharedWords::SaysFromYou)
    } else {
        Some(SharedWords::CannotTell)
    };
    match shield {
        SdkShield::Red(code) => RowSays {
            look: ShieldLook::Red,
            reason: Some(code),
            shared: words,
        },
        SdkShield::Grey(code) => RowSays {
            look: ShieldLook::Grey,
            reason: if shared && code is AuthenticityNotGuaranteed {
                None
            } else {
                Some(code)
            },
            shared: words,
        },
        SdkShield::Nothing => RowSays {
            look: if shared {
                ShieldLook::Grey
            } else {
                ShieldLook::Nothing
            },
            reason: None,
            shared: words,
        },
    }
}

/// Decides what a message's row says of its key. `own` is whether the message's
/// sender is the account's own user, `shared` whether it is known who shared the
/// key (matrix-sdk's `EncryptionInfo::forwarder`), and `shield` what matrix-sdk
/// gives the row.
///
/// - HX-18: with somebody known to have shared the key, the row says so and has
///   at least a grey shield. A red shield stays red and keeps its reason, and
///   without a known sharer the row is matrix-sdk's. The words on the sharer
///   take the place of a grey shield's general ones and of no other reason.
/// - HX-19: the function has no precondition and never panics.
pub fn row_says(own: bool, shared: bool, shield: SdkShield) -> (says: RowSays)
    ensures
        says == spec_row_says(own, shared, shield),
        // HX-18. The look: red exactly where it was, and none only where there
        // was none and nobody shared the key.
        says.look == ShieldLook::Red <==> shield is Red,
        says.look == ShieldLook::Nothing <==> shield is Nothing && !shared,
        // HX-18. Who shared it is said whenever it is known, and only then.
        says.shared == Some(SharedWords::SaysFromYou) <==> shared && own,
        says.shared == Some(SharedWords::CannotTell) <==> shared && !own,
        // HX-18. No reason is lost but the general one, and none is made up.
        shield matches SdkShield::Red(code) ==> says.reason == Some(code),
        shield matches SdkShield::Grey(code) ==> says.reason == Some(code) || (says.reason is None
            && shared && code == ShieldCode::AuthenticityNotGuaranteed),
        shared && shield == SdkShield::Grey(ShieldCode::AuthenticityNotGuaranteed)
            ==> says.reason is None,
        shield is Nothing ==> says.reason is None,
{
    let _ = (own, shared, shield);
    RowSays { look: ShieldLook::Nothing, reason: None, shared: None }
}

// ---------------------------------------------------------------------------
// The properties a second time: values, and runs.
// ---------------------------------------------------------------------------
/// The facts of a share that goes: somebody unverified in an encrypted room
/// with shared history, one key, and the user's yes.
spec fn spec_a_good_share() -> ShareFacts {
    ShareFacts {
        room: 7,
        person: 3,
        whose: PartyKind::Other,
        membership: Some(Membership::Joined),
        encrypted: Some(true),
        visibility: HistoryVisibility::Shared,
        their_membership: Some(Membership::Joined),
        signing: OwnSigning::DeviceSigned,
        identity: PersonIdentity::NotVerified,
        send_to: SendTo::CrossSigned,
        sessions: 1,
        more_in_backup: false,
        same_name: false,
        confirmed: true,
    }
}

/// HX-1, HX-2, HX-4 in values. A share that goes, and what one change of it
/// does.
proof fn lemma_hx1_shares_in_values()
    ensures
        ({
            let good = spec_a_good_share();
            let one = seq![TheirDevice { signed: true, blocked: false }];
            let go = ShareModel::Go(SharePermitModel { room: 7, person: 3 });
            let no = |why: ShareRefusal| ShareModel::Refused(why);
            &&& spec_share(good, one) == go
            &&& spec_share(ShareFacts { visibility: HistoryVisibility::WorldReadable, ..good }, one)
                == go
            &&& spec_share(ShareFacts { send_to: SendTo::All, ..good }, one) == go
            &&& spec_share(ShareFacts { more_in_backup: true, ..good }, one) == go
            &&& spec_share(ShareFacts { whose: PartyKind::OwnAccount, ..good }, one) == no(
                ShareRefusal::OwnAccount,
            )
            &&& spec_share(ShareFacts { whose: PartyKind::Unread, ..good }, one) == no(
                ShareRefusal::AccountsNotRead,
            )
            &&& spec_share(ShareFacts { encrypted: None, ..good }, one) == no(
                ShareRefusal::EncryptionUnknown,
            )
            &&& spec_share(ShareFacts { visibility: HistoryVisibility::Invited, ..good }, one)
                == no(ShareRefusal::HistoryClosed)
            &&& spec_share(ShareFacts { visibility: HistoryVisibility::Unknown, ..good }, one)
                == no(ShareRefusal::HistoryUnknown)
            &&& spec_share(ShareFacts { their_membership: Some(Membership::Invited), ..good }, one)
                == no(ShareRefusal::OnlyInvited)
            &&& spec_share(ShareFacts { their_membership: Some(Membership::Knocked), ..good }, one)
                == no(ShareRefusal::PersonNotHere)
            &&& spec_share(ShareFacts { signing: OwnSigning::DeviceNotSigned, ..good }, one) == no(
                ShareRefusal::ThisDeviceNotSigned,
            )
            &&& spec_share(ShareFacts { identity: PersonIdentity::Changed, ..good }, one) == no(
                ShareRefusal::IdentityChanged,
            )
            &&& spec_share(ShareFacts { send_to: SendTo::Verified, ..good }, one) == no(
                ShareRefusal::VerifiedPeopleOnly,
            )
            &&& spec_share(
                ShareFacts {
                    send_to: SendTo::Verified,
                    identity: PersonIdentity::Verified,
                    ..good
                },
                one,
            ) == go
            &&& spec_share(good, Seq::empty()) == no(ShareRefusal::NoSignedDevice)
            &&& spec_share(good, seq![TheirDevice { signed: true, blocked: true }]) == no(
                ShareRefusal::DevicesBlocked,
            )
            &&& spec_share(ShareFacts { sessions: 0, ..good }, one) == no(ShareRefusal::NoKeys)
            &&& spec_share(ShareFacts { sessions: 0, more_in_backup: true, ..good }, one) == no(
                ShareRefusal::BackupNotRead,
            )
            &&& spec_share(
                ShareFacts { sessions: 0, more_in_backup: true, confirmed: false, ..good },
                one,
            ) is Ask
        }),
{
}

/// HX-3 in values. Of four devices one is unsigned, one blocked, and one both,
/// which is told as unsigned, since unblocking it would not help.
proof fn lemma_hx3_mentions_in_values()
    ensures
        ({
            let four = seq![
                TheirDevice { signed: true, blocked: false },
                TheirDevice { signed: false, blocked: false },
                TheirDevice { signed: true, blocked: true },
                TheirDevice { signed: false, blocked: true },
            ];
            &&& spec_share(ShareFacts { confirmed: false, ..spec_a_good_share() }, four)
                == ShareModel::Ask(
                Mentions { not_signed: 2, blocked: 1, same_name: false, not_verified: true },
            )
            &&& spec_share(
                ShareFacts {
                    confirmed: false,
                    same_name: true,
                    identity: PersonIdentity::Verified,
                    ..spec_a_good_share()
                },
                four.take(1),
            ) == ShareModel::Ask(
                Mentions { not_signed: 0, blocked: 0, same_name: true, not_verified: false },
            )
        }),
{
}

/// HX-5. Where a share goes, some device gets the key; and a device that gets it
/// is one that the question does not count as left out.
pub proof fn lemma_hx5_a_share_reaches_a_device(facts: ShareFacts, devices: Seq<TheirDevice>)
    ensures
        spec_share(facts, devices) is Go ==> exists|i: int|
            0 <= i < devices.len() && spec_device_gets(
                facts.identity,
                facts.send_to,
                #[trigger] devices[i],
            ),
{
}

/// HX-7 in values. Room 7, person 3: a stranger's bundle is an offer; the
/// inviter's is the SDK's until the day is over, and another person's, or one
/// after a clock was set back, never is. For a room the account is not in, or
/// does not know, nothing is an offer.
proof fn lemma_hx7_arrivals_in_values()
    ensures
        ({
            let start = OffersModel { next: 5, offers: Seq::empty() };
            let plain = ArrivalFacts {
                membership: Some(Membership::Joined),
                own: false,
                ignored: false,
                invite: None,
            };
            let place = |membership: Option<Membership>| ArrivalFacts { membership, ..plain };
            let invited = |by: u64, ms_ago: Option<u64>|
                ArrivalFacts { invite: Some(InviteTaken { by, ms_ago }), ..plain };
            let taken = OffersModel {
                next: 6,
                offers: seq![Offer { key: 5, room: 7, sender: 3, phase: OfferPhase::Waiting }],
            };
            &&& spec_arrived(start, 7, 3, plain) == taken
            &&& spec_arrived(start, 7, 3, invited(3, Some(0))) == start
            &&& spec_arrived(start, 7, 3, invited(3, Some(86_399_999))) == start
            &&& spec_arrived(start, 7, 3, invited(3, Some(86_400_000))) == taken
            &&& spec_arrived(start, 7, 3, invited(3, None)) == taken
            &&& spec_arrived(start, 7, 3, invited(4, Some(0))) == taken
            &&& spec_arrived(start, 7, 3, place(None)) == start
            &&& spec_arrived(start, 7, 3, place(Some(Membership::Invited))) == start
            &&& spec_arrived(start, 7, 3, place(Some(Membership::Left))) == start
            &&& spec_arrived(start, 7, 3, place(Some(Membership::Knocked))) == start
            &&& spec_arrived(start, 7, 3, place(Some(Membership::Banned))) == start
            &&& spec_arrived(start, 7, 3, ArrivalFacts { own: true, ..plain }) == start
            &&& spec_arrived(start, 7, 3, ArrivalFacts { ignored: true, ..plain }) == start
        }),
{
}

/// HX-8 in values. Four people offer the history of room 7. A fifth is not
/// taken, and can still offer that of room 8; the second offers again, and
/// their new offer stands last under a new key.
proof fn lemma_hx8_four_for_a_room_in_values()
    ensures
        ({
            let offer = |key: u64, room: u64, sender: u64|
                Offer { key, room, sender, phase: OfferPhase::Waiting };
            let saved = |sender: u64| SavedOffer { room: 7, sender };
            let four = spec_restored(seq![saved(1), saved(2), saved(3), saved(4)], 0);
            &&& four == OffersModel {
                next: 4,
                offers: seq![offer(0, 7, 1), offer(1, 7, 2), offer(2, 7, 3), offer(3, 7, 4)],
            }
            &&& spec_taken(four, 7, 5) == four
            &&& spec_taken(four, 8, 5) == OffersModel {
                next: 5,
                offers: four.offers.push(offer(4, 8, 5)),
            }
            &&& spec_taken(four, 7, 2) == OffersModel {
                next: 5,
                offers: seq![offer(0, 7, 1), offer(2, 7, 3), offer(3, 7, 4), offer(4, 7, 2)],
            }
        }),
{
}

/// HX-8. An account with 32 offers takes no further one, whatever the room, but
/// still a newer one of somebody whose offer is there.
pub proof fn lemma_hx8_no_more_than_32(m: OffersModel, room: u64, sender: u64)
    requires
        spec_sound(m),
        m.offers.len() == 32,
        m.next < u64::MAX,
    ensures
        !spec_offers(m.offers, room, sender) ==> spec_taken(m, room, sender) == m,
        spec_offers(m.offers, room, sender) ==> spec_taken(m, room, sender).offers.len() == 32
            && spec_taken(m, room, sender).offers.last() == (Offer {
            key: m.next,
            room,
            sender,
            phase: OfferPhase::Waiting,
        }),
{
}

/// HX-9. Over any run a key names one offer: whatever has it at two moments is
/// of the same room and the same person.
pub proof fn lemma_hx9_a_key_names_one_offer(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    i: int,
    j: int,
    a: Offer,
    b: Offer,
)
    requires
        spec_sound(m),
        0 <= i <= j <= inputs.len(),
        spec_run(m, inputs.take(i)).offers.contains(a),
        spec_run(m, inputs.take(j)).offers.contains(b),
        a.key == b.key,
    ensures
        a.room == b.room,
        a.sender == b.sender,
{
}

/// HX-9. Over any run, an offer that is gone does not come back under its key.
pub proof fn lemma_hx9_what_is_gone_stays_gone(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    i: int,
    j: int,
    key: u64,
)
    requires
        spec_sound(m),
        0 <= i <= j <= inputs.len(),
        key < spec_run(m, inputs.take(i)).next,
        spec_offer(spec_run(m, inputs.take(i)).offers, key) is None,
    ensures
        spec_offer(spec_run(m, inputs.take(j)).offers, key) is None,
{
}

/// HX-10. Over any run, two fetches of one offer have an end between them that
/// can be tried again: approving twice fetches once.
pub proof fn lemma_hx10_one_fetch_for_an_approval(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    i: int,
    j: int,
)
    requires
        spec_sound(m),
        0 <= i < j < inputs.len(),
        spec_action_at(m, inputs, i) is Fetch,
        spec_action_at(m, inputs, j) is Fetch,
        spec_action_at(m, inputs, i)->Fetch_key == spec_action_at(m, inputs, j)->Fetch_key,
    ensures
        exists|k: int|
            i < k < j && #[trigger] inputs[k] == (OfferInput::Ended {
                key: spec_action_at(m, inputs, i)->Fetch_key,
                end: FetchEnd::FailedForNow,
            }),
{
}

/// HX-11. What is still said of an offer after a newer one took its place
/// changes nothing: neither the end of its fetch, nor an approval, nor a
/// not-now.
pub proof fn lemma_hx11_nothing_reaches_the_newer_offer(
    m: OffersModel,
    old_one: Offer,
    facts: ArrivalFacts,
    end: FetchEnd,
    now: OfferFacts,
)
    requires
        spec_sound(m),
        m.offers.contains(old_one),
    ensures
        ({
            let newer = spec_step(
                m,
                OfferInput::Arrived { room: old_one.room, sender: old_one.sender, facts },
            ).0;
            &&& spec_step(newer, OfferInput::Ended { key: old_one.key, end }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& spec_step(newer, OfferInput::Approved { key: old_one.key, now }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& spec_step(newer, OfferInput::NotNow { key: old_one.key }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& !spec_wanted(newer, old_one.key)
        }),
{
}

/// Whether an input takes the word back that lets the offer `offer` be
/// imported.
pub closed spec fn spec_takes_back(input: OfferInput, offer: Offer) -> bool {
    match input {
        OfferInput::Arrived { room, sender, .. } => room == offer.room && sender == offer.sender,
        OfferInput::Approved { .. } => false,
        OfferInput::NotNow { key } => key == offer.key,
        OfferInput::Ended { key, .. } => key == offer.key,
        OfferInput::InvitationAccepted { room, sender } => room == offer.room && sender
            == offer.sender,
        OfferInput::Left { room } => room == offer.room,
        OfferInput::Ignored { sender } => sender == offer.sender,
    }
}

/// HX-15. Over any run from offers of which none is being fetched, as after a
/// start: what may be imported was approved by the user, with facts that allow
/// it, and nothing since took that back.
pub proof fn lemma_hx15_only_what_was_approved(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    offer: Offer,
)
    requires
        spec_sound(m),
        forall|i: int|
            0 <= i < m.offers.len() ==> (#[trigger] m.offers[i]).phase != OfferPhase::Fetching,
        spec_run(m, inputs).offers.contains(offer),
        spec_wanted(spec_run(m, inputs), offer.key),
    ensures
        exists|i: int|
            {
                &&& 0 <= i < inputs.len()
                &&& (#[trigger] inputs[i]) matches OfferInput::Approved { key, now } && key
                    == offer.key && spec_judged(now) is Ok
                &&& spec_action_at(m, inputs, i) == (OfferAction::Fetch {
                    key: offer.key,
                    room: offer.room,
                    sender: offer.sender,
                })
                &&& forall|k: int|
                    i < k < inputs.len() ==> !spec_takes_back(#[trigger] inputs[k], offer)
            },
{
}

/// HX-12 in values. Person 3 offers the history of rooms 7 and 8, and person 4
/// that of room 7: what each of the three endings leaves.
proof fn lemma_hx12_endings_in_values()
    ensures
        ({
            let offer = |key: u64, room: u64, sender: u64|
                Offer { key, room, sender, phase: OfferPhase::Waiting };
            let three = OffersModel {
                next: 3,
                offers: seq![offer(0, 7, 3), offer(1, 8, 3), offer(2, 7, 4)],
            };
            let left = |input: OfferInput| spec_step(three, input).0.offers;
            &&& left(OfferInput::InvitationAccepted { room: 7, sender: 3 }) == seq![
                offer(1, 8, 3),
                offer(2, 7, 4),
            ]
            &&& left(OfferInput::Left { room: 7 }) == seq![offer(1, 8, 3)]
            &&& left(OfferInput::Ignored { sender: 3 }) == seq![offer(2, 7, 4)]
            &&& left(OfferInput::NotNow { key: 1 }) == seq![offer(0, 7, 3), offer(2, 7, 4)]
        }),
{
}

/// HX-13 in values. A list with person 3 twice for one room gives one offer, in
/// the later place; and the first key is the one that was asked for.
proof fn lemma_hx13_restored_in_values()
    ensures
        ({
            let saved = |room: u64, sender: u64| SavedOffer { room, sender };
            spec_restored(seq![saved(7, 3), saved(8, 4), saved(7, 3)], 10) == OffersModel {
                next: 13,
                offers: seq![
                    Offer { key: 11, room: 8, sender: 4, phase: OfferPhase::Waiting },
                    Offer { key: 12, room: 7, sender: 3, phase: OfferPhase::Waiting },
                ],
            }
        }),
{
}

/// HX-7, HX-20. A bundle for a room the account is not in takes no place of the
/// offers, and no bundle is an offer and a note at once.
pub proof fn lemma_hx20_an_offer_or_a_note(
    m: OffersModel,
    notes: Seq<Note>,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
)
    requires
        spec_sound(m),
        spec_ahead_sound(notes),
    ensures
        ({
            let offers = spec_arrived(m, room, sender, facts);
            let ahead = spec_ahead_arrived(notes, room, sender, facts);
            &&& facts.membership != Some(Membership::Joined) && !spec_offers(m.offers, room, sender)
                ==> offers == m
            &&& facts.membership != Some(Membership::Joined) && !facts.own && !facts.ignored
                ==> ahead.contains(Note { room, sender })
            &&& !(spec_offers(offers.offers, room, sender) && ahead.contains(Note { room, sender }))
        }),
{
}

/// HX-20, HX-22 in values. Persons 3 and 4 share the history of rooms 7 and 8
/// before the account joins them. A second bundle of person 3 for room 7 moves
/// their note to the end; the same in a room that is joined, of an ignored
/// person or of the account itself takes it away; and joining room 7 gives its
/// two senders, the oldest first.
proof fn lemma_hx20_notes_in_values()
    ensures
        ({
            let note = |room: u64, sender: u64| Note { room, sender };
            let three = seq![note(7, 3), note(8, 3), note(7, 4)];
            let invited = ArrivalFacts {
                membership: Some(Membership::Invited),
                own: false,
                ignored: false,
                invite: None,
            };
            let unknown = ArrivalFacts { membership: None, ..invited };
            let joined = ArrivalFacts { membership: Some(Membership::Joined), ..invited };
            &&& spec_ahead_arrived(Seq::empty(), 7, 3, unknown) == seq![note(7, 3)]
            &&& spec_ahead_arrived(three, 7, 3, invited) == seq![note(8, 3), note(7, 4), note(7, 3)]
            &&& spec_ahead_arrived(three, 8, 4, unknown) == three.push(note(8, 4))
            &&& spec_ahead_arrived(three, 7, 3, joined) == seq![note(8, 3), note(7, 4)]
            &&& spec_ahead_arrived(three, 7, 3, ArrivalFacts { ignored: true, ..invited }) == seq![
                note(8, 3),
                note(7, 4),
            ]
            &&& spec_ahead_arrived(three, 8, 4, ArrivalFacts { own: true, ..invited }) == three
            &&& spec_senders(three, 7) == seq![3u64, 4]
            &&& spec_senders(three, 9) == Seq::<u64>::empty()
            &&& spec_not_of_room(three, 7) == seq![note(8, 3)]
            &&& spec_not_of_sender(three, 3) == seq![note(7, 4)]
        }),
{
}

/// HX-21. Nobody can push out the notes of a person who has no more than they
/// have: where an arrival takes another person's note away, that person had more
/// notes than the sender.
pub proof fn lemma_hx21_only_who_has_more_loses(
    notes: Seq<Note>,
    room: u64,
    sender: u64,
    facts: ArrivalFacts,
    lost: Note,
)
    requires
        spec_ahead_sound(notes),
        notes.contains(lost),
        lost.sender != sender,
        !spec_ahead_arrived(notes, room, sender, facts).contains(lost),
    ensures
        notes.len() == 512,
        spec_notes_of(notes, lost.sender) > spec_notes_of(notes, sender),
{
}

/// HX-21. Below both limits nothing goes, whoever sent the others: a person's
/// first 128 bundles for rooms not joined are all noted while there is a place.
pub proof fn lemma_hx21_what_fits_is_noted(notes: Seq<Note>, room: u64, sender: u64)
    requires
        spec_ahead_sound(notes),
        !notes.contains(Note { room, sender }),
        notes.len() <= 511,
        spec_notes_of(notes, sender) <= 127,
    ensures
        spec_noted(notes, room, sender) == notes.push(Note { room, sender }),
{
}

/// HX-21. A person who has 128 notes loses the first of them for a further one,
/// also where all 512 are there, and nobody else loses one.
pub proof fn lemma_hx21_the_own_oldest_goes(notes: Seq<Note>, room: u64, sender: u64, first: int)
    requires
        spec_ahead_sound(notes),
        !notes.contains(Note { room, sender }),
        spec_notes_of(notes, sender) == 128,
        0 <= first < notes.len(),
        notes[first].sender == sender,
        forall|i: int| 0 <= i < first ==> (#[trigger] notes[i]).sender != sender,
    ensures
        spec_noted(notes, room, sender) == notes.remove(first).push(Note { room, sender }),
{
}

/// HX-23 in values. A list with person 3 twice for one room gives one note, in
/// the later place.
proof fn lemma_hx23_restored_in_values()
    ensures
        ({
            let note = |room: u64, sender: u64| Note { room, sender };
            spec_ahead_restored(seq![note(7, 3), note(8, 4), note(7, 3)]) == seq![
                note(8, 4),
                note(7, 3),
            ]
        }),
{
}

/// HX-17 in values. Six keys: one for another room, one said to be from the
/// account by its signing key alone, one of the same session that is not, its
/// repeat, one of another session, and one said to be from the account by its
/// sender key alone.
proof fn lemma_hx17_keys_in_values()
    ensures
        ({
            let key = |for_room: bool, sender: bool, signing: bool, session: u64|
                BundledKey { for_room, own_sender_key: sender, own_signing_key: signing, session };
            &&& spec_bundle(
                seq![
                    key(false, false, false, 1),
                    key(true, false, true, 2),
                    key(true, false, false, 2),
                    key(true, false, false, 2),
                    key(true, false, false, 1),
                    key(true, true, false, 3),
                ],
            ) == BundleModel::Take(seq![2int, 4])
            &&& spec_bundle(seq![key(false, false, false, 1), key(true, true, true, 2)])
                == BundleModel::NothingUsable
            &&& spec_bundle(Seq::empty()) == BundleModel::NothingUsable
        }),
{
}

/// HX-16. The limit on the keys, at its edge.
pub proof fn lemma_hx16_the_edge(keys: Seq<BundledKey>)
    ensures
        keys.len() == 50_000 ==> spec_bundle(keys) != BundleModel::TooManyKeys,
        keys.len() == 50_001 ==> spec_bundle(keys) == BundleModel::TooManyKeys,
{
}

/// HX-18 in values. D1102's cases: a message read with a shared key, the user's
/// own, one with a red shield, and one whose key nobody shared.
proof fn lemma_hx18_rows_in_values()
    ensures
        spec_row_says(false, true, SdkShield::Grey(ShieldCode::AuthenticityNotGuaranteed)) == (
        RowSays { look: ShieldLook::Grey, reason: None, shared: Some(SharedWords::CannotTell) }),
        spec_row_says(true, true, SdkShield::Nothing) == (RowSays {
            look: ShieldLook::Grey,
            reason: None,
            shared: Some(SharedWords::SaysFromYou),
        }),
        spec_row_says(false, true, SdkShield::Red(ShieldCode::MismatchedSender)) == (RowSays {
            look: ShieldLook::Red,
            reason: Some(ShieldCode::MismatchedSender),
            shared: Some(SharedWords::CannotTell),
        }),
        spec_row_says(true, false, SdkShield::Grey(ShieldCode::AuthenticityNotGuaranteed)) == (
        RowSays {
            look: ShieldLook::Grey,
            reason: Some(ShieldCode::AuthenticityNotGuaranteed),
            shared: None,
        }),
        spec_row_says(false, false, SdkShield::Nothing) == (RowSays {
            look: ShieldLook::Nothing,
            reason: None,
            shared: None,
        }),
{
}

} // verus!
