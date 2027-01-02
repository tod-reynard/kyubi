// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Sharing a room's older messages with somebody who is already in it, and
//! taking them from somebody who offers (D1100 to D1103).
//!
//! Component 186 of [verification.md](../../../docs/verification.md),
//! properties HX-1 to HX-20.
//!
//! - [`share_history`]: whether the account may give a person the keys of a
//!   room, what the user is asked first, and the [`SharePermit`] to do it;
//! - [`SharePermit::device_gets`] and [`session_goes`]: which of the person's
//!   devices gets the file's key, and which sessions the file holds;
//! - [`Offers`]: the bundles that people sent the account, as a sans-IO step over
//!   what happens to them, with what a room shows of them ([`Offers::shown`])
//!   and what may be imported ([`Offers::wanted`]);
//! - [`offer_judged`]: whether an offer may be shown and approved, and how the
//!   user knows the person;
//! - [`download_goes_on`] and [`bundle_keys`]: how much of a bundle is read,
//!   and which of its keys are imported;
//! - [`row_says`]: what a message read with a shared key says.
//!
//! Rooms, people and bundles are the shell's interned keys, never Matrix
//! identifiers. What the shell does with an [`OfferAction`] is described in the
//! component's section.
use crate::key_verification::PartyKind;
use crate::person::SendTo;
use crate::room_list::Membership;
use std::collections::BTreeSet;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::std_specs::btree::btree_set_wf;

verus! {

/// HX-8. How many offers an account remembers at most.
pub const MOST_OFFERS: usize = 512;

/// HX-8. How many of them may be one person's at most.
pub const MOST_SENDER_OFFERS: usize = 128;

/// HX-20. How many offers a room shows at a time, unless more are being fetched.
pub const MOST_SHOWN: usize = 4;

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
    /// It is another one than kyubi first saw of the person, whom the user never
    /// verified, and that is not settled: matrix-sdk's
    /// `identity_needs_user_approval`.
    Replaced,
    /// There is one, and the user has not compared keys with the person.
    NotVerified,
    /// There is one, and the user has compared keys with the person.
    Verified,
}

/// How the user knows a person whose identity can be relied on at all. The later
/// in the list, the better.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KnownAs {
    /// The user has not compared keys with them, and their identity is another
    /// one than kyubi first saw.
    Replaced,
    /// The user has not compared keys with them.
    NotVerified,
    /// The user has compared keys with them.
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
    /// (`security.encryption.send_to`).
    pub send_to: SendTo,
    /// How many sessions the account holds that go along ([`session_goes`]).
    pub sessions: u64,
    /// Whether the account's key backup may hold more keys of the room, which
    /// were not downloaded yet.
    pub more_in_backup: bool,
    /// Whether another member of the room has the person's display name, `None`
    /// where the member list was not read whole, so that nobody can say.
    pub same_name: Option<bool>,
    /// What the user said to the question.
    pub yes: ShareYes,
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
    /// The person is invited and has not joined. The user is told so, and kyubi
    /// does not invite them again by itself.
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

/// What the question says of the person's name among the room's members.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SameName {
    /// Nothing: no other member has it.
    Nobody,
    /// Another member may have it, since the member list was not read whole.
    NotRead,
    /// Another member has the same one.
    Somebody,
}

/// What the question says, besides how far back: whom and which room it is about,
/// and what is unusual. The shell keeps it with the question on screen and gives
/// it back as it is ([`ShareYes::Answered`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mentions {
    /// The room the question is about.
    pub room: u64,
    /// The person it is about.
    pub person: u64,
    /// How many of the person's devices get nothing because the person's
    /// identity did not sign them.
    pub not_signed: usize,
    /// How many of the others get nothing because the user blocked them.
    pub blocked: usize,
    /// Whether another member of the room has the same display name.
    pub same_name: SameName,
    /// The user has not compared keys with the person.
    pub not_verified: bool,
    /// The person's identity is another one than kyubi first saw. `not_verified`
    /// holds as well then.
    pub replaced: bool,
}

/// What the user said to the question.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShareYes {
    /// Nothing yet.
    NotAsked,
    /// Yes, to a question that said this, about this person and this room. It
    /// counts for no other.
    Answered(Mentions),
    /// They asked for no question (`--yes`).
    Skipped,
}

/// What a [`SharePermit`] names.
pub ghost struct SharePermitModel {
    /// The room whose keys may go.
    pub room: u64,
    /// The person they may go to.
    pub person: u64,
    /// How the user knew the person when they said yes.
    pub known_as: KnownAs,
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

/// How the user knows a person by their identity, where it can be relied on.
pub closed spec fn spec_known_as(identity: PersonIdentity) -> Option<KnownAs> {
    match identity {
        PersonIdentity::Missing | PersonIdentity::Changed => None,
        PersonIdentity::Replaced => Some(KnownAs::Replaced),
        PersonIdentity::NotVerified => Some(KnownAs::NotVerified),
        PersonIdentity::Verified => Some(KnownAs::Verified),
    }
}

/// HX-5, HX-10. How well the user knows a person, as a number.
pub closed spec fn spec_sureness(known_as: KnownAs) -> int {
    match known_as {
        KnownAs::Replaced => 1,
        KnownAs::NotVerified => 2,
        KnownAs::Verified => 3,
    }
}

/// HX-5. Whether a device gets the key of the file: the person's own identity
/// signed it, the user did not block it, and that identity is one the account
/// gives keys to, and no worse known than when the user said yes.
pub closed spec fn spec_device_gets(
    yes_to: KnownAs,
    identity: PersonIdentity,
    send_to: SendTo,
    device: TheirDevice,
) -> bool {
    &&& device.signed
    &&& !device.blocked
    &&& spec_known_as(identity) matches Some(known_as) && spec_sureness(known_as) >= spec_sureness(
        yes_to,
    ) && (send_to is Verified ==> known_as is Verified)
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
    } else if facts.send_to is Verified && !(facts.identity is Verified) {
        Some(ShareRefusal::VerifiedPeopleOnly)
    } else if spec_not_signed(devices) == devices.len() {
        Some(ShareRefusal::NoSignedDevice)
    } else if spec_not_signed(devices) + spec_blocked(devices) == devices.len() {
        Some(ShareRefusal::DevicesBlocked)
    } else if facts.sessions == 0 && !facts.more_in_backup {
        Some(ShareRefusal::NoKeys)
    } else if facts.sessions == 0 && !(facts.yes is NotAsked) {
        Some(ShareRefusal::BackupNotRead)
    } else {
        None
    }
}

/// HX-3. What the question says of the name. A member list that was not read
/// whole is not one without another of the name.
pub closed spec fn spec_same_name(another: Option<bool>) -> SameName {
    match another {
        Some(false) => SameName::Nobody,
        None => SameName::NotRead,
        Some(true) => SameName::Somebody,
    }
}

/// HX-3. What the question says.
pub closed spec fn spec_mentions(facts: ShareFacts, devices: Seq<TheirDevice>) -> Mentions {
    Mentions {
        room: facts.room,
        person: facts.person,
        not_signed: spec_not_signed(devices) as usize,
        blocked: spec_blocked(devices) as usize,
        same_name: spec_same_name(facts.same_name),
        not_verified: !(facts.identity is Verified),
        replaced: facts.identity is Replaced,
    }
}

/// HX-2. Whether a question that said `said` of the name said all that there is to
/// say `now`. That another member has it says more than that one may.
pub closed spec fn spec_name_said(said: SameName, now: SameName) -> bool {
    match now {
        SameName::Nobody => true,
        SameName::NotRead => !(said is Nobody),
        SameName::Somebody => said is Somebody,
    }
}

/// HX-2. Whether what the user said covers a question that would say `now`: they
/// answered one about the same person and room that said all of it, or skipped it
/// where it says neither that the name is, or may be, another member's too nor
/// that the identity is another one.
pub closed spec fn spec_covers(yes: ShareYes, now: Mentions) -> bool {
    match yes {
        ShareYes::NotAsked => false,
        ShareYes::Answered(said) => {
            &&& now.room == said.room
            &&& now.person == said.person
            &&& now.not_signed <= said.not_signed
            &&& now.blocked <= said.blocked
            &&& spec_name_said(said.same_name, now.same_name)
            &&& now.not_verified ==> said.not_verified
            &&& now.replaced ==> said.replaced
        },
        ShareYes::Skipped => now.same_name is Nobody && !now.replaced,
    }
}

/// HX-1 to HX-4. What a wish to share leads to: a refusal, else the question
/// while the user's yes does not cover it, else the permit for this room and
/// person.
pub closed spec fn spec_share(facts: ShareFacts, devices: Seq<TheirDevice>) -> ShareModel {
    match spec_refusal(facts, devices) {
        Some(why) => ShareModel::Refused(why),
        None => match spec_known_as(facts.identity) {
            Some(known_as) if spec_covers(
                facts.yes,
                spec_mentions(facts, devices),
            ) => ShareModel::Go(
                SharePermitModel { room: facts.room, person: facts.person, known_as },
            ),
            _ => ShareModel::Ask(spec_mentions(facts, devices)),
        },
    }
}

/// HX-2, HX-3 a second time. How many devices the person did not sign, counted
/// by listing them.
pub closed spec fn spec_list_not_signed(devices: Seq<TheirDevice>) -> nat {
    devices.filter(|device: TheirDevice| !device.signed).len()
}

/// HX-2, HX-3 a second time. How many of the devices the person signed are
/// blocked, counted by listing them.
pub closed spec fn spec_list_blocked(devices: Seq<TheirDevice>) -> nat {
    devices.filter(|device: TheirDevice| device.signed && device.blocked).len()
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
        ShareRefusal::BackupNotRead => facts.sessions == 0 && facts.more_in_backup && facts.yes
            != ShareYes::NotAsked,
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
    /// How the user knew the person when they said yes.
    known_as: KnownAs,
    /// The facts the permit was issued under. Ghost state, erased from the
    /// built code; the underscore tells rustc that the field is unread there on
    /// purpose.
    _issued: Ghost<(ShareFacts, Seq<TheirDevice>)>,
}

impl View for SharePermit {
    type V = SharePermitModel;

    closed spec fn view(&self) -> SharePermitModel {
        SharePermitModel { room: self.room, person: self.person, known_as: self.known_as }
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
    /// file's key to devices of this person, by [`SharePermit::device_gets`].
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

    /// Decides whether one of the person's devices gets the key of the file. The
    /// shell asks it for each device once the homeserver was asked for them anew,
    /// with the identity as it is then.
    ///
    /// - HX-5: exactly a device that the person's identity signed and the user did
    ///   not block, of a person whose identity is there and has not changed since
    ///   the user verified it; under `verified-devices` only of a person the user
    ///   verified; and never of one whom the user knows less well now than when
    ///   they said yes. A device that is only marked as verified by hand gets
    ///   nothing, whatever the setting.
    /// - HX-19: the function has no precondition and never panics.
    pub fn device_gets(
        &self,
        identity: PersonIdentity,
        send_to: SendTo,
        device: TheirDevice,
    ) -> (gets: bool)
        ensures
            gets == spec_device_gets(self@.known_as, identity, send_to, device),
            // HX-5.
            !device.signed || device.blocked ==> !gets,
            identity == PersonIdentity::Missing || identity == PersonIdentity::Changed ==> !gets,
            device.signed && !device.blocked && identity == PersonIdentity::Verified ==> gets,
            device.signed && !device.blocked && identity == PersonIdentity::NotVerified ==> (gets
                <==> (send_to == SendTo::All || send_to == SendTo::CrossSigned) && self@.known_as
                != KnownAs::Verified),
            device.signed && !device.blocked && identity == PersonIdentity::Replaced ==> (gets
                <==> (send_to == SendTo::All || send_to == SendTo::CrossSigned) && self@.known_as
                == KnownAs::Replaced),
    {
        if !device.signed || device.blocked {
            return false;
        }
        let verified_only = matches!(send_to, SendTo::Verified);
        match known_as(identity) {
            None => false,
            Some(now) => sureness(now) >= sureness(self.known_as) && (!verified_only
                || matches!(now, KnownAs::Verified)),
        }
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
/// for it: it remembers nothing, and the shell gives back what the question said
/// ([`ShareYes::Answered`]).
///
/// - HX-1: refused exactly when a [`ShareRefusal`] holds, and the first of the
///   list that does is told.
/// - HX-2: what is not refused is asked about until the user has said yes to a
///   question about this person and this room that said all it has to say now.
///   `--yes` skips the question, but not where another member has the same name or
///   may have it, or the person's identity is another one than kyubi first saw.
/// - HX-3: the question says whom and which room it is about, how many devices get
///   nothing and why, whether another member has the same name or that this is
///   not known, whether the person is not verified, and whether their identity is
///   another one.
/// - HX-4: the permit is for this room and this person, as the user knew them.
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
        // HX-2. All that has to hold before a key goes, in one place.
        answer is Go <==> {
            &&& facts.whose == PartyKind::Other
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& facts.encrypted == Some(true)
            &&& facts.visibility == HistoryVisibility::Shared || facts.visibility
                == HistoryVisibility::WorldReadable
            &&& facts.signing == OwnSigning::DeviceSigned
            &&& facts.identity == PersonIdentity::Verified || ((facts.identity
                == PersonIdentity::NotVerified || facts.identity == PersonIdentity::Replaced)
                && facts.send_to != SendTo::Verified)
            &&& exists|i: int|
                0 <= i < devices@.len() && (#[trigger] devices@[i]).signed && !devices@[i].blocked
            &&& facts.sessions
                > 0
            // What the user said covers what there is to say.
            &&& match facts.yes {
                ShareYes::NotAsked => false,
                ShareYes::Skipped => facts.same_name == Some(false) && facts.identity
                    != PersonIdentity::Replaced,
                ShareYes::Answered(said) => {
                    &&& said.room == facts.room
                    &&& said.person == facts.person
                    &&& facts.same_name == Some(true) ==> said.same_name == SameName::Somebody
                    &&& facts.same_name == None::<bool> ==> said.same_name == SameName::Somebody
                        || said.same_name == SameName::NotRead
                    &&& facts.identity == PersonIdentity::NotVerified ==> said.not_verified
                    &&& facts.identity == PersonIdentity::Replaced ==> said.not_verified
                        && said.replaced
                    &&& spec_list_not_signed(devices@) <= said.not_signed
                    &&& spec_list_blocked(devices@) <= said.blocked
                },
            }
        },
        // HX-3.
        answer matches ShareAnswer::Ask(mentions) ==> {
            &&& mentions.room == facts.room
            &&& mentions.person == facts.person
            &&& mentions.same_name == SameName::Somebody <==> facts.same_name == Some(true)
            &&& mentions.same_name == SameName::Nobody <==> facts.same_name == Some(false)
            &&& mentions.not_verified <==> facts.identity == PersonIdentity::NotVerified
                || facts.identity == PersonIdentity::Replaced
            &&& mentions.replaced <==> facts.identity == PersonIdentity::Replaced
            &&& mentions.not_signed == spec_list_not_signed(devices@)
            &&& mentions.blocked == spec_list_blocked(devices@)
            &&& mentions.not_signed + mentions.blocked < devices@.len()
        },
        // HX-4.
        answer matches ShareAnswer::Go(permit) ==> {
            &&& permit@.room == facts.room
            &&& permit@.person == facts.person
            &&& match permit@.known_as {
                KnownAs::Replaced => facts.identity == PersonIdentity::Replaced,
                KnownAs::NotVerified => facts.identity == PersonIdentity::NotVerified,
                KnownAs::Verified => facts.identity == PersonIdentity::Verified,
            }
            &&& permit.issued_under() == (facts, devices@)
        },
{
    let (not_signed, blocked) = left_out(devices);
    proof {
        lemma_counts(devices@);
    }
    if let Some(why) = refusal(facts, devices, not_signed, blocked) {
        return ShareAnswer::Refused(why);
    }
    let now = Mentions {
        room: facts.room,
        person: facts.person,
        not_signed,
        blocked,
        same_name: same_name(facts.same_name),
        not_verified: !matches!(facts.identity, PersonIdentity::Verified),
        replaced: matches!(facts.identity, PersonIdentity::Replaced),
    };
    proof {
        assert(devices@.len() == devices.len());
        lemma_share_goes(facts, devices@);
    }
    let covered = covers(facts.yes, now);
    match known_as(facts.identity) {
        Some(known_as) if covered => ShareAnswer::Go(
            SharePermit {
                room: facts.room,
                person: facts.person,
                known_as,
                _issued: Ghost((facts, devices@)),
            },
        ),
        _ => ShareAnswer::Ask(now),
    }
}

/// HX-1. What holds where nothing stands against a share.
proof fn lemma_nothing_stands(facts: ShareFacts, devices: Seq<TheirDevice>)
    ensures
        spec_refusal(facts, devices) is None <==> {
            &&& facts.whose is Other
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& facts.encrypted == Some(true)
            &&& facts.visibility is Shared || facts.visibility is WorldReadable
            &&& facts.signing is DeviceSigned
            &&& !(facts.identity is Missing) && !(facts.identity is Changed)
            &&& facts.identity is Verified || !(facts.send_to is Verified)
            &&& exists|i: int|
                0 <= i < devices.len() && (#[trigger] devices[i]).signed && !devices[i].blocked
            &&& facts.sessions > 0 || (facts.more_in_backup && facts.yes is NotAsked)
        },
{
    lemma_counts(devices);
    if spec_refusal(facts, devices) is None {
        assert(facts.encrypted == Some(true));
    }
}

/// HX-1, HX-2. All that has to hold before a key goes.
proof fn lemma_share_goes(facts: ShareFacts, devices: Seq<TheirDevice>)
    requires
        devices.len() <= usize::MAX,
    ensures
        spec_share(facts, devices) is Go <==> {
            &&& facts.whose == PartyKind::Other
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& facts.encrypted == Some(true)
            &&& facts.visibility == HistoryVisibility::Shared || facts.visibility
                == HistoryVisibility::WorldReadable
            &&& facts.signing == OwnSigning::DeviceSigned
            &&& facts.identity == PersonIdentity::Verified || ((facts.identity
                == PersonIdentity::NotVerified || facts.identity == PersonIdentity::Replaced)
                && facts.send_to != SendTo::Verified)
            &&& exists|i: int|
                0 <= i < devices.len() && (#[trigger] devices[i]).signed && !devices[i].blocked
            &&& facts.sessions > 0
            &&& match facts.yes {
                ShareYes::NotAsked => false,
                ShareYes::Skipped => facts.same_name == Some(false) && facts.identity
                    != PersonIdentity::Replaced,
                ShareYes::Answered(said) => {
                    &&& said.room == facts.room
                    &&& said.person == facts.person
                    &&& facts.same_name == Some(true) ==> said.same_name == SameName::Somebody
                    &&& facts.same_name == None::<bool> ==> said.same_name == SameName::Somebody
                        || said.same_name == SameName::NotRead
                    &&& facts.identity == PersonIdentity::NotVerified ==> said.not_verified
                    &&& facts.identity == PersonIdentity::Replaced ==> said.not_verified
                        && said.replaced
                    &&& spec_list_not_signed(devices) <= said.not_signed
                    &&& spec_list_blocked(devices) <= said.blocked
                },
            }
        },
{
    hide(spec_list_not_signed);
    hide(spec_refusal);
    hide(spec_list_blocked);
    lemma_counts(devices);
    let now = spec_mentions(facts, devices);
    assert(now.not_signed == spec_list_not_signed(devices));
    assert(now.blocked == spec_list_blocked(devices));
    lemma_nothing_stands(facts, devices);
    if !(facts.identity is Missing || facts.identity is Changed) {
        assert(spec_share(facts, devices) is Go <==> spec_refusal(facts, devices) is None
            && spec_covers(facts.yes, now));
    }
}

/// How the user knows a person by their identity ([`spec_known_as`]).
fn known_as(identity: PersonIdentity) -> (known_as: Option<KnownAs>)
    ensures
        known_as == spec_known_as(identity),
{
    match identity {
        PersonIdentity::Missing | PersonIdentity::Changed => None,
        PersonIdentity::Replaced => Some(KnownAs::Replaced),
        PersonIdentity::NotVerified => Some(KnownAs::NotVerified),
        PersonIdentity::Verified => Some(KnownAs::Verified),
    }
}

/// How well the user knows a person ([`spec_sureness`]).
fn sureness(known_as: KnownAs) -> (sureness: u8)
    ensures
        sureness == spec_sureness(known_as),
{
    match known_as {
        KnownAs::Replaced => 1,
        KnownAs::NotVerified => 2,
        KnownAs::Verified => 3,
    }
}

/// How many devices get nothing because the person did not sign them, and how
/// many of the others because the user blocked them.
fn left_out(devices: &[TheirDevice]) -> (counts: (usize, usize))
    ensures
        counts.0 == spec_not_signed(devices@),
        counts.1 == spec_blocked(devices@),
        counts.0 + counts.1 <= devices@.len(),
{
    let mut not_signed: usize = 0;
    let mut blocked: usize = 0;
    let mut i: usize = 0;
    while i < devices.len()
        invariant
            i <= devices.len(),
            not_signed == spec_not_signed(devices@.take(i as int)),
            blocked == spec_blocked(devices@.take(i as int)),
            not_signed + blocked <= i,
        decreases devices.len() - i,
    {
        assert(devices@.take(i + 1).drop_last() =~= devices@.take(i as int));
        if !devices[i].signed {
            not_signed += 1;
        } else if devices[i].blocked {
            blocked += 1;
        }
        i += 1;
    }
    assert(devices@.take(i as int) =~= devices@);
    (not_signed, blocked)
}

/// Why nothing is shared ([`spec_refusal`]), given the counts of
/// [`left_out`].
fn refusal(facts: ShareFacts, devices: &[TheirDevice], not_signed: usize, blocked: usize) -> (why:
    Option<ShareRefusal>)
    requires
        not_signed == spec_not_signed(devices@),
        blocked == spec_blocked(devices@),
        not_signed + blocked <= devices@.len(),
    ensures
        why == spec_refusal(facts, devices@),
{
    let answered = !matches!(facts.yes, ShareYes::NotAsked);
    match facts.whose {
        PartyKind::SameUser => return Some(ShareRefusal::Yourself),
        PartyKind::Unread => return Some(ShareRefusal::AccountsNotRead),
        PartyKind::OwnAccount => return Some(ShareRefusal::OwnAccount),
        PartyKind::Other => {},
    }
    if !matches!(facts.membership, Some(Membership::Joined)) {
        return Some(ShareRefusal::NotJoined);
    }
    match facts.encrypted {
        None => return Some(ShareRefusal::EncryptionUnknown),
        Some(false) => return Some(ShareRefusal::NotEncrypted),
        Some(true) => {},
    }
    match facts.visibility {
        HistoryVisibility::Unknown => return Some(ShareRefusal::HistoryUnknown),
        HistoryVisibility::Invited | HistoryVisibility::Joined => {
            return Some(ShareRefusal::HistoryClosed);
        },
        HistoryVisibility::WorldReadable | HistoryVisibility::Shared => {},
    }
    match facts.their_membership {
        Some(Membership::Joined) => {},
        Some(Membership::Invited) => return Some(ShareRefusal::OnlyInvited),
        None | Some(Membership::Left | Membership::Knocked | Membership::Banned) => {
            return Some(ShareRefusal::PersonNotHere);
        },
    }
    match facts.signing {
        OwnSigning::NoIdentity => return Some(ShareRefusal::NoOwnIdentity),
        OwnSigning::DeviceNotSigned => return Some(ShareRefusal::ThisDeviceNotSigned),
        OwnSigning::DeviceSigned => {},
    }
    match facts.identity {
        PersonIdentity::Missing => return Some(ShareRefusal::NoIdentity),
        PersonIdentity::Changed => return Some(ShareRefusal::IdentityChanged),
        PersonIdentity::Replaced | PersonIdentity::NotVerified => {
            if matches!(facts.send_to, SendTo::Verified) {
                return Some(ShareRefusal::VerifiedPeopleOnly);
            }
        },
        PersonIdentity::Verified => {},
    }
    if not_signed == devices.len() {
        Some(ShareRefusal::NoSignedDevice)
    } else if not_signed + blocked == devices.len() {
        Some(ShareRefusal::DevicesBlocked)
    } else if facts.sessions == 0 && !facts.more_in_backup {
        Some(ShareRefusal::NoKeys)
    } else if facts.sessions == 0 && answered {
        Some(ShareRefusal::BackupNotRead)
    } else {
        None
    }
}

/// Whether what the user said covers a question that would say `now`
/// ([`spec_covers`]).
fn covers(yes: ShareYes, now: Mentions) -> (covers: bool)
    ensures
        covers == spec_covers(yes, now),
{
    match yes {
        ShareYes::NotAsked => false,
        ShareYes::Answered(said) => {
            let name_said = match now.same_name {
                SameName::Nobody => true,
                SameName::NotRead => !matches!(said.same_name, SameName::Nobody),
                SameName::Somebody => matches!(said.same_name, SameName::Somebody),
            };
            now.room == said.room && now.person == said.person && now.not_signed <= said.not_signed
                && now.blocked <= said.blocked && name_said && (!now.not_verified
                || said.not_verified) && (!now.replaced || said.replaced)
        },
        ShareYes::Skipped => matches!(now.same_name, SameName::Nobody) && !now.replaced,
    }
}

/// What the question says of the name ([`spec_same_name`]).
fn same_name(another: Option<bool>) -> (same_name: SameName)
    ensures
        same_name == spec_same_name(another),
{
    match another {
        Some(false) => SameName::Nobody,
        None => SameName::NotRead,
        Some(true) => SameName::Somebody,
    }
}

/// HX-1, HX-3. What the two counts of devices say, the one way and the other.
proof fn lemma_counts(devices: Seq<TheirDevice>)
    ensures
        spec_not_signed(devices) == spec_list_not_signed(devices),
        spec_blocked(devices) == spec_list_blocked(devices),
        spec_not_signed(devices) + spec_blocked(devices) <= devices.len(),
        spec_not_signed(devices) == devices.len() <==> forall|i: int|
            0 <= i < devices.len() ==> !(#[trigger] devices[i]).signed,
        spec_not_signed(devices) + spec_blocked(devices) == devices.len() <==> forall|i: int|
            0 <= i < devices.len() ==> (#[trigger] devices[i]).signed ==> devices[i].blocked,
    decreases devices.len(),
{
    reveal(Seq::filter);
    if devices.len() > 0 {
        let before = devices.drop_last();
        lemma_counts(before);
        assert forall|i: int| 0 <= i < before.len() implies before[i] == #[trigger] devices[i] by {}
    }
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
    session.room == room && session.shareable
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

/// What decides whether an offer may be shown and approved. The shell reads all
/// of it anew each time it asks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OfferFacts {
    /// Who the sender is to the account: itself, another account kyubi holds, or
    /// anyone else (KV-13).
    pub whose: PartyKind,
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

/// Why an offer is not shown and not approved. Where several hold, the first of
/// this list is told.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferRefusal {
    /// The sender is the account itself or another account kyubi holds (D46).
    OwnAccount,
    /// The list of the accounts kyubi holds could not be read, so the sender may
    /// be one of them.
    AccountsNotRead,
    /// The account is not in the room, or not yet.
    NotJoined,
    /// The sender is not in the room, or not known to be.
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

/// What is known when the details of a bundle arrive. The rooms' memberships
/// are not asked for: a bundle may come before them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ArrivalFacts {
    /// Who the sender is to the account (KV-13).
    pub whose: PartyKind,
    /// The account ignores the sender.
    pub ignored: bool,
    /// The account has reason to hear from the sender. Where there are too many
    /// offers, those of whoever it has none to hear from go before the others that
    /// still wait (HX-8).
    pub known: bool,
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
    /// The user did not want it, or its fetch is over for good. It is not shown
    /// again, and is remembered so that the same bundle is not offered anew.
    Dismissed,
}

/// One bundle that the account remembers: what a person offers for a room. The
/// bundle's details stay in matrix-sdk's store.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// Its key, which no other offer of the same [`Offers`] ever has.
    pub key: u64,
    /// The room the older messages are of.
    pub room: u64,
    /// Who offers them.
    pub sender: u64,
    /// The bundle: the shell's interned key of a digest of its details.
    pub bundle: u64,
    /// The account had reason to hear from the sender when the bundle came, or
    /// came again.
    pub known: bool,
    /// Where it stands.
    pub phase: OfferPhase,
    /// The user's last answer to what this person offers for this room was not
    /// now. A newer bundle of theirs takes this over, and the room shows it after
    /// the others; an approval that fetches ends it.
    pub declined: bool,
}

/// What is written down of an offer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SavedOffer {
    /// The room.
    pub room: u64,
    /// Who offers.
    pub sender: u64,
    /// The bundle. What is on disk is its digest, which the shell interns when
    /// it reads the list.
    pub bundle: u64,
    /// As [`Offer::known`].
    pub known: bool,
    /// It was [`OfferPhase::Dismissed`].
    pub dismissed: bool,
    /// As [`Offer::declined`].
    pub declined: bool,
}

/// The facts of one offer, for [`Offers::shown`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FreshFacts {
    /// The offer.
    pub key: u64,
    /// What is known of it now.
    pub now: OfferFacts,
}

/// An offer that the room's timeline shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShownOffer {
    /// The offer, as it stands.
    pub offer: Offer,
    /// How the user knows the person. It is `None` only for an offer that is
    /// being fetched and could not be approved any more.
    pub known_as: Option<KnownAs>,
}

/// How a fetch and its import ended.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchEnd {
    /// The keys were taken.
    Done,
    /// It failed in a way that can pass, such as the network.
    FailedForNow,
    /// It failed for good: the file or its details are gone, or it is too large,
    /// not a bundle or without a usable key.
    FailedForGood,
}

/// What happened to an account's offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OfferInput {
    /// The details of a bundle arrived, or were found in matrix-sdk's store.
    Arrived {
        /// The room.
        room: u64,
        /// Who sent it.
        sender: u64,
        /// The bundle.
        bundle: u64,
        /// What is known of them.
        facts: ArrivalFacts,
    },
    /// The user approves an offer.
    Approved {
        /// The offer.
        key: u64,
        /// How the notice said that the user knows the person.
        shown_as: KnownAs,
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
    /// The account is no longer in a room, or declined its invitation.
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
    /// Fetch this bundle, which this person sent for this room, and import it.
    /// The shell asks [`Offers::wanted`] of the details it read and again right
    /// before the import, and reports the end under the same key.
    Fetch {
        /// The offer.
        key: u64,
        /// The room.
        room: u64,
        /// Who offered.
        sender: u64,
        /// The bundle that was approved.
        bundle: u64,
    },
    /// Tell the user why the offer cannot be approved. It stays as it is.
    Refused {
        /// The offer.
        key: u64,
        /// Why.
        why: OfferRefusal,
    },
    /// The user knows the person less well than the notice said. Nothing is
    /// fetched, and the notice is shown again with what it has to say now.
    ShowAgain {
        /// The offer.
        key: u64,
        /// How the user knows the person now.
        known_as: KnownAs,
    },
    /// Tell the user how the fetch ended.
    Ended {
        /// The offer. It is shown again only where the end is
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
    /// All of this room.
    Room(u64),
    /// All of this person.
    Sender(u64),
}

/// Whether an offer is among those that go.
pub closed spec fn spec_goes(gone: Gone, offer: Offer) -> bool {
    match gone {
        Gone::Pair(room, sender) => offer.room == room && offer.sender == sender,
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

/// HX-8. How many offers are of a person.
pub closed spec fn spec_of(offers: Seq<Offer>, sender: u64) -> nat
    decreases offers.len(),
{
    if offers.len() == 0 {
        0
    } else {
        spec_of(offers.drop_last(), sender) + if offers.last().sender == sender {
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

/// The offers with that of a key in another phase, and with whether the user's last
/// answer was not now.
pub closed spec fn spec_phased(
    offers: Seq<Offer>,
    key: u64,
    phase: OfferPhase,
    declined: bool,
) -> Seq<Offer> {
    Seq::new(
        offers.len(),
        |i: int|
            if offers[i].key == key {
                Offer { phase, declined, ..offers[i] }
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
    &&& m.offers.len() <= 512
    &&& forall|sender: u64| #[trigger] spec_of(m.offers, sender) <= 128
}

/// HX-7. Whether matrix-sdk takes a bundle of this person by itself: they
/// invited the account, which accepted on this device less than 24 hours ago.
pub closed spec fn spec_sdk_takes(sender: u64, invite: Option<InviteTaken>) -> bool {
    match invite {
        Some(InviteTaken { by, ms_ago: Some(ms_ago) }) => by == sender && ms_ago < SDK_TAKES_MS,
        _ => false,
    }
}

/// HX-7. Whether an arriving bundle is one to remember. An unread list of
/// accounts does not stand against it: the offer is not shown until it is read.
pub closed spec fn spec_kept(sender: u64, facts: ArrivalFacts) -> bool {
    &&& facts.whose is Other || facts.whose is Unread
    &&& !facts.ignored
    &&& !spec_sdk_takes(sender, facts.invite)
}

/// HX-8. Whether the account has reason to hear from a person: one of their
/// offers says so.
pub closed spec fn spec_has_reason(offers: Seq<Offer>, sender: u64) -> bool {
    exists|i: int|
        0 <= i < offers.len() && (#[trigger] offers[i]).sender == sender && offers[i].known
}

/// HX-8. Whether an offer may go for the last of `offers`, which is the new one.
/// None goes while it is being fetched. Where the new one's sender has too many
/// (`own`), it is one of theirs; and nobody whom the account has reason to hear
/// from loses one to somebody it has none to hear from, unless the user is done
/// with it.
pub closed spec fn spec_may_go(offers: Seq<Offer>, own: bool, offer: Offer) -> bool {
    &&& !(offer.phase is Fetching)
    &&& own ==> offer.sender == offers.last().sender
    &&& offer.phase is Dismissed || (spec_has_reason(offers, offer.sender) ==> spec_has_reason(
        offers,
        offers.last().sender,
    ))
}

/// HX-8. Whether of two offers that may go `a` goes rather than `b`, whichever
/// is older: those the user is done with first, and nothing but their age tells
/// these apart; then those of people the account has no reason to hear from; then
/// those of whoever has more.
pub closed spec fn spec_goes_sooner(offers: Seq<Offer>, a: Offer, b: Offer) -> bool {
    if a.phase is Dismissed || b.phase is Dismissed {
        a.phase is Dismissed && !(b.phase is Dismissed)
    } else if spec_has_reason(offers, a.sender) != spec_has_reason(offers, b.sender) {
        spec_has_reason(offers, b.sender)
    } else {
        spec_of(offers, a.sender) > spec_of(offers, b.sender)
    }
}

/// HX-8. The place, among the first `n`, of the offer that goes for the last of
/// `offers`, if one may. Of several that nothing tells apart the oldest goes.
pub closed spec fn spec_to_go(offers: Seq<Offer>, own: bool, n: int) -> Option<int>
    decreases n,
{
    if n <= 0 {
        None
    } else {
        let before = spec_to_go(offers, own, n - 1);
        if !spec_may_go(offers, own, offers[n - 1]) {
            before
        } else {
            match before {
                None => Some(n - 1),
                Some(i) => if spec_goes_sooner(offers, offers[n - 1], offers[i]) {
                    Some(n - 1)
                } else {
                    before
                },
            }
        }
    }
}

/// HX-7. Whether the user's last answer to what a person offers for a room was not
/// now.
pub closed spec fn spec_declined(offers: Seq<Offer>, room: u64, sender: u64) -> bool {
    exists|i: int|
        0 <= i < offers.len() && (#[trigger] offers[i]).room == room && offers[i].sender == sender
            && offers[i].declined
}

/// HX-8. The offers once a bundle that is not among them is to be remembered.
/// The person's older one for the room is gone, since the store has only the
/// newer, and the new one stands last under the next key, and is declined where
/// the older one was. Where there is no place, one goes for it, or it is not
/// kept.
pub closed spec fn spec_taken(m: OffersModel, new: SavedOffer) -> OffersModel {
    let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
    let all = others.push(
        Offer {
            key: m.next,
            room: new.room,
            sender: new.sender,
            bundle: new.bundle,
            known: new.known,
            phase: if new.dismissed {
                OfferPhase::Dismissed
            } else {
                OfferPhase::Waiting
            },
            declined: new.declined || spec_declined(m.offers, new.room, new.sender),
        },
    );
    let own = spec_of(others, new.sender) >= MOST_SENDER_OFFERS;
    if m.next == u64::MAX {
        OffersModel { next: m.next, offers: others }
    } else if !own && others.len() < MOST_OFFERS {
        OffersModel { next: (m.next + 1) as u64, offers: all }
    } else {
        match spec_to_go(all, own, others.len() as int) {
            Some(i) => OffersModel { next: (m.next + 1) as u64, offers: all.remove(i) },
            None => OffersModel { next: m.next, offers: others },
        }
    }
}

/// HX-7. Whether this very bundle is remembered, of this person for this room.
pub closed spec fn spec_has_bundle(
    offers: Seq<Offer>,
    room: u64,
    sender: u64,
    bundle: u64,
) -> bool {
    exists|i: int|
        0 <= i < offers.len() && (#[trigger] offers[i]).room == room && offers[i].sender == sender
            && offers[i].bundle == bundle
}

/// HX-7, HX-8. The offers once a bundle is to be remembered. One that is there
/// already stays as it stands, but for a reason to hear from its sender that is
/// new.
pub closed spec fn spec_put(m: OffersModel, new: SavedOffer) -> OffersModel {
    if spec_has_bundle(m.offers, new.room, new.sender, new.bundle) {
        OffersModel {
            next: m.next,
            offers: Seq::new(
                m.offers.len(),
                |i: int|
                    if spec_goes(Gone::Pair(new.room, new.sender), m.offers[i]) {
                        Offer { known: m.offers[i].known || new.known, ..m.offers[i] }
                    } else {
                        m.offers[i]
                    },
            ),
        }
    } else {
        spec_taken(m, new)
    }
}

/// HX-7, HX-8. The offers once the details of a bundle arrived. The store keeps
/// one bundle of a person for a room, so an older offer is of nothing any more,
/// also where the new one is not kept.
pub closed spec fn spec_arrived(
    m: OffersModel,
    room: u64,
    sender: u64,
    bundle: u64,
    facts: ArrivalFacts,
) -> OffersModel {
    if spec_kept(sender, facts) {
        spec_put(
            m,
            SavedOffer {
                room,
                sender,
                bundle,
                known: facts.known,
                dismissed: false,
                declined: false,
            },
        )
    } else {
        OffersModel { next: m.next, offers: spec_without(m.offers, Gone::Pair(room, sender)) }
    }
}

/// HX-14. Whether an offer may be shown and approved, how the user knows the
/// person, and why not.
pub closed spec fn spec_judged(facts: OfferFacts) -> Result<KnownAs, OfferRefusal> {
    if facts.whose is SameUser || facts.whose is OwnAccount {
        Err(OfferRefusal::OwnAccount)
    } else if facts.whose is Unread {
        Err(OfferRefusal::AccountsNotRead)
    } else if facts.membership != Some(Membership::Joined) {
        Err(OfferRefusal::NotJoined)
    } else if facts.their_membership != Some(Membership::Joined) {
        Err(OfferRefusal::SenderNotHere)
    } else if facts.ignored {
        Err(OfferRefusal::Ignored)
    } else if facts.device is Unknown {
        Err(OfferRefusal::DeviceUnknown)
    } else if facts.device is NotSigned || facts.identity is Missing {
        Err(OfferRefusal::DeviceNotSigned)
    } else {
        match spec_known_as(facts.identity) {
            None => Err(OfferRefusal::IdentityChanged),
            Some(known_as) => Ok(known_as),
        }
    }
}

/// HX-10. An approval: an offer that waits is fetched where it may be and the
/// notice did not say too much of the person. Anything else changes nothing.
pub closed spec fn spec_approved(m: OffersModel, key: u64, shown_as: KnownAs, now: OfferFacts) -> (
    OffersModel,
    OfferAction,
) {
    match spec_offer(m.offers, key) {
        None => (m, OfferAction::Nothing),
        Some(offer) => if offer.phase is Fetching || offer.phase is Dismissed {
            (m, OfferAction::Nothing)
        } else {
            match spec_judged(now) {
                Err(why) => (m, OfferAction::Refused { key, why }),
                Ok(known_as) => if spec_sureness(known_as) < spec_sureness(shown_as) {
                    (m, OfferAction::ShowAgain { key, known_as })
                } else {
                    (
                        OffersModel {
                            next: m.next,
                            offers: spec_phased(m.offers, key, OfferPhase::Fetching, false),
                        },
                        OfferAction::Fetch {
                            key,
                            room: offer.room,
                            sender: offer.sender,
                            bundle: offer.bundle,
                        },
                    )
                },
            }
        },
    }
}

/// HX-11. The end of a fetch: after one that can be tried again the offer waits,
/// and after any other the user is done with it. An end for an offer that is not
/// being fetched is none.
pub closed spec fn spec_ended(m: OffersModel, key: u64, end: FetchEnd) -> (
    OffersModel,
    OfferAction,
) {
    match spec_offer(m.offers, key) {
        None => (m, OfferAction::Nothing),
        Some(offer) => if !(offer.phase is Fetching) {
            (m, OfferAction::Nothing)
        } else {
            let phase = if end is FailedForNow {
                OfferPhase::Failed
            } else {
                OfferPhase::Dismissed
            };
            (
                OffersModel {
                    next: m.next,
                    offers: spec_phased(m.offers, key, phase, offer.declined),
                },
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
        OfferInput::Arrived { room, sender, bundle, facts } => (
            spec_arrived(m, room, sender, bundle, facts),
            OfferAction::Nothing,
        ),
        OfferInput::Approved { key, shown_as, now } => spec_approved(m, key, shown_as, now),
        OfferInput::NotNow { key } => (
            OffersModel {
                next: m.next,
                offers: spec_phased(m.offers, key, OfferPhase::Dismissed, true),
            },
            OfferAction::Nothing,
        ),
        OfferInput::Ended { key, end } => spec_ended(m, key, end),
        OfferInput::InvitationAccepted { room, sender } => after(Gone::Pair(room, sender)),
        OfferInput::Left { room } => after(Gone::Room(room)),
        OfferInput::Ignored { sender } => after(Gone::Sender(sender)),
    }
}

/// HX-15. Whether this bundle may be imported under this key: the offer is being
/// fetched, and the bundle is the one that was offered.
pub closed spec fn spec_wanted(m: OffersModel, key: u64, bundle: u64) -> bool {
    spec_offer(m.offers, key) matches Some(offer) && offer.phase is Fetching && offer.bundle
        == bundle
}

/// HX-20. How the user knows the person of an offer by the facts given for it,
/// where it may be shown. Of several facts for one key the last count, and an
/// offer without any is not shown.
pub closed spec fn spec_shown_as(facts: Seq<FreshFacts>, key: u64) -> Option<KnownAs>
    decreases facts.len(),
{
    if facts.len() == 0 {
        None
    } else if facts.last().key == key {
        spec_judged(facts.last().now).ok()
    } else {
        spec_shown_as(facts.drop_last(), key)
    }
}

/// HX-20. Whether an offer has its place in what the room shows for certain: it is
/// being fetched, or its fetch failed for now and it may be approved again.
pub closed spec fn spec_holds_place(offer: Offer, facts: Seq<FreshFacts>) -> bool {
    offer.phase is Fetching || (offer.phase is Failed && spec_shown_as(facts, offer.key) is Some)
}

/// HX-20. How many offers of a room have a place for certain.
pub closed spec fn spec_held(offers: Seq<Offer>, room: u64, facts: Seq<FreshFacts>) -> nat
    decreases offers.len(),
{
    if offers.len() == 0 {
        0
    } else {
        spec_held(offers.drop_last(), room, facts) + if offers.last().room == room
            && spec_holds_place(offers.last(), facts) {
            1nat
        } else {
            0
        }
    }
}

/// HX-20. Whether an offer stands behind the others: it waits, and the user said
/// not now to what the person offered before.
pub closed spec fn spec_stands_behind(offer: Offer) -> bool {
    offer.phase is Waiting && offer.declined
}

/// HX-20. Those of the offers that are shown which stand behind the others, or
/// those which do not, where `places` are left for what has none for certain. The
/// newest come first to a place.
pub closed spec fn spec_shown_in(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
) -> Seq<ShownOffer>
    decreases offers.len(),
{
    if offers.len() == 0 {
        Seq::empty()
    } else {
        let (before, offer) = (offers.drop_last(), offers.last());
        let known_as = spec_shown_as(facts, offer.key);
        if offer.room != room || offer.phase is Dismissed || spec_stands_behind(offer) != behind {
            spec_shown_in(before, room, facts, behind, places)
        } else if spec_holds_place(offer, facts) {
            spec_shown_in(before, room, facts, behind, places).push(ShownOffer { offer, known_as })
        } else if known_as is Some && places > 0 {
            spec_shown_in(before, room, facts, behind, places - 1).push(
                ShownOffer { offer, known_as },
            )
        } else {
            spec_shown_in(before, room, facts, behind, places)
        }
    }
}

/// HX-20. What a room shows, up to 4 in all: every offer that has its place for
/// certain, then the newest of the others that may be shown, and behind these the
/// newest of people whose last one the user did not want.
pub closed spec fn spec_shown(offers: Seq<Offer>, room: u64, facts: Seq<FreshFacts>) -> Seq<
    ShownOffer,
> {
    let first = spec_shown_in(
        offers,
        room,
        facts,
        false,
        MOST_SHOWN - spec_held(offers, room, facts),
    );
    first + spec_shown_in(offers, room, facts, true, MOST_SHOWN - first.len())
}

/// HX-13. What is written down of an offer.
pub closed spec fn spec_saved(offer: Offer) -> SavedOffer {
    SavedOffer {
        room: offer.room,
        sender: offer.sender,
        bundle: offer.bundle,
        known: offer.known,
        dismissed: offer.phase is Dismissed,
        declined: offer.declined,
    }
}

/// HX-13. The offers from a list that was written down, each taken as if its
/// details had arrived now, one after the other.
pub closed spec fn spec_restored(saved: Seq<SavedOffer>, first: u64) -> OffersModel
    decreases saved.len(),
{
    if saved.len() == 0 {
        OffersModel { next: first, offers: Seq::empty() }
    } else {
        spec_put(spec_restored(saved.drop_last(), first), saved.last())
    }
}

/// HX-13. How many entries of a list are of a person.
pub closed spec fn spec_saved_of(saved: Seq<SavedOffer>, sender: u64) -> nat
    decreases saved.len(),
{
    if saved.len() == 0 {
        0
    } else {
        spec_saved_of(saved.drop_last(), sender) + if saved.last().sender == sender {
            1nat
        } else {
            0
        }
    }
}

/// HX-13. Whether a list is one that kyubi may have written.
pub closed spec fn spec_as_written(saved: Seq<SavedOffer>) -> bool {
    &&& forall|i: int, j: int|
        0 <= i < j < saved.len() ==> !((#[trigger] saved[i]).room == (#[trigger] saved[j]).room
            && saved[i].sender == saved[j].sender)
    &&& saved.len() <= 512
    &&& forall|sender: u64| #[trigger] spec_saved_of(saved, sender) <= 128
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

/// HX-7 a second time. Whether some offer is this person's for this room.
pub closed spec fn spec_offers(offers: Seq<Offer>, room: u64, sender: u64) -> bool {
    exists|i: int|
        0 <= i < offers.len() && (#[trigger] offers[i]).room == room && offers[i].sender == sender
}

/// HX-8 a second time. Whether the account has reason to hear from `who`, the
/// new offer counted.
pub closed spec fn spec_reason_in_words(before: Seq<Offer>, new: Offer, who: u64) -> bool {
    ||| new.sender == who && new.known
    ||| exists|offer: Offer| #[trigger] before.contains(offer) && offer.sender == who && offer.known
}

/// HX-8 a second time. Whether an offer that is there may go for the new one.
/// `own` says that the new one's sender has 128 already.
pub closed spec fn spec_can_go(before: Seq<Offer>, new: Offer, own: bool, offer: Offer) -> bool {
    &&& before.contains(offer)
    &&& offer.phase != OfferPhase::Fetching
    &&& if own {
        offer.sender == new.sender
    } else {
        // A stranger's new one takes nothing from a known person that the user is
        // not done with.
        offer.phase == OfferPhase::Dismissed || spec_reason_in_words(before, new, new.sender)
            || !spec_reason_in_words(before, new, offer.sender)
    }
}

/// HX-8 a second time, as four sieves one after the other: whether `gone` is the
/// offer that has to go for the new one.
pub closed spec fn spec_has_to_go(before: Seq<Offer>, new: Offer, own: bool, gone: Offer) -> bool {
    let reason = |who: u64| spec_reason_in_words(before, new, who);
    let has = |who: u64|
        spec_of(before, who) + if who == new.sender {
            1int
        } else {
            0
        };
    // It is one that may go.
    &&& spec_can_go(before, new, own, gone)
    &&& forall|other: Offer| #[trigger]
        spec_can_go(before, new, own, other) ==> if gone.phase == OfferPhase::Dismissed {
            // The user is done with it, and with no older one that may go.
            other.phase == OfferPhase::Dismissed ==> gone.key <= other.key
        } else {
            // There is none that the user is done with. It is of somebody the
            // account has no reason to hear from, where one of theirs may go; of
            // these, nobody has more than its sender; and of those of the people who
            // have as many it is the oldest.
            &&& other.phase != OfferPhase::Dismissed
            &&& reason(gone.sender) ==> reason(other.sender)
            &&& reason(gone.sender) == reason(other.sender) ==> {
                ||| has(other.sender) < has(gone.sender)
                ||| has(other.sender) == has(gone.sender) && gone.key <= other.key
            }
        }
}

/// HX-8 a second time. Whether the new one's sender has 128 offers, and none of
/// them for this room, whose place it could take.
pub closed spec fn spec_has_too_many(before: Seq<Offer>, new: Offer) -> bool {
    !spec_offers(before, new.room, new.sender) && spec_of(before, new.sender) == 128
}

/// One where something holds, and none where it does not.
pub closed spec fn spec_one(yes: bool) -> int {
    if yes {
        1
    } else {
        0
    }
}

/// HX-8 a second time, by who is in and who is not: what a bundle that is not
/// among the offers does to them.
pub closed spec fn spec_new_in_words(before: OffersModel, new: Offer, after: OffersModel) -> bool {
    // Their older one for the room makes a place.
    let had = spec_offers(before.offers, new.room, new.sender);
    let own = spec_has_too_many(before.offers, new);
    let full = own || (!had && before.offers.len() == 512);
    let kept = before.next < u64::MAX && (full ==> exists|offer: Offer| #[trigger]
        spec_can_go(before.offers, new, own, offer));
    &&& after.offers.contains(new) <==> kept
    &&& after.next == before.next + spec_one(
        kept,
    )
    // Nothing else is new, and the older one is gone.
    &&& forall|offer: Offer| #[trigger]
        after.offers.contains(offer) && offer != new ==> before.offers.contains(offer) && !(
        offer.room == new.room && offer.sender
            == new.sender)
        // Whatever else is gone had to go, and it is one at most.
    &&& forall|gone: Offer| #[trigger]
        before.offers.contains(gone) && !after.offers.contains(gone) ==> (gone.room == new.room
            && gone.sender == new.sender) || (kept && full && spec_has_to_go(
            before.offers,
            new,
            own,
            gone,
        ))
    &&& after.offers.len() == before.offers.len() - spec_one(had) - spec_one(kept && full)
        + spec_one(kept)
}

/// HX-7, HX-8 a second time: what an arrival does.
pub closed spec fn spec_arrival_in_words(
    before: OffersModel,
    room: u64,
    sender: u64,
    bundle: u64,
    facts: ArrivalFacts,
    after: OffersModel,
) -> bool {
    let sdk_has_it = facts.invite matches Some(invite) && invite.by == sender && (
    invite.ms_ago matches Some(ms_ago) && ms_ago < 24 * 60 * 60 * 1000);
    if facts.whose == PartyKind::SameUser || facts.whose == PartyKind::OwnAccount || facts.ignored
        || sdk_has_it {
        spec_only_these_went(before, after, |o: Offer| o.room == room && o.sender == sender)
    } else if exists|offer: Offer| #[trigger]
        before.offers.contains(offer) && offer.room == room && offer.sender == sender
            && offer.bundle == bundle {
        // The same bundle again, whatever became of it.
        &&& after.next == before.next
        &&& after.offers.len() == before.offers.len()
        &&& forall|i: int|
            0 <= i < before.offers.len() ==> {
                let was = before.offers[i];
                let is = #[trigger] after.offers[i];
                if was.room == room && was.sender == sender && facts.known {
                    is == (Offer { known: true, ..was })
                } else {
                    is == was
                }
            }
    } else {
        spec_new_in_words(
            before,
            Offer {
                key: before.next,
                room,
                sender,
                bundle,
                known: facts.known,
                phase: OfferPhase::Waiting,
                // As their older one was.
                declined: exists|offer: Offer| #[trigger]
                    before.offers.contains(offer) && offer.room == room && offer.sender == sender
                        && offer.declined,
            },
            after,
        )
    }
}

/// HX-10 a second time: what an approval does, by the offer's place in the list.
pub closed spec fn spec_approval_in_words(
    before: OffersModel,
    key: u64,
    shown_as: KnownAs,
    now: OfferFacts,
    after: OffersModel,
    action: OfferAction,
) -> bool {
    // The offer is there, and waits for the user.
    let waits = |i: int|
        {
            &&& 0 <= i < before.offers.len()
            &&& before.offers[i].key == key
            &&& before.offers[i].phase == OfferPhase::Waiting || before.offers[i].phase
                == OfferPhase::Failed
        };
    let allowed = {
        &&& now.whose == PartyKind::Other
        &&& now.membership == Some(Membership::Joined)
        &&& now.their_membership == Some(Membership::Joined)
        &&& !now.ignored
        &&& now.device == SenderDevice::Signed
        &&& now.identity != PersonIdentity::Missing
        &&& now.identity != PersonIdentity::Changed
    };
    // The notice said more than holds now.
    let too_much = match shown_as {
        KnownAs::Verified => now.identity != PersonIdentity::Verified,
        KnownAs::NotVerified => now.identity == PersonIdentity::Replaced,
        KnownAs::Replaced => false,
    };
    match action {
        OfferAction::Fetch { key: named, room, sender, bundle } => {
            &&& named == key
            &&& allowed
            &&& !too_much
            &&& after.next == before.next
            &&& exists|i: int| #[trigger]
                waits(i) && before.offers[i].room == room && before.offers[i].sender == sender
                    && before.offers[i].bundle == bundle && after.offers =~= before.offers.update(
                    i,
                    Offer { phase: OfferPhase::Fetching, declined: false, ..before.offers[i] },
                )
        },
        OfferAction::Refused { key: named, .. } => {
            &&& named == key
            &&& after == before
            &&& exists|i: int| #[trigger] waits(i)
            &&& !allowed
        },
        OfferAction::ShowAgain { key: named, known_as } => {
            &&& named == key
            &&& after == before
            &&& exists|i: int| #[trigger] waits(i)
            &&& allowed
            &&& too_much
            &&& known_as == KnownAs::Replaced <==> now.identity == PersonIdentity::Replaced
            &&& known_as != KnownAs::Verified
        },
        // Approved twice, dismissed, or gone.
        OfferAction::Nothing => {
            &&& after == before
            &&& forall|i: int| !#[trigger] waits(i)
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
                    &&& (#[trigger] before.offers[i]).key == key
                    &&& before.offers[i].room == room
                    &&& before.offers[i].sender == sender
                    &&& before.offers[i].phase == OfferPhase::Fetching
                    &&& after.offers =~= before.offers.update(
                        i,
                        Offer {
                            phase: match end {
                                FetchEnd::Done => OfferPhase::Dismissed,
                                FetchEnd::FailedForNow => OfferPhase::Failed,
                                FetchEnd::FailedForGood => OfferPhase::Dismissed,
                            },
                            ..before.offers[i]
                        },
                    )
                }
        },
        OfferAction::Nothing => {
            &&& after == before
            &&& forall|i: int|
                0 <= i < before.offers.len() && (#[trigger] before.offers[i]).key == key
                    ==> before.offers[i].phase != OfferPhase::Fetching
        },
        _ => false,
    }
}

/// HX-12 a second time: exactly the offers for which `goes` holds are gone, and
/// nothing else changed. That they keep their order follows from their keys,
/// which ascend.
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
        OfferInput::Arrived { room, sender, bundle, facts } => spec_arrival_in_words(
            before,
            room,
            sender,
            bundle,
            facts,
            after,
        ) && action == OfferAction::Nothing,
        OfferInput::Approved { key, shown_as, now } => spec_approval_in_words(
            before,
            key,
            shown_as,
            now,
            after,
            action,
        ),
        OfferInput::NotNow { key } => {
            &&& action == OfferAction::Nothing
            &&& after.next == before.next
            &&& after.offers.len() == before.offers.len()
            &&& forall|i: int|
                0 <= i < before.offers.len() ==> if before.offers[i].key == key {
                    #[trigger] after.offers[i] == (Offer {
                        phase: OfferPhase::Dismissed,
                        declined: true,
                        ..before.offers[i]
                    })
                } else {
                    after.offers[i] == before.offers[i]
                }
        },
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

/// HX-20 a second time: what is shown, by which offers are in and which are left
/// out.
pub closed spec fn spec_shown_in_words(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    shown: Seq<ShownOffer>,
) -> bool {
    let is_shown = |offer: Offer|
        exists|k: int| 0 <= k < shown.len() && (#[trigger] shown[k]).offer == offer;
    let behind = |offer: Offer| offer.phase == OfferPhase::Waiting && offer.declined;
    // Each is an offer of the room that the user is not done with, once, with what
    // the facts say of the person.
    &&& forall|k: int|
        0 <= k < shown.len() ==> {
            let offer = (#[trigger] shown[k]).offer;
            &&& offers.contains(offer)
            &&& offer.room == room
            &&& offer.phase != OfferPhase::Dismissed
            &&& offer.phase != OfferPhase::Fetching ==> shown[k].known_as is Some
            &&& shown[k].known_as == spec_shown_as(facts, offer.key)
            &&& shown[k].known_as matches Some(known_as) ==> exists|f: int|
                0 <= f < facts.len() && (#[trigger] facts[f]).key == offer.key && spec_judged(
                    facts[f].now,
                ) == Ok::<KnownAs, OfferRefusal>(known_as)
        }
        // They are in the list's order, but that those the user did not want before
        // come after all others.
    &&& forall|j: int, k: int|
        0 <= j < k < shown.len() ==> {
            let (a, b) = ((#[trigger] shown[j]).offer, (#[trigger] shown[k]).offer);
            (!behind(a) && behind(b)) || (behind(a) == behind(b) && a.key < b.key)
        }
        // Whatever is being fetched is there, and what failed for now and may be tried
        // again.
    &&& forall|offer: Offer| #[trigger]
        offers.contains(offer) && offer.room == room && (offer.phase == OfferPhase::Fetching || (
        offer.phase == OfferPhase::Failed && spec_shown_as(facts, offer.key) is Some)) ==> is_shown(
            offer,
        )
    // There are 4 at most, unless there are more of these.
    &&& shown.len() <= 4 || forall|k: int|
        0 <= k < shown.len() ==> (#[trigger] shown[k]).offer.phase == OfferPhase::Fetching
            || shown[k].offer.phase
            == OfferPhase::Failed
        // One that could be shown is left out only where there are 4, each of which
        // is one of these or comes before it: a newer one, or one that does not stand
        // behind where it does.
    &&& forall|offer: Offer| #[trigger]
        offers.contains(offer) && offer.room == room && offer.phase != OfferPhase::Dismissed
            && spec_shown_as(facts, offer.key) is Some && !is_shown(offer) ==> shown.len() >= 4
            && forall|k: int|
            0 <= k < shown.len() ==> {
                let other = (#[trigger] shown[k]).offer;
                ||| other.phase == OfferPhase::Fetching
                ||| other.phase == OfferPhase::Failed
                ||| behind(offer) && !behind(other)
                ||| behind(offer) == behind(other) && other.key > offer.key
            }
}

/// The bundles that an account remembers, one of a person for a room. Only
/// [`Offers::none`] and [`Offers::restored`] make one, and only
/// [`Offers::step`] changes it. Which of them are shown is asked each time
/// ([`Offers::shown`]).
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
    /// - HX-13: a list that kyubi wrote comes back as it was. What the user was
    ///   done with still is, and every other offer waits for the user, also one
    ///   that was being fetched. Of any other list each entry is taken as if it
    ///   arrived now, so the limits hold.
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
                    &&& first <= offer.key
                    &&& offer.phase == OfferPhase::Waiting || offer.phase == OfferPhase::Dismissed
                    &&& exists|j: int|
                        {
                            &&& 0 <= j < saved@.len()
                            &&& (#[trigger] saved@[j]).room == offer.room
                            &&& saved@[j].sender == offer.sender
                            &&& saved@[j].bundle == offer.bundle
                            &&& saved@[j].dismissed <==> offer.phase == OfferPhase::Dismissed
                        }
                    &&& offer.declined ==> exists|j: int|
                        0 <= j < saved@.len() && (#[trigger] saved@[j]).room == offer.room
                            && saved@[j].sender == offer.sender && saved@[j].declined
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
                        bundle: saved@[i].bundle,
                        known: saved@[i].known,
                        phase: if saved@[i].dismissed {
                            OfferPhase::Dismissed
                        } else {
                            OfferPhase::Waiting
                        },
                        declined: saved@[i].declined,
                    })
            },
    {
        let mut offers = Offers { next: first, offers: Vec::new() };
        let mut i: usize = 0;
        assert(saved@.take(0) =~= Seq::empty());
        while i < saved.len()
            invariant
                i <= saved.len(),
                offers@ == spec_restored(saved@.take(i as int), first),
            decreases saved.len() - i,
        {
            assert(saved@.take(i + 1).drop_last() =~= saved@.take(i as int));
            offers = offers.put(saved[i]);
            i += 1;
        }
        proof {
            use_type_invariant(&offers);
            assert(saved@.take(i as int) =~= saved@);
            lemma_restored(saved@, first);
            if spec_as_written(saved@) && first + saved@.len() <= u64::MAX {
                lemma_as_written(saved@, first);
            }
            assert forall|i: int| 0 <= i < offers@.offers.len() implies {
                let offer = #[trigger] offers@.offers[i];
                &&& first <= offer.key
                &&& offer.phase == OfferPhase::Waiting || offer.phase == OfferPhase::Dismissed
                &&& spec_from_saved(saved@, offer)
                &&& offer.declined ==> spec_declined_in_saved(saved@, offer.room, offer.sender)
            } by {
                assert(offers@.offers.contains(offers@.offers[i]));
            }
        }
        offers
    }

    /// What is written down of the offers, in their order. The shell writes it
    /// after each step that changed them, with the digest of each bundle in
    /// place of its key.
    ///
    /// - HX-13: every offer, those the user is done with among them.
    /// - HX-19: the function has no precondition and never panics.
    pub fn saved(&self) -> (saved: Vec<SavedOffer>)
        ensures
            saved@ == self@.offers.map_values(|offer: Offer| spec_saved(offer)),
            spec_as_written(saved@),
            // HX-13.
            saved@.len() == self@.offers.len(),
            forall|i: int|
                0 <= i < saved@.len() ==> {
                    let offer = self@.offers[i];
                    &&& (#[trigger] saved@[i]).room == offer.room
                    &&& saved@[i].sender == offer.sender
                    &&& saved@[i].bundle == offer.bundle
                    &&& saved@[i].known == offer.known
                    &&& saved@[i].dismissed <==> offer.phase == OfferPhase::Dismissed
                    &&& saved@[i].declined == offer.declined
                },
    {
        proof {
            use_type_invariant(self);
        }
        let mut saved: Vec<SavedOffer> = Vec::new();
        let mut i: usize = 0;
        while i < self.offers.len()
            invariant
                i <= self.offers@.len(),
                saved@.len() == i,
                forall|k: int| 0 <= k < i ==> #[trigger] saved@[k] == spec_saved(self.offers@[k]),
            decreases self.offers.len() - i,
        {
            let offer = self.offers[i];
            saved.push(
                SavedOffer {
                    room: offer.room,
                    sender: offer.sender,
                    bundle: offer.bundle,
                    known: offer.known,
                    dismissed: matches!(offer.phase, OfferPhase::Dismissed),
                    declined: offer.declined,
                },
            );
            i += 1;
        }
        proof {
            assert(saved@ =~= self@.offers.map_values(|offer: Offer| spec_saved(offer)));
            lemma_saved_as_written(self@);
        }
        saved
    }

    /// All offers, the oldest first, for the shell to read the facts of a room's
    /// before it asks [`Offers::shown`].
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

    /// Decides which offers the timeline of `room` shows, and in which order.
    /// `facts` are those of the room's offers, read anew for this call. The shell
    /// asks whenever one of them, or the offers, changed.
    ///
    /// - HX-20: up to 4 in all. Each offer that is being fetched has its place, and
    ///   each whose fetch failed for now and that [`offer_judged`] accepts, however
    ///   many they are; then come the newest of the others that it accepts; and
    ///   behind these the newest of those that followed one the user did not want.
    ///   They are in the list's order, but for the last, which stand after the
    ///   others. An offer that may not be shown takes nobody's place. What the user is
    ///   done with, and what has no facts here, is not shown.
    /// - HX-19: the function has no precondition and never panics.
    pub fn shown(&self, room: u64, facts: &[FreshFacts]) -> (shown: Vec<ShownOffer>)
        ensures
            shown@ == spec_shown(self@.offers, room, facts@),
            spec_sound(self@),
            // HX-20.
            spec_shown_in_words(self@.offers, room, facts@, shown@),
    {
        proof {
            use_type_invariant(self);
        }
        let held = count_held(self.offers.as_slice(), room, facts);
        let mut shown = shown_in(self.offers.as_slice(), room, facts, false, held);
        let taken = shown.len();
        let mut behind = shown_in(self.offers.as_slice(), room, facts, true, taken);
        proof {
            lemma_shown_in_words(self.offers@, room, facts@);
        }
        shown.append(&mut behind);
        shown
    }

    /// Decides whether a bundle may be imported for the offer `key`. The shell
    /// asks it of the details it read for the fetch, before it downloads, and
    /// again right before the import, in the same turn of the account's task.
    ///
    /// - HX-15: exactly while the offer is being fetched, and only the bundle
    ///   that was offered. So nothing is imported once the user said not now,
    ///   another bundle came, the account left the room or ignored the person, or
    ///   matrix-sdk took over.
    /// - HX-19: the function has no precondition and never panics.
    pub fn wanted(&self, key: u64, bundle: u64) -> (wanted: bool)
        ensures
            wanted == spec_wanted(self@, key, bundle),
            // HX-15.
            wanted <==> exists|i: int|
                0 <= i < self@.offers.len() && (#[trigger] self@.offers[i]).key == key
                    && self@.offers[i].phase == OfferPhase::Fetching && self@.offers[i].bundle
                    == bundle,
    {
        proof {
            use_type_invariant(self);
            lemma_offer(self@.offers, key);
        }
        match place_of_key(self.offers.as_slice(), key) {
            None => false,
            Some(i) => matches!(self.offers[i].phase, OfferPhase::Fetching) && self.offers[i].bundle
                == bundle,
        }
    }

    /// Takes one input, and says what the shell does.
    ///
    /// - HX-7: the details of a bundle are remembered, whether or not the account
    ///   is in the room, unless the sender is an account kyubi holds or ignored,
    ///   or matrix-sdk takes the bundle by itself. A person has one offer for a
    ///   room, the newest, which takes over that the user declined the one before.
    ///   The same bundle again changes nothing, but that the account may have reason
    ///   to hear from the sender now.
    /// - HX-8: there are at most 128 offers of a person and 512 in all. For one
    ///   more of a person with 128 one of their own goes, for one more than 512
    ///   anybody's: the oldest that the user is done with, if there is one; else one
    ///   of somebody the account has no reason to hear from; else of anybody, but not
    ///   for a stranger, whose new one is not kept then. Of these it is of whoever has
    ///   the most, and the oldest. None goes while it is being fetched.
    /// - HX-9: a key is the counter's, and no two offers ever have the same.
    /// - HX-10: an approval starts one fetch, of an offer that waits, may be
    ///   approved with these facts, and whose notice did not say that the user
    ///   knows the person better than they do now. Any other changes nothing. It
    ///   names no bundle: the key does, for good (HX-9).
    /// - HX-11: not now, a fetch that is done and one that failed for good
    ///   dismiss an offer. It stays, and is never shown again. After a failure
    ///   that can pass it waits. An end for an offer that is not being fetched
    ///   changes nothing. Not now is remembered of the person for the room as well,
    ///   until they get an approval.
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
        proof {
            use_type_invariant(&*self);
            lemma_step(self@, input);
        }
        let mut before = Offers::none();
        core::mem::swap(self, &mut before);
        let (after, action) = match input {
            OfferInput::Arrived { room, sender, bundle, facts } => {
                let after = if kept(sender, facts) {
                    before.put(
                        SavedOffer {
                            room,
                            sender,
                            bundle,
                            known: facts.known,
                            dismissed: false,
                            declined: false,
                        },
                    )
                } else {
                    before.without(Some(room), Some(sender), Ghost(Gone::Pair(room, sender)))
                };
                (after, OfferAction::Nothing)
            },
            OfferInput::Approved { key, shown_as, now } => before.approved(key, shown_as, now),
            OfferInput::NotNow { key } => (
                before.phased(key, OfferPhase::Dismissed, true),
                OfferAction::Nothing,
            ),
            OfferInput::Ended { key, end } => before.ended(key, end),
            OfferInput::InvitationAccepted { room, sender } => (
                before.without(Some(room), Some(sender), Ghost(Gone::Pair(room, sender))),
                OfferAction::Nothing,
            ),
            OfferInput::Left { room } => (
                before.without(Some(room), None, Ghost(Gone::Room(room))),
                OfferAction::Nothing,
            ),
            OfferInput::Ignored { sender } => (
                before.without(None, Some(sender), Ghost(Gone::Sender(sender))),
                OfferAction::Nothing,
            ),
        };
        *self = after;
        action
    }

    /// The offers once a bundle is to be remembered ([`spec_put`]).
    fn put(self, new: SavedOffer) -> (after: Offers)
        ensures
            after@ == spec_put(self@, new),
    {
        let ghost m = self@;
        proof {
            use_type_invariant(&self);
            lemma_put_sound(m, new);
        }
        let next = self.next;
        let mut offers = self.offers;
        let ghost others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
        let older = place_of_pair(offers.as_slice(), new.room, new.sender);
        proof {
            if older is None {
                lemma_without_none(m.offers, Gone::Pair(new.room, new.sender));
            }
        }
        let mut declined = new.declined;
        if let Some(i) = older {
            if offers[i].bundle == new.bundle {
                offers[i].known = offers[i].known || new.known;
                assert(m.offers[i as int].bundle == new.bundle);
                assert(offers@ =~= spec_put(m, new).offers);
                return Offers { next, offers };
            }
            proof {
                lemma_without_pair(m.offers, i as int);
            }
            declined = declined || offers[i].declined;
            offers.remove(i);
        }
        assert(offers@ == others);
        if next == u64::MAX {
            return Offers { next, offers };
        }
        let own = count_of(offers.as_slice(), new.sender) >= MOST_SENDER_OFFERS;
        let full = own || offers.len() >= MOST_OFFERS;
        let phase = if new.dismissed {
            OfferPhase::Dismissed
        } else {
            OfferPhase::Waiting
        };
        offers.push(
            Offer {
                key: next,
                room: new.room,
                sender: new.sender,
                bundle: new.bundle,
                known: new.known,
                phase,
                declined,
            },
        );
        if full {
            if let Some(i) = to_go(offers.as_slice(), own) {
                offers.remove(i);
            } else {
                offers.pop();
                assert(offers@ =~= others);
                return Offers { next, offers };
            }
        }
        Offers { next: next + 1, offers }
    }

    /// The offers but those of this room and this sender, each where it is named
    /// ([`spec_without`]).
    fn without(self, room: Option<u64>, sender: Option<u64>, Ghost(gone): Ghost<Gone>) -> (after:
        Offers)
        requires
            forall|offer: Offer| #[trigger]
                spec_goes(gone, offer) <==> (room matches Some(room) ==> offer.room == room) && (
                sender matches Some(sender) ==> offer.sender == sender),
        ensures
            after@ == (OffersModel { next: self@.next, offers: spec_without(self@.offers, gone) }),
    {
        proof {
            use_type_invariant(&self);
            lemma_without_sound(self@, gone);
        }
        let mut offers: Vec<Offer> = Vec::new();
        let mut i: usize = 0;
        while i < self.offers.len()
            invariant
                i <= self.offers@.len(),
                offers@ == spec_without(self.offers@.take(i as int), gone),
                forall|offer: Offer| #[trigger]
                    spec_goes(gone, offer) <==> (room matches Some(room) ==> offer.room == room)
                        && (sender matches Some(sender) ==> offer.sender == sender),
            decreases self.offers.len() - i,
        {
            assert(self.offers@.take(i + 1).drop_last() =~= self.offers@.take(i as int));
            let offer = self.offers[i];
            if !(is_or_any(room, offer.room) && is_or_any(sender, offer.sender)) {
                offers.push(offer);
            }
            i += 1;
        }
        assert(self.offers@.take(i as int) =~= self.offers@);
        Offers { next: self.next, offers }
    }

    /// The offers with that of a key in another phase, and with whether the user's
    /// last answer was not now ([`spec_phased`]).
    fn phased(self, key: u64, phase: OfferPhase, declined: bool) -> (after: Offers)
        ensures
            after@ == (OffersModel {
                next: self@.next,
                offers: spec_phased(self@.offers, key, phase, declined),
            }),
    {
        let ghost m = self@;
        proof {
            use_type_invariant(&self);
            lemma_phased_sound(m, key, phase, declined);
        }
        let next = self.next;
        let mut offers = self.offers;
        if let Some(i) = place_of_key(offers.as_slice(), key) {
            offers[i].phase = phase;
            offers[i].declined = declined;
        }
        assert(offers@ =~= spec_phased(m.offers, key, phase, declined));
        Offers { next, offers }
    }

    /// What an approval does ([`spec_approved`]).
    fn approved(self, key: u64, shown_as: KnownAs, now: OfferFacts) -> (after: (
        Offers,
        OfferAction,
    ))
        ensures
            (after.0@, after.1) == spec_approved(self@, key, shown_as, now),
    {
        proof {
            use_type_invariant(&self);
            lemma_offer(self@.offers, key);
        }
        let offer = match place_of_key(self.offers.as_slice(), key) {
            None => return (self, OfferAction::Nothing),
            Some(i) => self.offers[i],
        };
        if matches!(offer.phase, OfferPhase::Fetching | OfferPhase::Dismissed) {
            return (self, OfferAction::Nothing);
        }
        match offer_judged(now) {
            Err(why) => (self, OfferAction::Refused { key, why }),
            Ok(known_as) => if sureness(known_as) < sureness(shown_as) {
                (self, OfferAction::ShowAgain { key, known_as })
            } else {
                (
                    self.phased(key, OfferPhase::Fetching, false),
                    OfferAction::Fetch {
                        key,
                        room: offer.room,
                        sender: offer.sender,
                        bundle: offer.bundle,
                    },
                )
            },
        }
    }

    /// What the end of a fetch does ([`spec_ended`]).
    fn ended(self, key: u64, end: FetchEnd) -> (after: (Offers, OfferAction))
        ensures
            (after.0@, after.1) == spec_ended(self@, key, end),
    {
        proof {
            use_type_invariant(&self);
            lemma_offer(self@.offers, key);
        }
        let offer = match place_of_key(self.offers.as_slice(), key) {
            None => return (self, OfferAction::Nothing),
            Some(i) => self.offers[i],
        };
        if !matches!(offer.phase, OfferPhase::Fetching) {
            return (self, OfferAction::Nothing);
        }
        let phase = match end {
            FetchEnd::FailedForNow => OfferPhase::Failed,
            FetchEnd::Done | FetchEnd::FailedForGood => OfferPhase::Dismissed,
        };
        (
            self.phased(key, phase, offer.declined),
            OfferAction::Ended { key, room: offer.room, sender: offer.sender, end },
        )
    }
}

/// Whether `is` is the one that is named, or none is.
fn is_or_any(named: Option<u64>, is: u64) -> (fits: bool)
    ensures
        fits <==> (named matches Some(named) ==> is == named),
{
    match named {
        Some(named) => is == named,
        None => true,
    }
}

/// Whether an arriving bundle is one to remember ([`spec_kept`]).
fn kept(sender: u64, facts: ArrivalFacts) -> (kept: bool)
    ensures
        kept == spec_kept(sender, facts),
{
    let sdk_takes = match facts.invite {
        Some(InviteTaken { by, ms_ago: Some(ms_ago) }) => by == sender && ms_ago < SDK_TAKES_MS,
        _ => false,
    };
    matches!(facts.whose, PartyKind::Other | PartyKind::Unread) && !facts.ignored && !sdk_takes
}

/// The place of the offer with a key.
fn place_of_key(offers: &[Offer], key: u64) -> (place: Option<usize>)
    ensures
        match place {
            Some(i) => i < offers@.len() && offers@[i as int].key == key,
            None => forall|k: int| 0 <= k < offers@.len() ==> (#[trigger] offers@[k]).key != key,
        },
{
    let mut i: usize = 0;
    while i < offers.len()
        invariant
            i <= offers@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] offers@[k]).key != key,
        decreases offers.len() - i,
    {
        if offers[i].key == key {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The place of a person's offer for a room.
fn place_of_pair(offers: &[Offer], room: u64, sender: u64) -> (place: Option<usize>)
    ensures
        match place {
            Some(i) => i < offers@.len() && offers@[i as int].room == room
                && offers@[i as int].sender == sender,
            None => forall|k: int|
                0 <= k < offers@.len() ==> !((#[trigger] offers@[k]).room == room
                    && offers@[k].sender == sender),
        },
{
    let mut i: usize = 0;
    while i < offers.len()
        invariant
            i <= offers@.len(),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] offers@[k]).room == room && offers@[k].sender
                    == sender),
        decreases offers.len() - i,
    {
        if offers[i].room == room && offers[i].sender == sender {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// How many offers are of a person ([`spec_of`]).
fn count_of(offers: &[Offer], sender: u64) -> (count: usize)
    ensures
        count == spec_of(offers@, sender),
{
    let mut count: usize = 0;
    let mut i: usize = 0;
    while i < offers.len()
        invariant
            i <= offers@.len(),
            count <= i,
            count == spec_of(offers@.take(i as int), sender),
        decreases offers.len() - i,
    {
        assert(offers@.take(i + 1).drop_last() =~= offers@.take(i as int));
        if offers[i].sender == sender {
            count += 1;
        }
        i += 1;
    }
    assert(offers@.take(i as int) =~= offers@);
    count
}

/// Whether the account has reason to hear from a person ([`spec_has_reason`]).
fn has_reason(offers: &[Offer], sender: u64) -> (reason: bool)
    ensures
        reason == spec_has_reason(offers@, sender),
{
    let mut i: usize = 0;
    while i < offers.len()
        invariant
            i <= offers@.len(),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] offers@[k]).sender == sender && offers@[k].known),
        decreases offers.len() - i,
    {
        if offers[i].sender == sender && offers[i].known {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether of two offers the first goes rather than the second
/// ([`spec_goes_sooner`]).
fn goes_sooner(offers: &[Offer], a: Offer, b: Offer) -> (sooner: bool)
    ensures
        sooner == spec_goes_sooner(offers@, a, b),
{
    let a_done = matches!(a.phase, OfferPhase::Dismissed);
    let b_done = matches!(b.phase, OfferPhase::Dismissed);
    if a_done || b_done {
        return a_done && !b_done;
    }
    let (a_reason, b_reason) = (has_reason(offers, a.sender), has_reason(offers, b.sender));
    if a_reason == b_reason {
        count_of(offers, a.sender) > count_of(offers, b.sender)
    } else {
        b_reason
    }
}

/// The place of the offer that goes for the last of `offers` ([`spec_to_go`]).
fn to_go(offers: &[Offer], own: bool) -> (place: Option<usize>)
    requires
        offers@.len() > 0,
    ensures
        place matches Some(i) ==> i < offers@.len() - 1,
        spec_to_go(offers@, own, offers@.len() - 1) == match place {
            Some(i) => Some(i as int),
            None => None,
        },
{
    let last = offers.len() - 1;
    let newest = offers[last];
    let for_known = has_reason(offers, newest.sender);
    let mut place: Option<usize> = None;
    let mut i: usize = 0;
    while i < last
        invariant
            i <= last,
            last == offers@.len() - 1,
            newest == offers@[last as int],
            for_known == spec_has_reason(offers@, newest.sender),
            place matches Some(k) ==> k < i,
            spec_to_go(offers@, own, i as int) == match place {
                Some(k) => Some(k as int),
                None => None,
            },
        decreases last - i,
    {
        let offer = offers[i];
        let may_go = !matches!(offer.phase, OfferPhase::Fetching) && (!own || offer.sender
            == newest.sender) && (for_known || matches!(offer.phase, OfferPhase::Dismissed)
            || !has_reason(offers, offer.sender));
        if may_go {
            let sooner = match place {
                Some(k) => goes_sooner(offers, offer, offers[k]),
                None => true,
            };
            if sooner {
                place = Some(i);
            }
        }
        i += 1;
    }
    place
}

/// Two offers have the same key, room, sender and bundle.
spec fn spec_same_offer(a: Offer, b: Offer) -> bool {
    a.key == b.key && a.room == b.room && a.sender == b.sender && a.bundle == b.bundle
}

/// HX-7, HX-9. The keys of a list ascend, and no person has two offers for one
/// room.
spec fn spec_ordered(offers: Seq<Offer>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < offers.len() ==> (#[trigger] offers[i]).key < (#[trigger] offers[j]).key && !(
        offers[i].room == offers[j].room && offers[i].sender == offers[j].sender)
}

/// A key has one place in a list.
proof fn lemma_one_place(offers: Seq<Offer>, i: int, j: int)
    requires
        spec_ordered(offers),
        0 <= i < offers.len(),
        0 <= j < offers.len(),
        offers[i].key == offers[j].key || (offers[i].room == offers[j].room && offers[i].sender
            == offers[j].sender),
    ensures
        i == j,
{
}

/// What a list with one more offer holds.
proof fn lemma_pushed(offers: Seq<Offer>, new: Offer)
    ensures
        forall|offer: Offer| #[trigger]
            offers.push(new).contains(offer) <==> offers.contains(offer) || offer == new,
        forall|who: u64| #[trigger]
            spec_of(offers.push(new), who) == spec_of(offers, who) + spec_one(new.sender == who),
{
    let after = offers.push(new);
    assert(after.drop_last() =~= offers);
    assert forall|offer: Offer| #[trigger]
        after.contains(offer) <==> offers.contains(offer) || offer == new by {
        if offers.contains(offer) {
            let i = offers.index_of(offer);
            assert(after[i] == offer);
        }
        if offer == new {
            assert(after[offers.len() as int] == offer);
        }
        if after.contains(offer) {
            let i = after.index_of(offer);
            if i < offers.len() {
                assert(offers[i] == offer);
            }
        }
    }
}

/// HX-8. How many offers of a person a list has without one of its offers.
proof fn lemma_of_removed(offers: Seq<Offer>, i: int, who: u64)
    requires
        0 <= i < offers.len(),
    ensures
        spec_of(offers.remove(i), who) == spec_of(offers, who) - spec_one(offers[i].sender == who),
    decreases offers.len(),
{
    let after = offers.remove(i);
    if i == offers.len() - 1 {
        assert(after =~= offers.drop_last());
    } else {
        lemma_of_removed(offers.drop_last(), i, who);
        assert(after.drop_last() =~= offers.drop_last().remove(i));
    }
}

/// HX-8. A person has no more offers than there are, and one if one is theirs.
proof fn lemma_of(offers: Seq<Offer>, who: u64)
    ensures
        spec_of(offers, who) <= offers.len(),
        spec_of(offers, who) > 0 <==> exists|i: int|
            0 <= i < offers.len() && (#[trigger] offers[i]).sender == who,
    decreases offers.len(),
{
    if offers.len() > 0 {
        let before = offers.drop_last();
        lemma_of(before, who);
        if exists|i: int| 0 <= i < before.len() && (#[trigger] before[i]).sender == who {
            let i = choose|i: int| 0 <= i < before.len() && (#[trigger] before[i]).sender == who;
            assert(offers[i].sender == who);
        }
        if exists|i: int| 0 <= i < offers.len() && (#[trigger] offers[i]).sender == who {
            let i = choose|i: int| 0 <= i < offers.len() && (#[trigger] offers[i]).sender == who;
            if i < before.len() {
                assert(before[i].sender == who);
            }
        }
    }
}

/// What a sound list without one of its offers holds, and that it is sound.
proof fn lemma_removed(offers: Seq<Offer>, i: int)
    requires
        spec_ordered(offers),
        0 <= i < offers.len(),
    ensures
        spec_ordered(offers.remove(i)),
        forall|offer: Offer| #[trigger]
            offers.remove(i).contains(offer) <==> offers.contains(offer) && offer != offers[i],
        forall|who: u64| #[trigger]
            spec_of(offers.remove(i), who) == spec_of(offers, who) - spec_one(
                offers[i].sender == who,
            ),
{
    let after = offers.remove(i);
    assert forall|offer: Offer| #[trigger]
        after.contains(offer) <==> offers.contains(offer) && offer != offers[i] by {
        if after.contains(offer) {
            let k = after.index_of(offer);
            let j = if k < i {
                k
            } else {
                k + 1
            };
            assert(offers[j] == offer);
            if offer == offers[i] {
                lemma_one_place(offers, i, j);
            }
        }
        if offers.contains(offer) && offer != offers[i] {
            let j = offers.index_of(offer);
            let k = if j < i {
                j
            } else {
                j - 1
            };
            assert(after[k] == offer);
        }
    }
    assert forall|who: u64| #[trigger]
        spec_of(after, who) == spec_of(offers, who) - spec_one(offers[i].sender == who) by {
        lemma_of_removed(offers, i, who);
    }
}

/// The offer with a key is one of the list, and is there if the key is.
proof fn lemma_offer(offers: Seq<Offer>, key: u64)
    ensures
        spec_offer(offers, key) matches Some(offer) ==> offer.key == key && offers.contains(offer),
        spec_offer(offers, key) is None ==> forall|i: int|
            0 <= i < offers.len() ==> (#[trigger] offers[i]).key != key,
        spec_ordered(offers) ==> forall|i: int|
            0 <= i < offers.len() && (#[trigger] offers[i]).key == key ==> spec_offer(offers, key)
                == Some(offers[i]),
    decreases offers.len(),
{
    if offers.len() > 0 {
        let before = offers.drop_last();
        lemma_offer(before, key);
        assert forall|i: int| 0 <= i < before.len() implies before[i] == #[trigger] offers[i] by {}
        if offers.last().key == key {
            assert(offers[offers.len() - 1] == offers.last());
        }
    }
}

/// HX-12. What a list holds without the offers that go.
proof fn lemma_without(offers: Seq<Offer>, gone: Gone)
    ensures
        forall|offer: Offer| #[trigger]
            spec_without(offers, gone).contains(offer) <==> offers.contains(offer) && !spec_goes(
                gone,
                offer,
            ),
        spec_without(offers, gone).len() <= offers.len(),
        forall|who: u64| #[trigger]
            spec_of(spec_without(offers, gone), who) <= spec_of(offers, who),
    decreases offers.len(),
{
    if offers.len() > 0 {
        let before = offers.drop_last();
        lemma_without(before, gone);
        assert(offers =~= before.push(offers.last()));
        lemma_pushed(spec_without(before, gone), offers.last());
    }
}

/// A list stays ordered without the offers that go.
proof fn lemma_without_ordered(offers: Seq<Offer>, gone: Gone)
    requires
        spec_ordered(offers),
    ensures
        spec_ordered(spec_without(offers, gone)),
    decreases offers.len(),
{
    if offers.len() > 0 {
        let before = offers.drop_last();
        let was = spec_without(before, gone);
        lemma_without_ordered(before, gone);
        lemma_without(before, gone);
        if !spec_goes(gone, offers.last()) {
            assert forall|i: int| 0 <= i < was.len() implies (#[trigger] was[i]).key
                < offers.last().key && !(was[i].room == offers.last().room && was[i].sender
                == offers.last().sender) by {
                assert(was.contains(was[i]));
            }
        }
    }
}

/// Where none goes, a list stays as it is.
proof fn lemma_without_none(offers: Seq<Offer>, gone: Gone)
    requires
        forall|i: int| 0 <= i < offers.len() ==> !spec_goes(gone, #[trigger] offers[i]),
    ensures
        spec_without(offers, gone) == offers,
    decreases offers.len(),
{
    if offers.len() > 0 {
        let before = offers.drop_last();
        lemma_without_none(before, gone);
    }
}

/// HX-7. Without a person's offer for a room, a list is without one place.
proof fn lemma_without_pair(offers: Seq<Offer>, i: int)
    requires
        spec_ordered(offers),
        0 <= i < offers.len(),
    ensures
        spec_without(offers, Gone::Pair(offers[i].room, offers[i].sender)) == offers.remove(i),
    decreases offers.len(),
{
    let gone = Gone::Pair(offers[i].room, offers[i].sender);
    let before = offers.drop_last();
    if i == offers.len() - 1 {
        lemma_without_none(before, gone);
    } else {
        lemma_without_pair(before, i);
    }
}

/// HX-8. What is sound stays so without the offers that go.
proof fn lemma_without_sound(m: OffersModel, gone: Gone)
    requires
        spec_sound(m),
    ensures
        spec_sound(OffersModel { next: m.next, offers: spec_without(m.offers, gone) }),
{
    let after = spec_without(m.offers, gone);
    lemma_without(m.offers, gone);
    lemma_without_ordered(m.offers, gone);
    assert forall|i: int| 0 <= i < after.len() implies (#[trigger] after[i]).key < m.next by {
        assert(after.contains(after[i]));
    }
}

/// HX-8. How many are a person's depends on the senders alone.
proof fn lemma_of_same_senders(a: Seq<Offer>, b: Seq<Offer>, who: u64)
    requires
        a.len() == b.len(),
        forall|i: int| 0 <= i < a.len() ==> (#[trigger] a[i]).sender == b[i].sender,
    ensures
        spec_of(a, who) == spec_of(b, who),
    decreases a.len(),
{
    if a.len() > 0 {
        lemma_of_same_senders(a.drop_last(), b.drop_last(), who);
    }
}

/// What is sound stays so where each offer stays the same but for its phase and
/// `known`.
proof fn lemma_same_offers_sound(m: OffersModel, after: Seq<Offer>)
    requires
        spec_sound(m),
        after.len() == m.offers.len(),
        forall|i: int| 0 <= i < after.len() ==> spec_same_offer(#[trigger] after[i], m.offers[i]),
    ensures
        spec_sound(OffersModel { next: m.next, offers: after }),
{
    assert forall|who: u64| #[trigger] spec_of(after, who) <= 128 by {
        lemma_of_same_senders(after, m.offers, who);
    }
}

/// What is sound stays so with an offer in another phase.
proof fn lemma_phased_sound(m: OffersModel, key: u64, phase: OfferPhase, declined: bool)
    requires
        spec_sound(m),
    ensures
        spec_sound(
            OffersModel { next: m.next, offers: spec_phased(m.offers, key, phase, declined) },
        ),
{
    lemma_same_offers_sound(m, spec_phased(m.offers, key, phase, declined));
}

/// HX-8. Which of two offers goes is an order: it goes one way at most, and what
/// goes sooner than another does so than one of any two between them.
proof fn lemma_sooner(offers: Seq<Offer>, a: Offer, b: Offer, c: Offer)
    ensures
        !(spec_goes_sooner(offers, a, b) && spec_goes_sooner(offers, b, a)),
        spec_goes_sooner(offers, a, c) ==> spec_goes_sooner(offers, a, b) || spec_goes_sooner(
            offers,
            b,
            c,
        ),
{
}

/// HX-8. What [`spec_to_go`] finds may go, and nothing goes sooner; and where it
/// finds none, none may go.
proof fn lemma_to_go(offers: Seq<Offer>, own: bool, n: int)
    requires
        0 <= n <= offers.len(),
    ensures
        spec_to_go(offers, own, n) matches Some(i) ==> {
            &&& 0 <= i < n
            &&& spec_may_go(offers, own, offers[i])
            &&& forall|j: int|
                0 <= j < n && spec_may_go(offers, own, #[trigger] offers[j]) ==> {
                    &&& !spec_goes_sooner(offers, offers[j], offers[i])
                    &&& j < i ==> spec_goes_sooner(offers, offers[i], offers[j])
                }
        },
        spec_to_go(offers, own, n) is None ==> forall|j: int|
            0 <= j < n ==> !spec_may_go(offers, own, #[trigger] offers[j]),
    decreases n,
{
    hide(spec_goes_sooner);
    hide(spec_may_go);
    if n > 0 {
        lemma_to_go(offers, own, n - 1);
        let last = offers[n - 1];
        lemma_sooner(offers, last, last, last);
        if spec_may_go(offers, own, last) {
            if let Some(i) = spec_to_go(offers, own, n - 1) {
                if spec_goes_sooner(offers, last, offers[i]) {
                    assert forall|j: int|
                        0 <= j < n && spec_may_go(offers, own, #[trigger] offers[j]) implies {
                        &&& !spec_goes_sooner(offers, offers[j], last)
                        &&& j < n - 1 ==> spec_goes_sooner(offers, last, offers[j])
                    } by {
                        lemma_sooner(offers, last, offers[j], offers[i]);
                    }
                }
            }
        }
    }
}

/// HX-8. The offers with the new one last, before one goes for it: `others` are
/// those that are left without the person's older one for the room.
spec fn spec_with_new(m: OffersModel, new: SavedOffer) -> Seq<Offer> {
    spec_without(m.offers, Gone::Pair(new.room, new.sender)).push(spec_new_offer(m, new))
}

/// HX-8. The new offer.
spec fn spec_new_offer(m: OffersModel, new: SavedOffer) -> Offer {
    Offer {
        key: m.next,
        room: new.room,
        sender: new.sender,
        bundle: new.bundle,
        known: new.known,
        phase: if new.dismissed {
            OfferPhase::Dismissed
        } else {
            OfferPhase::Waiting
        },
        declined: new.declined || spec_declined(m.offers, new.room, new.sender),
    }
}

/// HX-7, HX-8. The offers but the person's older one for the room, with the new
/// one last.
proof fn lemma_with_new(m: OffersModel, new: SavedOffer)
    requires
        spec_sound(m),
    ensures
        ({
            let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
            let all = spec_with_new(m, new);
            let had = spec_offers(m.offers, new.room, new.sender);
            &&& spec_sound(OffersModel { next: m.next, offers: others })
            &&& spec_ordered(all)
            &&& others.len() == m.offers.len() - spec_one(had)
            &&& !had ==> others == m.offers
            &&& forall|offer: Offer| #[trigger]
                others.contains(offer) <==> m.offers.contains(offer) && !(offer.room == new.room
                    && offer.sender == new.sender)
            &&& forall|offer: Offer| #[trigger]
                all.contains(offer) <==> others.contains(offer) || offer == spec_new_offer(m, new)
            &&& forall|who: u64| #[trigger]
                spec_of(others, who) == spec_of(m.offers, who) - spec_one(had && who == new.sender)
            &&& forall|who: u64| #[trigger]
                spec_of(all, who) == spec_of(others, who) + spec_one(who == new.sender)
        }),
{
    let gone = Gone::Pair(new.room, new.sender);
    let others = spec_without(m.offers, gone);
    let last = spec_new_offer(m, new);
    lemma_without(m.offers, gone);
    lemma_pushed(others, last);
    if spec_offers(m.offers, new.room, new.sender) {
        let i = choose|i: int|
            0 <= i < m.offers.len() && (#[trigger] m.offers[i]).room == new.room
                && m.offers[i].sender == new.sender;
        lemma_without_pair(m.offers, i);
        lemma_removed(m.offers, i);
    } else {
        lemma_without_none(m.offers, gone);
    }
}

/// HX-7 to HX-9. What is sound stays so once a bundle is remembered.
proof fn lemma_put_sound(m: OffersModel, new: SavedOffer)
    requires
        spec_sound(m),
    ensures
        spec_sound(spec_put(m, new)),
{
    let after = spec_put(m, new);
    if spec_has_bundle(m.offers, new.room, new.sender, new.bundle) {
        lemma_same_offers_sound(m, after.offers);
    } else if after.next != m.next {
        lemma_with_new(m, new);
        let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
        let all = spec_with_new(m, new);
        let own = spec_of(others, new.sender) >= MOST_SENDER_OFFERS;
        lemma_to_go(all, own, others.len() as int);
        if own || others.len() >= MOST_OFFERS {
            let i = spec_to_go(all, own, others.len() as int)->0;
            lemma_removed(all, i);
        } else {
            assert(after.offers == all);
        }
    } else {
        lemma_with_new(m, new);
    }
}

/// HX-8 a second time. What the rule and the words call the same: the reason to
/// hear from somebody, and who may go.
proof fn lemma_who_may_go(m: OffersModel, new: SavedOffer, own: bool)
    requires
        spec_sound(m),
        !spec_offers(m.offers, new.room, new.sender),
    ensures
        ({
            let (all, last) = (spec_with_new(m, new), spec_new_offer(m, new));
            &&& forall|who: u64| #[trigger]
                spec_has_reason(all, who) <==> spec_reason_in_words(m.offers, last, who)
            &&& forall|offer: Offer| #[trigger]
                spec_can_go(m.offers, last, own, offer) <==> m.offers.contains(offer)
                    && spec_may_go(all, own, offer)
        }),
{
    let (all, last) = (spec_with_new(m, new), spec_new_offer(m, new));
    lemma_with_new(m, new);
    assert forall|who: u64| #[trigger]
        spec_has_reason(all, who) <==> spec_reason_in_words(m.offers, last, who) by {
        if spec_has_reason(all, who) {
            let i = choose|i: int|
                0 <= i < all.len() && (#[trigger] all[i]).sender == who && all[i].known;
            if i < m.offers.len() {
                assert(m.offers.contains(m.offers[i]));
            }
        }
        if exists|offer: Offer| #[trigger]
            m.offers.contains(offer) && offer.sender == who && offer.known {
            let offer = choose|offer: Offer| #[trigger]
                m.offers.contains(offer) && offer.sender == who && offer.known;
            assert(all[m.offers.index_of(offer)] == offer);
        }
    }
    assert(all.last() == last);
}

/// HX-8 a second time. What [`spec_to_go`] finds passes the four sieves.
proof fn lemma_has_to_go(m: OffersModel, new: SavedOffer, own: bool, i: int)
    requires
        spec_sound(m),
        !spec_offers(m.offers, new.room, new.sender),
        spec_to_go(spec_with_new(m, new), own, m.offers.len() as int) == Some(i),
    ensures
        0 <= i < m.offers.len(),
        spec_has_to_go(m.offers, spec_new_offer(m, new), own, m.offers[i]),
{
    hide(spec_can_go);
    hide(spec_may_go);
    hide(spec_reason_in_words);
    hide(spec_has_reason);
    let (all, last) = (spec_with_new(m, new), spec_new_offer(m, new));
    lemma_with_new(m, new);
    lemma_who_may_go(m, new, own);
    lemma_to_go(all, own, m.offers.len() as int);
    let gone = m.offers[i];
    assert(all[i] == gone);
    assert(m.offers.contains(gone));
    assert(spec_ordered(m.offers));
    assert forall|other: Offer| #[trigger] spec_can_go(m.offers, last, own, other) implies {
        &&& !spec_goes_sooner(all, other, gone)
        &&& other.key < gone.key ==> spec_goes_sooner(all, gone, other)
        &&& spec_has_reason(all, other.sender) <==> spec_reason_in_words(
            m.offers,
            last,
            other.sender,
        )
        &&& spec_of(all, other.sender) == spec_of(m.offers, other.sender) + spec_one(
            other.sender == last.sender,
        )
    } by {
        let j = m.offers.index_of(other);
        assert(all[j] == other);
        if j > i {
            assert(m.offers[i].key < m.offers[j].key);
        }
    }
    assert(spec_has_reason(all, gone.sender) <==> spec_reason_in_words(
        m.offers,
        last,
        gone.sender,
    ));
    assert(spec_of(all, gone.sender) == spec_of(m.offers, gone.sender) + spec_one(
        gone.sender == last.sender,
    ));
    assert(spec_can_go(m.offers, last, own, gone));
}

/// HX-7, HX-8 a second time. What a bundle that is not remembered yet does, by
/// who is in the list after it.
proof fn lemma_new_in_words(m: OffersModel, new: SavedOffer)
    requires
        spec_sound(m),
        !spec_has_bundle(m.offers, new.room, new.sender, new.bundle),
    ensures
        spec_new_in_words(m, spec_new_offer(m, new), spec_put(m, new)),
{
    hide(spec_can_go);
    hide(spec_may_go);
    hide(spec_has_to_go);
    let last = spec_new_offer(m, new);
    let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
    let all = spec_with_new(m, new);
    let after = spec_put(m, new);
    let had = spec_offers(m.offers, new.room, new.sender);
    let own = spec_has_too_many(m.offers, last);
    let full = own || (!had && m.offers.len() == 512);
    lemma_with_new(m, new);
    assert(spec_of(others, new.sender) <= 128);
    assert(spec_of(m.offers, new.sender) <= 128);
    assert(own <==> spec_of(others, new.sender) >= MOST_SENDER_OFFERS);
    assert(full <==> own || others.len() >= MOST_OFFERS);
    assert(!m.offers.contains(last));
    if m.next < u64::MAX && full {
        lemma_who_may_go(m, new, own);
        lemma_to_go(all, own, m.offers.len() as int);
        match spec_to_go(all, own, m.offers.len() as int) {
            Some(i) => {
                lemma_has_to_go(m, new, own, i);
                lemma_removed(all, i);
                assert(after.offers == all.remove(i));
                assert(all[i] == m.offers[i]);
                assert(m.offers.contains(m.offers[i]));
                assert(spec_can_go(m.offers, last, own, m.offers[i]));
            },
            None => {
                assert(after.offers == m.offers);
                assert forall|offer: Offer| !#[trigger] spec_can_go(m.offers, last, own, offer) by {
                    if m.offers.contains(offer) {
                        assert(all[m.offers.index_of(offer)] == offer);
                    }
                }
            },
        }
    } else if m.next < u64::MAX {
        assert(after.offers == all);
    } else {
        assert(after.offers == others);
    }
}

/// HX-13. What fits is kept, and nothing goes for it.
proof fn lemma_fits(m: OffersModel, new: SavedOffer)
    requires
        spec_sound(m),
        !spec_offers(m.offers, new.room, new.sender),
        m.offers.len() < 512,
        spec_of(m.offers, new.sender) < 128,
        m.next < u64::MAX,
    ensures
        spec_put(m, new) == (OffersModel {
            next: (m.next + 1) as u64,
            offers: m.offers.push(spec_new_offer(m, new)),
        }),
{
    lemma_with_new(m, new);
}

/// Where an offer comes from that is there once a bundle was to be remembered:
/// it is the new one, or was there, in the same phase.
proof fn lemma_put_origin(m: OffersModel, new: SavedOffer, offer: Offer) -> (was: Offer)
    requires
        spec_sound(m),
        spec_put(m, new).offers.contains(offer),
    ensures
        ({
            ||| offer == spec_new_offer(m, new)
            ||| {
                &&& m.offers.contains(was)
                &&& spec_same_offer(was, offer)
                &&& was.phase == offer.phase
                &&& was.declined == offer.declined
                &&& was.room == new.room && was.sender == new.sender ==> was.bundle == new.bundle
            }
        }),
{
    let after = spec_put(m, new);
    if spec_has_bundle(m.offers, new.room, new.sender, new.bundle) {
        let i = after.offers.index_of(offer);
        assert(m.offers.contains(m.offers[i]));
        if m.offers[i].room == new.room && m.offers[i].sender == new.sender {
            assert(spec_ordered(m.offers));
        }
        m.offers[i]
    } else {
        lemma_with_new(m, new);
        let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
        let all = spec_with_new(m, new);
        let own = spec_of(others, new.sender) >= MOST_SENDER_OFFERS;
        if let Some(i) = spec_to_go(all, own, others.len() as int) {
            lemma_to_go(all, own, others.len() as int);
            lemma_removed(all, i);
        }
        offer
    }
}

/// HX-13. Whether an offer is one of a list that was written down.
spec fn spec_from_saved(saved: Seq<SavedOffer>, offer: Offer) -> bool {
    exists|j: int|
        {
            &&& 0 <= j < saved.len()
            &&& (#[trigger] saved[j]).room == offer.room
            &&& saved[j].sender == offer.sender
            &&& saved[j].bundle == offer.bundle
            &&& saved[j].dismissed <==> offer.phase == OfferPhase::Dismissed
        }
}

/// HX-13. Whether a list that was written down says that the user declined what
/// this person offered for this room.
spec fn spec_declined_in_saved(saved: Seq<SavedOffer>, room: u64, sender: u64) -> bool {
    exists|j: int|
        0 <= j < saved.len() && (#[trigger] saved[j]).room == room && saved[j].sender == sender
            && saved[j].declined
}

/// HX-13. What comes back of any list.
proof fn lemma_restored(saved: Seq<SavedOffer>, first: u64)
    ensures
        ({
            let m = spec_restored(saved, first);
            &&& spec_sound(m)
            &&& first <= m.next
            &&& forall|offer: Offer| #[trigger]
                m.offers.contains(offer) ==> {
                    &&& first <= offer.key
                    &&& offer.phase == OfferPhase::Waiting || offer.phase == OfferPhase::Dismissed
                    &&& spec_from_saved(saved, offer)
                    &&& offer.declined ==> spec_declined_in_saved(saved, offer.room, offer.sender)
                }
        }),
    decreases saved.len(),
{
    if saved.len() > 0 {
        let before = saved.drop_last();
        let (was, m) = (spec_restored(before, first), spec_restored(saved, first));
        lemma_restored(before, first);
        lemma_put_sound(was, saved.last());
        assert forall|offer: Offer| #[trigger] m.offers.contains(offer) implies {
            &&& first <= offer.key
            &&& offer.phase == OfferPhase::Waiting || offer.phase == OfferPhase::Dismissed
            &&& spec_from_saved(saved, offer)
            &&& offer.declined ==> spec_declined_in_saved(saved, offer.room, offer.sender)
        } by {
            let old_one = lemma_put_origin(was, saved.last(), offer);
            if offer == spec_new_offer(was, saved.last()) {
                assert(saved[saved.len() - 1] == saved.last());
                if spec_declined(was.offers, offer.room, offer.sender) {
                    let i = choose|i: int|
                        0 <= i < was.offers.len() && (#[trigger] was.offers[i]).room == offer.room
                            && was.offers[i].sender == offer.sender && was.offers[i].declined;
                    assert(was.offers.contains(was.offers[i]));
                    assert(spec_declined_in_saved(before, offer.room, offer.sender));
                }
            } else {
                assert(spec_from_saved(before, old_one));
            }
        }
    }
}

/// HX-13. A person has as many entries as offers.
proof fn lemma_saved_of(saved: Seq<SavedOffer>, offers: Seq<Offer>, who: u64)
    requires
        saved.len() == offers.len(),
        forall|i: int| 0 <= i < saved.len() ==> (#[trigger] saved[i]).sender == offers[i].sender,
    ensures
        spec_saved_of(saved, who) == spec_of(offers, who),
    decreases saved.len(),
{
    if saved.len() > 0 {
        let (s, o) = (saved.drop_last(), offers.drop_last());
        lemma_saved_of(s, o, who);
    }
}

/// HX-13. The offer that an entry of a list kyubi wrote comes back as.
spec fn spec_back(saved: SavedOffer, key: u64) -> Offer {
    Offer {
        key,
        room: saved.room,
        sender: saved.sender,
        bundle: saved.bundle,
        known: saved.known,
        phase: if saved.dismissed {
            OfferPhase::Dismissed
        } else {
            OfferPhase::Waiting
        },
        declined: saved.declined,
    }
}

/// HX-13. A list that kyubi wrote comes back whole and in its order.
proof fn lemma_as_written(saved: Seq<SavedOffer>, first: u64)
    requires
        spec_as_written(saved),
        first + saved.len() <= u64::MAX,
    ensures
        ({
            let m = spec_restored(saved, first);
            &&& m.next == first + saved.len()
            &&& m.offers.len() == saved.len()
            &&& forall|i: int|
                0 <= i < saved.len() ==> #[trigger] m.offers[i] == spec_back(
                    saved[i],
                    (first + i) as u64,
                )
        }),
    decreases saved.len(),
{
    if saved.len() > 0 {
        let (before, last) = (saved.drop_last(), saved.last());
        let m = spec_restored(before, first);
        assert forall|who: u64| #[trigger] spec_saved_of(before, who) <= 128 by {
            assert(spec_saved_of(saved, who) <= 128);
        }
        lemma_as_written(before, first);
        lemma_restored(before, first);
        lemma_saved_of(before, m.offers, last.sender);
        assert(spec_saved_of(saved, last.sender) <= 128);
        lemma_fits(m, last);
    }
}

/// HX-13. What is written down of sound offers is a list that kyubi may have
/// written.
proof fn lemma_saved_as_written(m: OffersModel)
    requires
        spec_sound(m),
    ensures
        spec_as_written(m.offers.map_values(|offer: Offer| spec_saved(offer))),
{
    let saved = m.offers.map_values(|offer: Offer| spec_saved(offer));
    assert forall|who: u64| #[trigger] spec_saved_of(saved, who) <= 128 by {
        lemma_saved_of(saved, m.offers, who);
    }
}

/// HX-12. What an ending does, by who is in the list after it.
proof fn lemma_without_in_words(m: OffersModel, gone: Gone, goes: spec_fn(Offer) -> bool)
    requires
        forall|offer: Offer| #[trigger] spec_goes(gone, offer) == goes(offer),
    ensures
        spec_only_these_went(
            m,
            OffersModel { next: m.next, offers: spec_without(m.offers, gone) },
            goes,
        ),
{
    lemma_without(m.offers, gone);
}

/// HX-7, HX-8. An arrival keeps the offers sound, and does what the words say.
proof fn lemma_arrived(m: OffersModel, room: u64, sender: u64, bundle: u64, facts: ArrivalFacts)
    requires
        spec_sound(m),
    ensures
        ({
            let after = spec_arrived(m, room, sender, bundle, facts);
            &&& spec_sound(after)
            &&& m.next <= after.next
            &&& spec_arrival_in_words(m, room, sender, bundle, facts, after)
        }),
{
    hide(spec_sound);
    hide(spec_new_in_words);
    hide(spec_only_these_went);
    let new = SavedOffer {
        room,
        sender,
        bundle,
        known: facts.known,
        dismissed: false,
        declined: false,
    };
    if spec_kept(sender, facts) {
        lemma_put_sound(m, new);
        if spec_has_bundle(m.offers, room, sender, bundle) {
            let i = choose|i: int|
                0 <= i < m.offers.len() && (#[trigger] m.offers[i]).room == room
                    && m.offers[i].sender == sender && m.offers[i].bundle == bundle;
            assert(m.offers.contains(m.offers[i]));
        } else {
            lemma_new_in_words(m, new);
            assert(spec_declined(m.offers, room, sender) <==> exists|offer: Offer| #[trigger]
                m.offers.contains(offer) && offer.room == room && offer.sender == sender
                    && offer.declined) by {
                if spec_declined(m.offers, room, sender) {
                    let i = choose|i: int|
                        0 <= i < m.offers.len() && (#[trigger] m.offers[i]).room == room
                            && m.offers[i].sender == sender && m.offers[i].declined;
                    assert(m.offers.contains(m.offers[i]));
                }
            }
            assert forall|offer: Offer|
                !(#[trigger] m.offers.contains(offer) && offer.room == room && offer.sender
                    == sender && offer.bundle == bundle) by {
                if m.offers.contains(offer) {
                    assert(m.offers[m.offers.index_of(offer)] == offer);
                }
            }
        }
    } else {
        lemma_without_sound(m, Gone::Pair(room, sender));
        lemma_without_in_words(
            m,
            Gone::Pair(room, sender),
            |o: Offer| o.room == room && o.sender == sender,
        );
    }
}

/// HX-10, HX-11. An offer in another phase, as the words have it: the one place
/// of its key is updated.
proof fn lemma_phased(offers: Seq<Offer>, i: int, phase: OfferPhase, declined: bool)
    requires
        spec_ordered(offers),
        0 <= i < offers.len(),
    ensures
        spec_phased(offers, offers[i].key, phase, declined) =~= offers.update(
            i,
            Offer { phase, declined, ..offers[i] },
        ),
{
}

/// HX-10. An approval does what the words say.
proof fn lemma_approved(m: OffersModel, key: u64, shown_as: KnownAs, now: OfferFacts)
    requires
        spec_sound(m),
    ensures
        ({
            let (after, action) = spec_approved(m, key, shown_as, now);
            &&& spec_sound(after)
            &&& m.next == after.next
            &&& spec_approval_in_words(m, key, shown_as, now, after, action)
        }),
{
    let action = spec_approved(m, key, shown_as, now).1;
    lemma_offer(m.offers, key);
    let waits = |i: int|
        {
            &&& 0 <= i < m.offers.len()
            &&& m.offers[i].key == key
            &&& m.offers[i].phase == OfferPhase::Waiting || m.offers[i].phase == OfferPhase::Failed
        };
    if let Some(offer) = spec_offer(m.offers, key) {
        let i = m.offers.index_of(offer);
        lemma_phased_sound(m, key, OfferPhase::Fetching, false);
        assert(waits(i) || action is Nothing);
    }
}

/// HX-11. The end of a fetch does what the words say.
proof fn lemma_ended(m: OffersModel, key: u64, end: FetchEnd)
    requires
        spec_sound(m),
    ensures
        ({
            let (after, action) = spec_ended(m, key, end);
            &&& spec_sound(after)
            &&& m.next == after.next
            &&& spec_end_in_words(m, key, end, after, action)
        }),
{
    lemma_offer(m.offers, key);
    if let Some(offer) = spec_offer(m.offers, key) {
        let i = m.offers.index_of(offer);
        let phase = if end is FailedForNow {
            OfferPhase::Failed
        } else {
            OfferPhase::Dismissed
        };
        lemma_phased(m.offers, i, phase, offer.declined);
        lemma_phased_sound(m, key, phase, offer.declined);
    }
}

/// HX-7 to HX-12. A step keeps the offers sound, and does what the words say.
proof fn lemma_step(m: OffersModel, input: OfferInput)
    requires
        spec_sound(m),
    ensures
        ({
            let (after, action) = spec_step(m, input);
            &&& spec_sound(after)
            &&& m.next <= after.next
            &&& spec_step_in_words(m, input, after, action)
            &&& action is Fetch ==> input is Approved
        }),
{
    hide(spec_sound);
    hide(spec_arrival_in_words);
    hide(spec_approval_in_words);
    hide(spec_end_in_words);
    hide(spec_only_these_went);
    match input {
        OfferInput::Arrived { room, sender, bundle, facts } => {
            lemma_arrived(m, room, sender, bundle, facts);
        },
        OfferInput::Approved { key, shown_as, now } => {
            lemma_approved(m, key, shown_as, now);
        },
        OfferInput::NotNow { key } => {
            lemma_phased_sound(m, key, OfferPhase::Dismissed, true);
        },
        OfferInput::Ended { key, end } => {
            lemma_ended(m, key, end);
        },
        OfferInput::InvitationAccepted { room, sender } => {
            lemma_without_sound(m, Gone::Pair(room, sender));
            lemma_without_in_words(
                m,
                Gone::Pair(room, sender),
                |o: Offer| o.room == room && o.sender == sender,
            );
        },
        OfferInput::Left { room } => {
            lemma_without_sound(m, Gone::Room(room));
            lemma_without_in_words(m, Gone::Room(room), |o: Offer| o.room == room);
        },
        OfferInput::Ignored { sender } => {
            lemma_without_sound(m, Gone::Sender(sender));
            lemma_without_in_words(m, Gone::Sender(sender), |o: Offer| o.sender == sender);
        },
    }
}

/// HX-20. Whether an offer is among those that are shown.
spec fn spec_is_shown(shown: Seq<ShownOffer>, offer: Offer) -> bool {
    exists|k: int| 0 <= k < shown.len() && (#[trigger] shown[k]).offer == offer
}

/// HX-20. Whether a shown offer is one of the room that may be there, with what
/// the facts say of the person.
spec fn spec_rightly_shown(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    one: ShownOffer,
) -> bool {
    &&& offers.contains(one.offer)
    &&& one.offer.room == room
    &&& !(one.offer.phase is Dismissed)
    &&& one.offer.phase is Fetching || one.known_as is Some
    &&& one.known_as == spec_shown_as(facts, one.offer.key)
}

/// HX-20. How many places there are.
spec fn spec_places_left(places: int) -> int {
    if places > 0 {
        places
    } else {
        0
    }
}

/// HX-20. How many of the offers that stand behind the others, or of the rest, have
/// a place for certain. None of the first does.
spec fn spec_held_in(offers: Seq<Offer>, room: u64, facts: Seq<FreshFacts>, behind: bool) -> nat {
    if behind {
        0
    } else {
        spec_held(offers, room, facts)
    }
}

/// HX-20. What the last offer of a list adds to what is shown.
proof fn lemma_shown_last(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
)
    requires
        offers.len() > 0,
    ensures
        ({
            let (before, last) = (offers.drop_last(), offers.last());
            let one = ShownOffer { offer: last, known_as: spec_shown_as(facts, last.key) };
            let shown = spec_shown_in(offers, room, facts, behind, places);
            if last.room != room || last.phase is Dismissed || spec_stands_behind(last) != behind
                || (!spec_holds_place(last, facts) && (one.known_as is None || places <= 0)) {
                shown == spec_shown_in(before, room, facts, behind, places)
            } else {
                shown == spec_shown_in(
                    before,
                    room,
                    facts,
                    behind,
                    if spec_holds_place(last, facts) {
                        places
                    } else {
                        places - 1
                    },
                ).push(one)
            }
        }),
        forall|offer: Offer| #[trigger]
            offers.contains(offer) <==> offers.drop_last().contains(offer) || offer
                == offers.last(),
{
    assert(offers =~= offers.drop_last().push(offers.last()));
}

/// HX-20. Each that is shown is rightly there, and they are in the list's order.
proof fn lemma_shown_rightly(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
)
    requires
        spec_ordered(offers),
    ensures
        ({
            let shown = spec_shown_in(offers, room, facts, behind, places);
            &&& forall|k: int|
                0 <= k < shown.len() ==> spec_rightly_shown(
                    offers,
                    room,
                    facts,
                    #[trigger] shown[k],
                ) && spec_stands_behind(shown[k].offer) == behind
            &&& forall|j: int, k: int|
                0 <= j < k < shown.len() ==> (#[trigger] shown[j]).offer.key < (
                #[trigger] shown[k]).offer.key
        }),
    decreases offers.len(),
{
    hide(spec_shown_in);
    if offers.len() > 0 {
        let (before, last) = (offers.drop_last(), offers.last());
        lemma_shown_last(offers, room, facts, behind, places);
        let left = if spec_holds_place(last, facts) {
            places
        } else {
            places - 1
        };
        lemma_shown_rightly(before, room, facts, behind, places);
        lemma_shown_rightly(before, room, facts, behind, left);
    } else {
        reveal(spec_shown_in);
    }
}

/// HX-20. What has its place for certain is shown, and of the others no more than
/// there are places.
proof fn lemma_shown_fetching(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
)
    ensures
        ({
            let shown = spec_shown_in(offers, room, facts, behind, places);
            let held = spec_held_in(offers, room, facts, behind);
            &&& !behind ==> forall|offer: Offer| #[trigger]
                offers.contains(offer) && offer.room == room && spec_holds_place(offer, facts)
                    ==> spec_is_shown(shown, offer)
            &&& held <= shown.len() <= held + spec_places_left(places)
            &&& shown.len() == held ==> forall|k: int|
                0 <= k < shown.len() ==> spec_holds_place((#[trigger] shown[k]).offer, facts)
        }),
    decreases offers.len(),
{
    hide(spec_shown_in);
    if offers.len() > 0 {
        let (before, last) = (offers.drop_last(), offers.last());
        let shown = spec_shown_in(offers, room, facts, behind, places);
        lemma_shown_last(offers, room, facts, behind, places);
        let left = if spec_holds_place(last, facts) {
            places
        } else {
            places - 1
        };
        lemma_shown_fetching(before, room, facts, behind, places);
        lemma_shown_fetching(before, room, facts, behind, left);
        assert forall|offer: Offer| #[trigger]
            offers.contains(offer) && offer.room == room && spec_holds_place(offer, facts)
                && !behind implies spec_is_shown(shown, offer) by {
            if offer == last {
                assert(shown[shown.len() - 1].offer == last);
            } else {
                lemma_still_shown(before, room, facts, behind, places, left, last, shown, offer);
            }
        }
    } else {
        reveal(spec_shown_in);
    }
}

/// HX-20. What was shown is, with one more behind it.
proof fn lemma_still_shown(
    before: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
    left: int,
    last: Offer,
    shown: Seq<ShownOffer>,
    offer: Offer,
)
    requires
        ({
            let same = spec_shown_in(before, room, facts, behind, places);
            let less = spec_shown_in(before, room, facts, behind, left);
            ||| shown == same && spec_is_shown(same, offer)
            ||| spec_is_shown(less, offer) && shown == less.push(
                ShownOffer { offer: last, known_as: spec_shown_as(facts, last.key) },
            )
        }),
    ensures
        spec_is_shown(shown, offer),
{
    let same = spec_shown_in(before, room, facts, behind, places);
    if !(shown == same && spec_is_shown(same, offer)) {
        let less = spec_shown_in(before, room, facts, behind, left);
        let k = choose|k: int| 0 <= k < less.len() && (#[trigger] less[k]).offer == offer;
        assert(shown[k] == less[k]);
    }
}

/// HX-20. One that could be shown is left out only where no place is left, for
/// others that are being fetched or newer.
proof fn lemma_left_out(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
    offer: Offer,
)
    requires
        spec_ordered(offers),
        offers.contains(offer),
        offer.room == room,
        !(offer.phase is Dismissed),
        spec_stands_behind(offer) == behind,
        spec_shown_as(facts, offer.key) is Some,
        !spec_is_shown(spec_shown_in(offers, room, facts, behind, places), offer),
    ensures
        ({
            let shown = spec_shown_in(offers, room, facts, behind, places);
            &&& shown.len() >= spec_held_in(offers, room, facts, behind) + spec_places_left(places)
            &&& forall|k: int|
                0 <= k < shown.len() ==> spec_holds_place((#[trigger] shown[k]).offer, facts)
                    || shown[k].offer.key > offer.key
        }),
    decreases offers.len(),
{
    hide(spec_shown_in);
    let (before, last) = (offers.drop_last(), offers.last());
    let shown = spec_shown_in(offers, room, facts, behind, places);
    lemma_shown_last(offers, room, facts, behind, places);
    let left = if spec_holds_place(last, facts) {
        places
    } else {
        places - 1
    };
    if offer == last {
        // It would be shown if there were a place, so all have theirs for certain.
        if shown.len() > 0 {
            assert(shown[shown.len() - 1].offer == shown.last().offer);
        }
        lemma_shown_fetching(before, room, facts, behind, places);
    } else {
        let i = before.index_of(offer);
        assert(offers[i].key < offers[offers.len() - 1].key);
        if spec_is_shown(spec_shown_in(before, room, facts, behind, places), offer) && shown
            == spec_shown_in(before, room, facts, behind, places) {
            assert(false);
        } else if shown == spec_shown_in(before, room, facts, behind, places) {
            lemma_left_out(before, room, facts, behind, places, offer);
        } else {
            if spec_is_shown(spec_shown_in(before, room, facts, behind, left), offer) {
                lemma_still_shown(before, room, facts, behind, places, left, last, shown, offer);
            }
            lemma_left_out(before, room, facts, behind, left, offer);
        }
    }
}

/// HX-20. What the facts say of a person is what one of them says.
proof fn lemma_shown_as(facts: Seq<FreshFacts>, key: u64)
    ensures
        spec_shown_as(facts, key) matches Some(known_as) ==> exists|f: int|
            0 <= f < facts.len() && (#[trigger] facts[f]).key == key && spec_judged(facts[f].now)
                == Ok::<KnownAs, OfferRefusal>(known_as),
    decreases facts.len(),
{
    if facts.len() > 0 {
        let before = facts.drop_last();
        lemma_shown_as(before, key);
        if facts.last().key == key {
            assert(facts[facts.len() - 1] == facts.last());
        } else if let Some(known_as) = spec_shown_as(before, key) {
            let f = choose|f: int|
                0 <= f < before.len() && (#[trigger] before[f]).key == key && spec_judged(
                    before[f].now,
                ) == Ok::<KnownAs, OfferRefusal>(known_as);
            assert(facts[f] == before[f]);
        }
    }
}

/// HX-20. What is shown is what the words say.
proof fn lemma_shown_in_words(offers: Seq<Offer>, room: u64, facts: Seq<FreshFacts>)
    requires
        spec_ordered(offers),
    ensures
        spec_shown_in_words(offers, room, facts, spec_shown(offers, room, facts)),
{
    hide(spec_shown_in);
    hide(spec_shown_as);
    hide(spec_judged);
    let shown = spec_shown(offers, room, facts);
    let places = MOST_SHOWN - spec_held(offers, room, facts);
    let first = spec_shown_in(offers, room, facts, false, places);
    let left = MOST_SHOWN - first.len();
    let rest = spec_shown_in(offers, room, facts, true, left);
    lemma_shown_rightly(offers, room, facts, false, places);
    lemma_shown_rightly(offers, room, facts, true, left);
    lemma_shown_fetching(offers, room, facts, false, places);
    lemma_shown_fetching(offers, room, facts, true, left);
    assert forall|k: int| 0 <= k < shown.len() implies {
        &&& spec_rightly_shown(offers, room, facts, #[trigger] shown[k])
        &&& spec_stands_behind(shown[k].offer) <==> k >= first.len()
    } by {
        if k < first.len() {
            assert(shown[k] == first[k]);
        } else {
            assert(shown[k] == rest[k - first.len()]);
        }
    }
    assert forall|k: int| 0 <= k < shown.len() implies {
        let offer = (#[trigger] shown[k]).offer;
        &&& offers.contains(offer)
        &&& offer.room == room
        &&& offer.phase != OfferPhase::Dismissed
        &&& offer.phase != OfferPhase::Fetching ==> shown[k].known_as is Some
        &&& shown[k].known_as == spec_shown_as(facts, offer.key)
        &&& shown[k].known_as matches Some(known_as) ==> exists|f: int|
            0 <= f < facts.len() && (#[trigger] facts[f]).key == offer.key && spec_judged(
                facts[f].now,
            ) == Ok::<KnownAs, OfferRefusal>(known_as)
    } by {
        lemma_shown_as(facts, shown[k].offer.key);
    }
    assert forall|j: int, k: int|
        0 <= j < k < shown.len() && spec_stands_behind(shown[j].offer) == spec_stands_behind(
            shown[k].offer,
        ) implies (#[trigger] shown[j]).offer.key < (#[trigger] shown[k]).offer.key by {
        if k < first.len() {
            assert(shown[j] == first[j] && shown[k] == first[k]);
        } else {
            assert(shown[j] == rest[j - first.len()] && shown[k] == rest[k - first.len()]);
        }
    }
    assert forall|offer: Offer|
        spec_is_shown(first, offer) || spec_is_shown(rest, offer) implies #[trigger] spec_is_shown(
        shown,
        offer,
    ) by {
        if spec_is_shown(first, offer) {
            let k = choose|k: int| 0 <= k < first.len() && (#[trigger] first[k]).offer == offer;
            assert(shown[k] == first[k]);
        } else {
            let k = choose|k: int| 0 <= k < rest.len() && (#[trigger] rest[k]).offer == offer;
            assert(shown[first.len() + k] == rest[k]);
        }
    }
    assert forall|offer: Offer| #[trigger]
        offers.contains(offer) && offer.room == room && spec_holds_place(
            offer,
            facts,
        ) implies spec_is_shown(shown, offer) by {
        assert(spec_is_shown(first, offer));
    }
    assert forall|offer: Offer| #[trigger]
        offers.contains(offer) && offer.room == room && offer.phase != OfferPhase::Dismissed
            && spec_shown_as(facts, offer.key) is Some && !spec_is_shown(shown, offer) implies {
        &&& shown.len() >= 4
        &&& forall|k: int|
            0 <= k < shown.len() ==> {
                let other = (#[trigger] shown[k]).offer;
                ||| spec_holds_place(other, facts)
                ||| spec_stands_behind(offer) && !spec_stands_behind(other)
                ||| spec_stands_behind(offer) == spec_stands_behind(other) && other.key > offer.key
            }
    } by {
        let behind = spec_stands_behind(offer);
        lemma_left_out(
            offers,
            room,
            facts,
            behind,
            if behind {
                left
            } else {
                places
            },
            offer,
        );
        assert forall|k: int| 0 <= k < shown.len() implies {
            let other = (#[trigger] shown[k]).offer;
            ||| spec_holds_place(other, facts)
            ||| spec_stands_behind(offer) && !spec_stands_behind(other)
            ||| spec_stands_behind(offer) == spec_stands_behind(other) && other.key > offer.key
        } by {
            if k < first.len() {
                assert(shown[k] == first[k]);
            } else {
                assert(shown[k] == rest[k - first.len()]);
            }
        }
    }
}

/// How the user knows the person of an offer by the facts given for it
/// ([`spec_shown_as`]).
fn shown_as(facts: &[FreshFacts], key: u64) -> (known_as: Option<KnownAs>)
    ensures
        known_as == spec_shown_as(facts@, key),
{
    let mut i = facts.len();
    assert(facts@.take(i as int) =~= facts@);
    while i > 0
        invariant
            i <= facts@.len(),
            spec_shown_as(facts@.take(i as int), key) == spec_shown_as(facts@, key),
        decreases i,
    {
        assert(facts@.take(i as int).drop_last() =~= facts@.take(i - 1));
        i -= 1;
        if facts[i].key == key {
            return offer_judged(facts[i].now).ok();
        }
    }
    None
}

/// How many offers of a room have a place for certain ([`spec_held`]).
fn count_held(offers: &[Offer], room: u64, facts: &[FreshFacts]) -> (count: usize)
    ensures
        count == spec_held(offers@, room, facts@),
        count <= offers@.len(),
{
    let mut count: usize = 0;
    let mut i: usize = 0;
    while i < offers.len()
        invariant
            i <= offers@.len(),
            count <= i,
            count == spec_held(offers@.take(i as int), room, facts@),
        decreases offers.len() - i,
    {
        assert(offers@.take(i + 1).drop_last() =~= offers@.take(i as int));
        let offer = offers[i];
        let fetching = matches!(offer.phase, OfferPhase::Fetching);
        let failed = matches!(offer.phase, OfferPhase::Failed);
        if offer.room == room && (fetching || (failed && shown_as(facts, offer.key).is_some())) {
            count += 1;
        }
        i += 1;
    }
    assert(offers@.take(i as int) =~= offers@);
    count
}

/// Those of the offers that are shown which stand behind the others, or those which
/// do not ([`spec_shown_in`]). `taken` is how many of the places are taken before
/// any goes to an offer that has none for certain.
fn shown_in(
    offers: &[Offer],
    room: u64,
    facts: &[FreshFacts],
    behind: bool,
    taken: usize,
) -> (shown: Vec<ShownOffer>)
    ensures
        shown@ == spec_shown_in(offers@, room, facts@, behind, MOST_SHOWN - taken),
{
    let mut shown: Vec<ShownOffer> = Vec::new();
    let mut taken = taken;
    let ghost all = spec_shown_in(offers@, room, facts@, behind, MOST_SHOWN - taken);
    let mut i = offers.len();
    proof {
        assert(offers@.take(i as int) =~= offers@);
    }
    while i > 0
        invariant
            i <= offers@.len(),
            all == spec_shown_in(offers@.take(i as int), room, facts@, behind, MOST_SHOWN - taken)
                + shown@,
        decreases i,
    {
        let ghost here = offers@.take(i as int);
        assert(here.drop_last() =~= offers@.take(i - 1));
        i -= 1;
        let offer = offers[i];
        if (matches!(offer.phase, OfferPhase::Waiting) && offer.declined) == behind {
            // One that is being fetched has its place, and so has one that failed for
            // now where the facts allow it.
            let certain = matches!(offer.phase, OfferPhase::Fetching | OfferPhase::Failed);
            if let Some(one) = shown_offer(offer, room, facts, certain || taken < MOST_SHOWN) {
                if !certain {
                    taken += 1;
                }
                shown.insert(0, one);
            }
        }
    }
    assert(all =~= shown@);
    shown
}

/// HX-20. An offer as the room shows it, if it does. `place` is whether one is
/// left for an offer that is not being fetched.
fn shown_offer(offer: Offer, room: u64, facts: &[FreshFacts], place: bool) -> (shown: Option<
    ShownOffer,
>)
    ensures
        ({
            let known_as = spec_shown_as(facts@, offer.key);
            shown == if offer.room == room && !(offer.phase is Dismissed) && (
            offer.phase is Fetching || (known_as is Some && place)) {
                Some(ShownOffer { offer, known_as })
            } else {
                None
            }
        }),
{
    if offer.room != room || matches!(offer.phase, OfferPhase::Dismissed) {
        return None;
    }
    let known_as = shown_as(facts, offer.key);
    if matches!(offer.phase, OfferPhase::Fetching) || (known_as.is_some() && place) {
        Some(ShownOffer { offer, known_as })
    } else {
        None
    }
}

/// One step more of a run.
proof fn lemma_run_one_more(m: OffersModel, inputs: Seq<OfferInput>, n: int)
    requires
        0 <= n < inputs.len(),
    ensures
        spec_run(m, inputs.take(n + 1)) == spec_step(spec_run(m, inputs.take(n)), inputs[n]).0,
{
    assert(inputs.take(n + 1).drop_last() =~= inputs.take(n));
}

/// HX-8, HX-9. The offers are sound over any run, and the counter never goes
/// back.
proof fn lemma_run_sound(m: OffersModel, inputs: Seq<OfferInput>, i: int, j: int)
    requires
        spec_sound(m),
        0 <= i <= j <= inputs.len(),
    ensures
        spec_sound(spec_run(m, inputs.take(j))),
        spec_run(m, inputs.take(i)).next <= spec_run(m, inputs.take(j)).next,
    decreases j,
{
    hide(spec_sound);
    if j > 0 {
        lemma_run_sound(
            m,
            inputs,
            if i < j {
                i
            } else {
                j - 1
            },
            j - 1,
        );
        lemma_run_one_more(m, inputs, j - 1);
        lemma_step(spec_run(m, inputs.take(j - 1)), inputs[j - 1]);
    }
}

/// HX-10, HX-15. Whether an input is an approval that starts the fetch of an
/// offer.
spec fn spec_starts(m: OffersModel, input: OfferInput, offer: Offer) -> bool {
    &&& input matches OfferInput::Approved { key, shown_as, now } && key == offer.key && (
    spec_judged(now) matches Ok(known_as) && spec_sureness(known_as) >= spec_sureness(shown_as))
    &&& spec_step(m, input).1 == (OfferAction::Fetch {
        key: offer.key,
        room: offer.room,
        sender: offer.sender,
        bundle: offer.bundle,
    })
}

/// HX-9 to HX-11, HX-15. Where an offer comes from that is there after a step:
/// it is new and waits, or was there under its key; and what the step may have
/// done to its phase.
proof fn lemma_origin(m: OffersModel, input: OfferInput, offer: Offer) -> (was: Offer)
    requires
        spec_sound(m),
        spec_step(m, input).0.offers.contains(offer),
    ensures
        offer.key >= m.next ==> offer.phase is Waiting,
        offer.key < m.next ==> {
            &&& m.offers.contains(was)
            &&& spec_same_offer(was, offer)
            &&& was.phase is Dismissed ==> offer.phase is Dismissed
            &&& was.phase is Fetching && !(offer.phase is Fetching) && !(offer.phase is Dismissed)
                ==> input == (OfferInput::Ended { key: offer.key, end: FetchEnd::FailedForNow })
            &&& offer.phase is Fetching ==> spec_starts(m, input, offer) || (was.phase is Fetching
                && !spec_takes_back(input, offer))
        },
{
    let after = spec_step(m, input).0;
    let i = after.offers.index_of(offer);
    match input {
        OfferInput::Arrived { room, sender, bundle, facts } => {
            if spec_kept(sender, facts) {
                let new = SavedOffer {
                    room,
                    sender,
                    bundle,
                    known: facts.known,
                    dismissed: false,
                    declined: false,
                };
                let was = lemma_put_origin(m, new, offer);
                was
            } else {
                lemma_without(m.offers, Gone::Pair(room, sender));
                offer
            }
        },
        OfferInput::Approved { key, .. } | OfferInput::Ended { key, .. } => {
            lemma_offer(m.offers, key);
            m.offers[i]
        },
        OfferInput::NotNow { key } => { m.offers[i] },
        OfferInput::InvitationAccepted { room, sender } => {
            lemma_without(m.offers, Gone::Pair(room, sender));
            offer
        },
        OfferInput::Left { room } => {
            lemma_without(m.offers, Gone::Room(room));
            offer
        },
        OfferInput::Ignored { sender } => {
            lemma_without(m.offers, Gone::Sender(sender));
            offer
        },
    }
}

/// HX-9, HX-11. Over any run, an offer whose key was given out by a moment was
/// there at that moment, and is dismissed if it was then.
proof fn lemma_was_there(m: OffersModel, inputs: Seq<OfferInput>, i: int, j: int, b: Offer) -> (a:
    Offer)
    requires
        spec_sound(m),
        0 <= i <= j <= inputs.len(),
        spec_run(m, inputs.take(j)).offers.contains(b),
        b.key < spec_run(m, inputs.take(i)).next,
    ensures
        spec_run(m, inputs.take(i)).offers.contains(a),
        spec_same_offer(a, b),
        a.phase is Dismissed ==> b.phase is Dismissed,
    decreases j,
{
    hide(spec_sound);
    hide(spec_step);
    if i == j {
        b
    } else {
        lemma_run_sound(m, inputs, i, j - 1);
        lemma_run_one_more(m, inputs, j - 1);
        let was = lemma_origin(spec_run(m, inputs.take(j - 1)), inputs[j - 1], b);
        lemma_was_there(m, inputs, i, j - 1, was)
    }
}

/// A key names one offer of a sound list.
proof fn lemma_one_offer(m: OffersModel, a: Offer, b: Offer)
    requires
        spec_sound(m),
        m.offers.contains(a),
        m.offers.contains(b),
        a.key == b.key,
    ensures
        a == b,
        a.key < m.next,
{
}

/// HX-10. Between a moment at which an offer is being fetched and one at which it
/// waits, its fetch ended in a way that can pass.
proof fn lemma_ended_between(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    i: int,
    j: int,
    a: Offer,
    b: Offer,
) -> (k: int)
    requires
        spec_sound(m),
        0 <= i <= j <= inputs.len(),
        spec_run(m, inputs.take(i)).offers.contains(a),
        spec_run(m, inputs.take(j)).offers.contains(b),
        a.key == b.key,
        a.phase is Fetching,
        b.phase is Waiting || b.phase is Failed,
    ensures
        i <= k < j,
        inputs[k] == (OfferInput::Ended { key: a.key, end: FetchEnd::FailedForNow }),
    decreases j,
{
    hide(spec_sound);
    hide(spec_step);
    lemma_run_sound(m, inputs, i, i);
    lemma_one_offer(spec_run(m, inputs.take(i)), a, a);
    if i == j {
        lemma_one_offer(spec_run(m, inputs.take(i)), a, b);
        i
    } else {
        lemma_run_sound(m, inputs, i, j - 1);
        lemma_run_one_more(m, inputs, j - 1);
        let was = lemma_origin(spec_run(m, inputs.take(j - 1)), inputs[j - 1], b);
        if was.phase is Fetching {
            j - 1
        } else {
            lemma_ended_between(m, inputs, i, j - 1, a, was)
        }
    }
}

/// HX-10. What an approval that fetches finds and leaves.
proof fn lemma_fetch_starts(m: OffersModel, input: OfferInput) -> (offers: (Offer, Offer))
    requires
        spec_sound(m),
        spec_step(m, input).1 is Fetch,
    ensures
        m.offers.contains(offers.0),
        offers.0.key == spec_step(m, input).1->Fetch_key,
        offers.0.phase is Waiting || offers.0.phase is Failed,
        spec_step(m, input).0.offers.contains(offers.1),
        offers.1.key == offers.0.key,
        offers.1.phase is Fetching,
{
    let key = input->Approved_key;
    lemma_offer(m.offers, key);
    let offer = spec_offer(m.offers, key)->0;
    let i = m.offers.index_of(offer);
    let after = spec_step(m, input).0;
    (offer, after.offers[i])
}

/// HX-15. Over any run from offers of which none is being fetched, one that is
/// had its approval, and nothing since took it back.
proof fn lemma_approved_before(m: OffersModel, inputs: Seq<OfferInput>, n: int, offer: Offer) -> (i:
    int)
    requires
        spec_sound(m),
        forall|i: int| 0 <= i < m.offers.len() ==> !((#[trigger] m.offers[i]).phase is Fetching),
        0 <= n <= inputs.len(),
        spec_run(m, inputs.take(n)).offers.contains(offer),
        offer.phase is Fetching,
    ensures
        0 <= i < n,
        spec_starts(spec_run(m, inputs.take(i)), inputs[i], offer),
        forall|k: int| i < k < n ==> !spec_takes_back(#[trigger] inputs[k], offer),
    decreases n,
{
    hide(spec_sound);
    hide(spec_step);
    hide(spec_takes_back);
    if n == 0 {
        assert(m.offers[m.offers.index_of(offer)] == offer);
        0
    } else {
        lemma_run_sound(m, inputs, n - 1, n - 1);
        lemma_run_one_more(m, inputs, n - 1);
        let before = spec_run(m, inputs.take(n - 1));
        let was = lemma_origin(before, inputs[n - 1], offer);
        if spec_starts(before, inputs[n - 1], offer) {
            n - 1
        } else {
            let i = lemma_approved_before(m, inputs, n - 1, was);
            assert forall|k: int| i < k < n implies !spec_takes_back(
                #[trigger] inputs[k],
                offer,
            ) by {
                lemma_takes_back_alike(inputs[k], was, offer);
            }
            i
        }
    }
}

/// HX-15. What takes an offer back is a matter of what stays the same of it.
proof fn lemma_takes_back_alike(input: OfferInput, a: Offer, b: Offer)
    requires
        spec_same_offer(a, b),
    ensures
        spec_takes_back(input, a) == spec_takes_back(input, b),
{
}

/// HX-8. An offer of somebody else that an arrival takes had to go for the new
/// one, in a list that was full.
proof fn lemma_lost(
    m: OffersModel,
    room: u64,
    sender: u64,
    bundle: u64,
    facts: ArrivalFacts,
    lost: Offer,
)
    requires
        spec_sound(m),
        m.offers.contains(lost),
        lost.sender != sender,
        !spec_arrived(m, room, sender, bundle, facts).offers.contains(lost),
    ensures
        m.offers.len() == 512,
        !spec_offers(m.offers, room, sender),
        spec_has_to_go(
            m.offers,
            spec_new_offer(
                m,
                SavedOffer {
                    room,
                    sender,
                    bundle,
                    known: facts.known,
                    dismissed: false,
                    declined: false,
                },
            ),
            false,
            lost,
        ),
{
    let new = SavedOffer {
        room,
        sender,
        bundle,
        known: facts.known,
        dismissed: false,
        declined: false,
    };
    let after = spec_arrived(m, room, sender, bundle, facts);
    lemma_without(m.offers, Gone::Pair(room, sender));
    if spec_kept(sender, facts) {
        if spec_has_bundle(m.offers, room, sender, bundle) {
            let i = m.offers.index_of(lost);
            assert(after.offers[i] == lost);
        } else {
            lemma_new_in_words(m, new);
        }
    }
}

/// HX-8. The reason to hear from somebody, among the offers that are there.
proof fn lemma_reason(offers: Seq<Offer>, new: Offer, who: u64)
    ensures
        spec_reason_in_words(offers, new, who) <==> (new.sender == who && new.known)
            || spec_has_reason(offers, who),
{
    if spec_has_reason(offers, who) {
        let i = choose|i: int|
            0 <= i < offers.len() && (#[trigger] offers[i]).sender == who && offers[i].known;
        assert(offers.contains(offers[i]));
    }
    if exists|offer: Offer| #[trigger]
        offers.contains(offer) && offer.sender == who && offer.known {
        let offer = choose|offer: Offer| #[trigger]
            offers.contains(offer) && offer.sender == who && offer.known;
        assert(offers[offers.index_of(offer)] == offer);
    }
}

/// HX-20. A hidden offer changes nothing, however many places there are.
proof fn lemma_hidden(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    behind: bool,
    places: int,
    i: int,
)
    requires
        0 <= i < offers.len(),
        offers[i].phase != OfferPhase::Fetching,
        spec_shown_as(facts, offers[i].key) is None || offers[i].phase == OfferPhase::Dismissed,
    ensures
        spec_held(offers.remove(i), room, facts) == spec_held(offers, room, facts),
        spec_shown_in(offers.remove(i), room, facts, behind, places) == spec_shown_in(
            offers,
            room,
            facts,
            behind,
            places,
        ),
    decreases offers.len(),
{
    let (before, after) = (offers.drop_last(), offers.remove(i));
    if i == offers.len() - 1 {
        assert(after =~= before);
    } else {
        assert(after.drop_last() =~= before.remove(i));
        lemma_hidden(before, room, facts, behind, places, i);
        lemma_hidden(before, room, facts, behind, places - 1, i);
    }
}

/// HX-7, HX-8. Among few offers there is a place for any bundle that is not
/// remembered yet.
proof fn lemma_put_few(m: OffersModel, new: SavedOffer)
    requires
        !spec_has_bundle(m.offers, new.room, new.sender, new.bundle),
        m.offers.len() < 128,
        m.next < u64::MAX,
    ensures
        spec_put(m, new) == (OffersModel {
            next: (m.next + 1) as u64,
            offers: spec_without(m.offers, Gone::Pair(new.room, new.sender)).push(
                spec_new_offer(m, new),
            ),
        }),
{
    let others = spec_without(m.offers, Gone::Pair(new.room, new.sender));
    lemma_without(m.offers, Gone::Pair(new.room, new.sender));
    lemma_of(others, new.sender);
}

/// HX-7. The first bundle of all.
proof fn lemma_put_first(next: u64, new: SavedOffer)
    requires
        next < u64::MAX,
    ensures
        spec_put(OffersModel { next, offers: Seq::empty() }, new) == (OffersModel {
            next: (next + 1) as u64,
            offers: seq![spec_new_offer(OffersModel { next, offers: Seq::empty() }, new)],
        }),
{
}

/// HX-7. A bundle of a person whose offer for the room is the only one there, and
/// what is left of it where the bundle is not kept.
proof fn lemma_put_second(next: u64, was: Offer, new: SavedOffer)
    requires
        next < u64::MAX,
        was.room == new.room,
        was.sender == new.sender,
    ensures
        ({
            let m = OffersModel { next, offers: seq![was] };
            &&& spec_put(m, new) == if was.bundle == new.bundle {
                OffersModel { next, offers: seq![Offer { known: was.known || new.known, ..was }] }
            } else {
                OffersModel { next: (next + 1) as u64, offers: seq![spec_new_offer(m, new)] }
            }
            &&& spec_without(m.offers, Gone::Pair(new.room, new.sender)) == Seq::<Offer>::empty()
        }),
{
    let m = OffersModel { next, offers: seq![was] };
    reveal_with_fuel(spec_without, 2);
    if was.bundle == new.bundle {
        assert(spec_put(m, new).offers =~= seq![Offer { known: was.known || new.known, ..was }]);
    }
}

/// HX-8. The offers of the worked example, before the new one.
spec fn spec_five(z: OfferPhase, y: OfferPhase, a: OfferPhase, b: OfferPhase, c: OfferPhase) -> Seq<
    Offer,
> {
    let offer = |key: u64, sender: u64, phase: OfferPhase|
        Offer {
            key,
            room: key,
            sender,
            bundle: key,
            known: sender == 5,
            phase,
            declined: phase is Dismissed,
        };
    seq![offer(0, 5, z), offer(1, 4, y), offer(2, 3, a), offer(3, 3, b), offer(4, 5, c)]
}

/// HX-8. How many of the five each person has.
proof fn lemma_of_five(z: OfferPhase, y: OfferPhase, a: OfferPhase, b: OfferPhase, c: OfferPhase)
    ensures
        forall|who: u64| #[trigger]
            spec_of(spec_five(z, y, a, b, c), who) == if who == 3 || who == 5 {
                2
            } else {
                spec_one(who == 4)
            },
{
    assert forall|who: u64| #[trigger]
        spec_of(spec_five(z, y, a, b, c), who) == if who == 3 || who == 5 {
            2
        } else {
            spec_one(who == 4)
        } by {
        reveal_with_fuel(spec_of, 6);
    }
}

/// HX-8. Which of the five goes, by what each person has.
proof fn lemma_goes_of_five(
    z: OfferPhase,
    y: OfferPhase,
    a: OfferPhase,
    b: OfferPhase,
    c: OfferPhase,
    sender: u64,
    own: bool,
    goes: Option<int>,
)
    requires
        ({
            let (w, f, d) = (OfferPhase::Waiting, OfferPhase::Fetching, OfferPhase::Dismissed);
            let (at, by) = ((z, y, a, b, c), (sender, own, goes));
            ||| at == (w, w, w, w, w) && by == (6u64, false, Some(2int))
            ||| at == (w, w, w, d, w) && by == (6u64, false, Some(3int))
            ||| at == (w, d, w, w, w) && by == (6u64, false, Some(1int))
            ||| at == (w, w, w, w, d) && by == (6u64, false, Some(4int))
            ||| at == (d, d, w, w, w) && by == (6u64, false, Some(0int))
            ||| at == (w, d, w, w, d) && by == (5u64, false, Some(1int))
            ||| at == (w, w, f, w, w) && by == (6u64, false, Some(3int))
            ||| at == (w, w, f, f, w) && by == (6u64, false, Some(1int))
            ||| at == (w, w, w, w, w) && by == (4u64, false, Some(1int))
            ||| at == (w, w, w, w, w) && by == (5u64, false, Some(2int))
            ||| at == (w, w, w, w, w) && by == (5u64, true, Some(0int))
            ||| at == (w, d, w, w, d) && by == (5u64, true, Some(4int))
            ||| at == (f, d, w, w, w) && by == (5u64, true, Some(4int))
            ||| at == (w, d, f, f, w) && by == (3u64, true, None::<int>)
        }),
    ensures
        spec_to_go(
            spec_five(z, y, a, b, c).push(
                Offer {
                    key: 5,
                    room: 5,
                    sender,
                    bundle: 5,
                    known: sender == 5,
                    phase: OfferPhase::Waiting,
                    declined: false,
                },
            ),
            own,
            5,
        ) == goes,
{
    hide(spec_has_reason);
    let new = Offer {
        key: 5,
        room: 5,
        sender,
        bundle: 5,
        known: sender == 5,
        phase: OfferPhase::Waiting,
        declined: false,
    };
    let five = spec_five(z, y, a, b, c);
    let all = five.push(new);
    assert forall|who: u64| #[trigger]
        spec_of(all, who) == if who == 3 || who == 5 {
            2 + spec_one(who == sender)
        } else {
            spec_one(who == 4) + spec_one(who == sender)
        } by {
        lemma_pushed(five, new);
        lemma_of_five(z, y, a, b, c);
    }
    assert(all.last() == new);
    assert forall|who: u64| #[trigger] spec_has_reason(all, who) <==> who == 5 by {
        reveal(spec_has_reason);
        assert(all[0].sender == 5 && all[0].known);
    }
    // The five places, for the clauses of `lemma_to_go` to speak of.
    assert(all[0].key == 0 && all[1].key == 1 && all[2].key == 2 && all[3].key == 3 && all[4].key
        == 4);
    lemma_to_go(all, own, 5);
}

/// HX-8. Which of two offers of person 5 goes.
proof fn lemma_goes_of_two(second: OfferPhase, sender: u64, goes: Option<int>)
    requires
        ({
            let (w, d) = (OfferPhase::Waiting, OfferPhase::Dismissed);
            ||| (second, sender, goes) == (w, 5u64, Some(0int))
            ||| (second, sender, goes) == (w, 6u64, None::<int>)
            ||| (second, sender, goes) == (d, 6u64, Some(1int))
        }),
    ensures
        ({
            let offer = |key: u64, sender: u64, phase: OfferPhase|
                Offer {
                    key,
                    room: key,
                    sender,
                    bundle: key,
                    known: sender == 5,
                    phase,
                    declined: phase is Dismissed,
                };
            spec_to_go(
                seq![offer(0, 5, OfferPhase::Waiting), offer(4, 5, second)].push(
                    offer(5, sender, OfferPhase::Waiting),
                ),
                false,
                2,
            )
        }) == goes,
{
    let offer = |key: u64, sender: u64, phase: OfferPhase|
        Offer {
            key,
            room: key,
            sender,
            bundle: key,
            known: sender == 5,
            phase,
            declined: phase is Dismissed,
        };
    let new = offer(5, sender, OfferPhase::Waiting);
    let all = seq![offer(0, 5, OfferPhase::Waiting), offer(4, 5, second)].push(new);
    assert(all[0].sender == 5 && all[0].known);
    lemma_to_go(all, false, 2);
}

/// Decides whether an offer may be shown and approved, and how the user knows
/// who offers. [`Offers::shown`] and an approval judge by the same rule.
///
/// - HX-14: exactly when the sender is no account kyubi holds, the account and
///   the sender are both in the room, the sender is not ignored, the sender's
///   identity signed the device that sent it, and that identity did not change
///   after the user verified it. A person the user has not verified is told apart
///   from one they have, and one whose identity is another than kyubi first saw
///   from both.
/// - HX-19: the function has no precondition and never panics.
///
/// # Errors
///
/// The first [`OfferRefusal`] of its list that holds: the offer is not shown,
/// and an approval of it fetches nothing.
pub fn offer_judged(facts: OfferFacts) -> (judged: Result<KnownAs, OfferRefusal>)
    ensures
        judged == spec_judged(facts),
        // HX-14.
        judged is Ok <==> {
            &&& facts.whose == PartyKind::Other
            &&& facts.membership == Some(Membership::Joined)
            &&& facts.their_membership == Some(Membership::Joined)
            &&& !facts.ignored
            &&& facts.device == SenderDevice::Signed
            &&& facts.identity == PersonIdentity::Verified || facts.identity
                == PersonIdentity::NotVerified || facts.identity == PersonIdentity::Replaced
        },
        judged matches Ok(known_as) ==> match known_as {
            KnownAs::Replaced => facts.identity == PersonIdentity::Replaced,
            KnownAs::NotVerified => facts.identity == PersonIdentity::NotVerified,
            KnownAs::Verified => facts.identity == PersonIdentity::Verified,
        },
        // HX-14. The reason that is told holds, and those before it do not.
        judged matches Err(why) ==> {
            let other = facts.whose == PartyKind::Other;
            let both_here = facts.membership == Some(Membership::Joined) && facts.their_membership
                == Some(Membership::Joined);
            match why {
                OfferRefusal::OwnAccount => facts.whose == PartyKind::SameUser || facts.whose
                    == PartyKind::OwnAccount,
                OfferRefusal::AccountsNotRead => facts.whose == PartyKind::Unread,
                OfferRefusal::NotJoined => other && facts.membership != Some(Membership::Joined),
                OfferRefusal::SenderNotHere => other && facts.membership == Some(Membership::Joined)
                    && facts.their_membership != Some(Membership::Joined),
                OfferRefusal::Ignored => other && both_here && facts.ignored,
                OfferRefusal::DeviceUnknown => other && both_here && !facts.ignored && facts.device
                    == SenderDevice::Unknown,
                OfferRefusal::DeviceNotSigned => other && both_here && !facts.ignored && (
                facts.device == SenderDevice::NotSigned || (facts.device == SenderDevice::Signed
                    && facts.identity == PersonIdentity::Missing)),
                OfferRefusal::IdentityChanged => other && both_here && !facts.ignored
                    && facts.device == SenderDevice::Signed && facts.identity
                    == PersonIdentity::Changed,
            }
        },
{
    match facts.whose {
        PartyKind::SameUser | PartyKind::OwnAccount => return Err(OfferRefusal::OwnAccount),
        PartyKind::Unread => return Err(OfferRefusal::AccountsNotRead),
        PartyKind::Other => {},
    }
    if !matches!(facts.membership, Some(Membership::Joined)) {
        return Err(OfferRefusal::NotJoined);
    }
    if !matches!(facts.their_membership, Some(Membership::Joined)) {
        return Err(OfferRefusal::SenderNotHere);
    }
    if facts.ignored {
        return Err(OfferRefusal::Ignored);
    }
    match facts.device {
        SenderDevice::Unknown => return Err(OfferRefusal::DeviceUnknown),
        SenderDevice::NotSigned => return Err(OfferRefusal::DeviceNotSigned),
        SenderDevice::Signed => {},
    }
    if matches!(facts.identity, PersonIdentity::Missing) {
        return Err(OfferRefusal::DeviceNotSigned);
    }
    match known_as(facts.identity) {
        None => Err(OfferRefusal::IdentityChanged),
        Some(known_as) => Ok(known_as),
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
    read <= MOST_BUNDLE_BYTES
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
    hide(spec_has_session);
    hide(spec_taken_by);
    if keys.len() > MOST_BUNDLE_KEYS {
        return BundleAnswer::TooManyKeys;
    }
    let mut places: Vec<usize> = Vec::new();
    // The sessions of the usable keys before `i`. A set, since a look back at
    // each of 50,000 keys would take a billion steps.
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut i: usize = 0;
    assert forall|session: u64| !spec_has_session(keys@.take(0), session) by {
        reveal(spec_has_session);
    }
    while i < keys.len()
        invariant
            i <= keys.len(),
            btree_set_wf(&seen),
            forall|session: u64| #[trigger]
                seen@.contains(session) <==> spec_has_session(keys@.take(i as int), session),
            places@.map_values(|place: usize| place as int) == spec_places(keys@.take(i as int)),
        decreases keys.len() - i,
    {
        let key = keys[i];
        proof {
            lemma_one_more_key(keys@, i as int);
        }
        if key.for_room && !key.own_sender_key && !key.own_signing_key && seen.insert(key.session) {
            places.push(i);
        }
        i += 1;
    }
    proof {
        assert(keys@.take(i as int) =~= keys@);
        lemma_places(keys@);
        lemma_places_taken(keys@, places@);
        if places@.len() > 0 {
            assert(spec_usable(keys@[places@[0] as int]));
        }
    }
    if places.is_empty() {
        BundleAnswer::NothingUsable
    } else {
        BundleAnswer::Take(places)
    }
}

/// HX-17. What one more key does to the sessions and the places.
proof fn lemma_one_more_key(keys: Seq<BundledKey>, i: int)
    requires
        0 <= i < keys.len(),
    ensures
        forall|session: u64| #[trigger]
            spec_has_session(keys.take(i + 1), session) <==> spec_has_session(keys.take(i), session)
                || (spec_usable(keys[i]) && keys[i].session == session),
        spec_places(keys.take(i + 1)) == if spec_usable(keys[i]) && !spec_has_session(
            keys.take(i),
            keys[i].session,
        ) {
            spec_places(keys.take(i)).push(i)
        } else {
            spec_places(keys.take(i))
        },
{
    let (more, before) = (keys.take(i + 1), keys.take(i));
    assert(more.drop_last() =~= before);
    assert(more[i] == keys[i]);
}

/// HX-17. What the places are: those of usable keys, ascending, one of each
/// session.
proof fn lemma_places(keys: Seq<BundledKey>)
    ensures
        ({
            let places = spec_places(keys);
            &&& forall|k: int|
                0 <= k < places.len() ==> 0 <= (#[trigger] places[k]) < keys.len() && spec_usable(
                    keys[places[k]],
                )
            &&& forall|j: int, k: int|
                0 <= j < k < places.len() ==> (#[trigger] places[j]) < (#[trigger] places[k])
                    && keys[places[j]].session != keys[places[k]].session
        }),
    decreases keys.len(),
{
    if keys.len() > 0 {
        let before = keys.drop_last();
        let (was, places) = (spec_places(before), spec_places(keys));
        lemma_places(before);
        assert forall|k: int| 0 <= k < was.len() implies places[k] == #[trigger] was[k]
            && keys[was[k]] == before[was[k]] by {}
        assert forall|j: int, k: int| 0 <= j < k < places.len() implies (#[trigger] places[j]) < (
        #[trigger] places[k]) && keys[places[j]].session != keys[places[k]].session by {
            assert(places[j] == was[j]);
            if k < was.len() {
                assert(places[k] == was[k]);
            } else {
                assert(spec_usable(before[was[j]]));
            }
        }
    }
}

/// HX-17. The session of a usable key has a place, no later than the key's.
proof fn lemma_session_has_a_place(keys: Seq<BundledKey>, i: int) -> (k: int)
    requires
        0 <= i < keys.len(),
        spec_usable(keys[i]),
    ensures
        0 <= k < spec_places(keys).len(),
        spec_places(keys)[k] <= i,
        keys[spec_places(keys)[k]].session == keys[i].session,
    decreases keys.len(),
{
    let before = keys.drop_last();
    lemma_places(before);
    if i < keys.len() - 1 {
        lemma_session_has_a_place(before, i)
    } else if spec_has_session(before, keys[i].session) {
        let first = choose|k: int|
            0 <= k < before.len() && spec_usable(#[trigger] before[k]) && before[k].session
                == keys[i].session;
        lemma_session_has_a_place(before, first)
    } else {
        spec_places(before).len() as int
    }
}

/// HX-17. The same of the places as the shell gets them.
proof fn lemma_places_taken(keys: Seq<BundledKey>, taken: Seq<usize>)
    requires
        taken.map_values(|place: usize| place as int) == spec_places(keys),
    ensures
        taken.len() == spec_places(keys).len(),
        forall|k: int| 0 <= k < taken.len() ==> #[trigger] taken[k] == spec_places(keys)[k],
        forall|i: int|
            0 <= i < keys.len() && spec_usable(#[trigger] keys[i]) ==> taken.len() > 0
                && spec_taken_by(keys, taken, i),
{
    let places = spec_places(keys);
    let mapped = taken.map_values(|place: usize| place as int);
    assert(mapped.len() == taken.len());
    assert forall|k: int| 0 <= k < taken.len() implies #[trigger] taken[k] == places[k] by {
        assert(mapped[k] == taken[k]);
    }
    assert forall|i: int| 0 <= i < keys.len() && spec_usable(#[trigger] keys[i]) implies taken.len()
        > 0 && spec_taken_by(keys, taken, i) by {
        let k = lemma_session_has_a_place(keys, i);
        assert(taken[k] == places[k]);
    }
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
    let words = match (shared, own) {
        (false, _) => None,
        (true, true) => Some(SharedWords::SaysFromYou),
        (true, false) => Some(SharedWords::CannotTell),
    };
    let look = match (shield, shared) {
        (SdkShield::Red(_), _) => ShieldLook::Red,
        (SdkShield::Grey(_), _) | (SdkShield::Nothing, true) => ShieldLook::Grey,
        (SdkShield::Nothing, false) => ShieldLook::Nothing,
    };
    // The words on the sharer take the place of the general reason.
    let general = matches!(shield, SdkShield::Grey(ShieldCode::AuthenticityNotGuaranteed));
    let reason = match shield {
        SdkShield::Red(code) | SdkShield::Grey(code) => if general && shared {
            None
        } else {
            Some(code)
        },
        SdkShield::Nothing => None,
    };
    RowSays { look, reason, shared: words }
}

// ---------------------------------------------------------------------------
// The properties a second time: values, and runs.
// ---------------------------------------------------------------------------
/// The facts of a share that goes: somebody unverified in an encrypted room
/// with shared history, one key, and `--yes`.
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
        same_name: Some(false),
        yes: ShareYes::Skipped,
    }
}

/// HX-1, HX-2, HX-4 in values. A share that goes, and what one change of it
/// does.
proof fn lemma_hx1_shares_in_values()
    ensures
        ({
            let good = spec_a_good_share();
            let one = seq![TheirDevice { signed: true, blocked: false }];
            let go_as = |known_as: KnownAs|
                ShareModel::Go(SharePermitModel { room: 7, person: 3, known_as });
            let go = go_as(KnownAs::NotVerified);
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
            ) == go_as(KnownAs::Verified)
            &&& spec_share(good, Seq::empty()) == no(ShareRefusal::NoSignedDevice)
            &&& spec_share(good, seq![TheirDevice { signed: true, blocked: true }]) == no(
                ShareRefusal::DevicesBlocked,
            )
            &&& spec_share(ShareFacts { sessions: 0, ..good }, one) == no(ShareRefusal::NoKeys)
            &&& spec_share(ShareFacts { sessions: 0, more_in_backup: true, ..good }, one) == no(
                ShareRefusal::BackupNotRead,
            )
            &&& spec_share(
                ShareFacts { sessions: 0, more_in_backup: true, yes: ShareYes::NotAsked, ..good },
                one,
            ) is Ask
        }),
{
    reveal_with_fuel(spec_not_signed, 5);
    reveal_with_fuel(spec_blocked, 5);
}

/// HX-2 in values. What each yes is good for: a person not verified, one of whose
/// two devices they did not sign.
proof fn lemma_hx2_what_a_yes_covers_in_values()
    ensures
        ({
            let good = spec_a_good_share();
            let two = seq![
                TheirDevice { signed: true, blocked: false },
                TheirDevice { signed: false, blocked: false },
            ];
            let said = Mentions {
                room: 7,
                person: 3,
                not_signed: 1,
                blocked: 0,
                same_name: SameName::Nobody,
                not_verified: true,
                replaced: false,
            };
            let named = ShareFacts { same_name: Some(true), ..good };
            let unread = ShareFacts { same_name: None, ..good };
            let of_name = |same_name: SameName| Mentions { same_name, ..said };
            let replaced = ShareFacts { identity: PersonIdentity::Replaced, ..good };
            let gets = |facts: ShareFacts, yes: ShareYes|
                spec_share(ShareFacts { yes, ..facts }, two);
            &&& gets(good, ShareYes::NotAsked) == ShareModel::Ask(said)
            &&& gets(good, ShareYes::Skipped) is Go
            &&& gets(
                good,
                ShareYes::Answered(said),
            ) is Go
            // More devices are left out than the question said, or fewer.
            &&& gets(good, ShareYes::Answered(Mentions { not_signed: 0, ..said }))
                == ShareModel::Ask(said)
            &&& gets(
                good,
                ShareYes::Answered(Mentions { not_signed: 2, blocked: 1, ..said }),
            ) is Go
            // One more is unsigned and one fewer blocked: that was not said.
            &&& gets(good, ShareYes::Answered(Mentions { not_signed: 0, blocked: 1, ..said }))
                == ShareModel::Ask(
                said,
            )
            // Somebody verified is asked about as well.
            &&& gets(ShareFacts { identity: PersonIdentity::Verified, ..good }, ShareYes::NotAsked)
                == ShareModel::Ask(
                Mentions { not_verified: false, ..said },
            )
            // What skipping the question does not skip.
            &&& gets(named, ShareYes::Skipped) == ShareModel::Ask(of_name(SameName::Somebody))
            &&& gets(unread, ShareYes::Skipped) == ShareModel::Ask(of_name(SameName::NotRead))
            &&& gets(replaced, ShareYes::Skipped) == ShareModel::Ask(
                Mentions { replaced: true, ..said },
            )
            // What came up after the question.
            &&& gets(named, ShareYes::Answered(said)) is Ask
            &&& gets(unread, ShareYes::Answered(said)) is Ask
            &&& gets(replaced, ShareYes::Answered(said)) is Ask
            &&& gets(
                good,
                ShareYes::Answered(Mentions { not_verified: false, ..said }),
            ) is Ask
            // A yes to a question that could not say whether the name is another
            // member's: good for that and for a name nobody else has, and not once
            // somebody has it.
            &&& gets(unread, ShareYes::Answered(of_name(SameName::NotRead))) is Go
            &&& gets(good, ShareYes::Answered(of_name(SameName::NotRead))) is Go
            &&& gets(named, ShareYes::Answered(of_name(SameName::NotRead))) == ShareModel::Ask(
                of_name(SameName::Somebody),
            )
            &&& gets(
                unread,
                ShareYes::Answered(of_name(SameName::Somebody)),
            ) is Go
            // A yes about somebody else, or about another room.
            &&& gets(good, ShareYes::Answered(Mentions { person: 4, ..said })) == ShareModel::Ask(
                said,
            )
            &&& gets(good, ShareYes::Answered(Mentions { room: 8, ..said })) == ShareModel::Ask(
                said,
            )
            // And once it was said.
            &&& gets(named, ShareYes::Answered(of_name(SameName::Somebody))) is Go
            &&& gets(replaced, ShareYes::Answered(Mentions { replaced: true, ..said }))
                == ShareModel::Go(
                SharePermitModel { room: 7, person: 3, known_as: KnownAs::Replaced },
            )
            // Less to say than the question said.
            &&& gets(
                good,
                ShareYes::Answered(
                    Mentions { replaced: true, same_name: SameName::Somebody, ..said },
                ),
            ) is Go
        }),
{
    reveal_with_fuel(spec_not_signed, 5);
    reveal_with_fuel(spec_blocked, 5);
}

/// HX-2. A yes to the very question that is asked shares, where nothing changed
/// and there is a key: nobody is asked in a circle.
pub proof fn lemma_hx2_a_yes_to_this_question_shares(facts: ShareFacts, devices: Seq<TheirDevice>)
    requires
        facts.sessions > 0,
        devices.len() <= usize::MAX,
    ensures
        spec_share(facts, devices) matches ShareModel::Ask(mentions) ==> spec_share(
            ShareFacts { yes: ShareYes::Answered(mentions), ..facts },
            devices,
        ) is Go,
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
            let ask = ShareFacts { yes: ShareYes::NotAsked, ..spec_a_good_share() };
            let nothing = Mentions {
                room: 7,
                person: 3,
                not_signed: 0,
                blocked: 0,
                same_name: SameName::Nobody,
                not_verified: false,
                replaced: false,
            };
            let verified = ShareFacts { identity: PersonIdentity::Verified, ..ask };
            &&& spec_share(ask, four) == ShareModel::Ask(
                Mentions { not_signed: 2, blocked: 1, not_verified: true, ..nothing },
            )
            &&& spec_share(ShareFacts { identity: PersonIdentity::Replaced, ..ask }, four.take(1))
                == ShareModel::Ask(Mentions { not_verified: true, replaced: true, ..nothing })
            &&& spec_share(verified, four.take(1)) == ShareModel::Ask(nothing)
            &&& spec_share(ShareFacts { same_name: Some(true), ..verified }, four.take(1))
                == ShareModel::Ask(Mentions { same_name: SameName::Somebody, ..nothing })
            &&& spec_share(ShareFacts { same_name: None, ..verified }, four.take(1))
                == ShareModel::Ask(Mentions { same_name: SameName::NotRead, ..nothing })
            &&& spec_share(ShareFacts { room: 8, person: 4, ..verified }, four.take(1))
                == ShareModel::Ask(Mentions { room: 8, person: 4, ..nothing })
        }),
{
    reveal_with_fuel(spec_not_signed, 5);
    reveal_with_fuel(spec_blocked, 5);
}

/// HX-4, HX-5 in values. The permit names how the user knows the person when they
/// are judged, not how the question had it nor how good a yes would have been; and
/// what a device gets later follows from that name.
proof fn lemma_hx4_how_the_permit_knows_them_in_values()
    ensures
        ({
            let one = seq![TheirDevice { signed: true, blocked: false }];
            let said = |not_verified: bool, replaced: bool|
                ShareYes::Answered(
                    Mentions {
                        room: 7,
                        person: 3,
                        not_signed: 0,
                        blocked: 0,
                        same_name: SameName::Nobody,
                        not_verified,
                        replaced,
                    },
                );
            let gets = |identity: PersonIdentity, yes: ShareYes|
                spec_share(ShareFacts { identity, yes, ..spec_a_good_share() }, one);
            let go = |known_as: KnownAs|
                ShareModel::Go(SharePermitModel { room: 7, person: 3, known_as });
            let device = |yes_to: KnownAs, identity: PersonIdentity|
                spec_device_gets(yes_to, identity, SendTo::CrossSigned, one[0]);
            // The question said the identity is another one.
            &&& gets(PersonIdentity::Replaced, said(true, true)) == go(KnownAs::Replaced)
            &&& gets(PersonIdentity::NotVerified, said(true, true)) == go(KnownAs::NotVerified)
            &&& gets(PersonIdentity::Verified, said(true, true)) == go(
                KnownAs::Verified,
            )
            // It said that the person is not verified.
            &&& gets(PersonIdentity::NotVerified, said(true, false)) == go(KnownAs::NotVerified)
            &&& gets(PersonIdentity::Verified, said(true, false)) == go(
                KnownAs::Verified,
            )
            // It said nothing of either, or there was none.
            &&& gets(PersonIdentity::Verified, said(false, false)) == go(KnownAs::Verified)
            &&& gets(PersonIdentity::NotVerified, ShareYes::Skipped) == go(KnownAs::NotVerified)
            &&& gets(PersonIdentity::Verified, ShareYes::Skipped) == go(
                KnownAs::Verified,
            )
            // Known as well as at the judgement, or better.
            &&& device(KnownAs::Replaced, PersonIdentity::Replaced)
            &&& device(KnownAs::Replaced, PersonIdentity::NotVerified)
            &&& device(KnownAs::NotVerified, PersonIdentity::NotVerified)
            &&& device(KnownAs::NotVerified, PersonIdentity::Verified)
            &&& device(
                KnownAs::Verified,
                PersonIdentity::Verified,
            )
            // Known less well.
            &&& !device(KnownAs::NotVerified, PersonIdentity::Replaced)
            &&& !device(KnownAs::Verified, PersonIdentity::NotVerified)
            &&& !device(KnownAs::Verified, PersonIdentity::Replaced)
            &&& !device(KnownAs::Replaced, PersonIdentity::Changed)
            &&& !device(KnownAs::Replaced, PersonIdentity::Missing)
        }),
{
    reveal_with_fuel(spec_not_signed, 5);
    reveal_with_fuel(spec_blocked, 5);
}

/// HX-5. Where a share goes, some device gets the key; and a device that gets it
/// is one that the question does not count as left out.
pub proof fn lemma_hx5_a_share_reaches_a_device(facts: ShareFacts, devices: Seq<TheirDevice>)
    ensures
        spec_share(facts, devices) matches ShareModel::Go(permit) ==> exists|i: int|
            0 <= i < devices.len() && spec_device_gets(
                permit.known_as,
                facts.identity,
                facts.send_to,
                #[trigger] devices[i],
            ),
{
    lemma_counts(devices);
}

/// HX-7 in values. Room 7, person 3. The first bundle is remembered. The same
/// again changes nothing but a reason to hear from them, also where the user is
/// done with it; another one is a new offer under a new key. The inviter's is
/// the SDK's until the day is over, and another person's, or one after a clock
/// was set back, never is. One of an account kyubi holds, or of somebody
/// ignored, is not kept, and takes the older one away.
proof fn lemma_hx7_arrivals_in_values()
    ensures
        ({
            let start = OffersModel { next: 5, offers: Seq::empty() };
            let plain = ArrivalFacts {
                whose: PartyKind::Other,
                ignored: false,
                known: false,
                invite: None,
            };
            let known = ArrivalFacts { known: true, ..plain };
            let whose = |whose: PartyKind| ArrivalFacts { whose, ..plain };
            let invited = |by: u64, ms_ago: Option<u64>|
                ArrivalFacts { invite: Some(InviteTaken { by, ms_ago }), ..plain };
            let one = |key: u64, bundle: u64, known: bool, phase: OfferPhase|
                OffersModel {
                    next: (key + 1) as u64,
                    offers: seq![
                        Offer { key, room: 7, sender: 3, bundle, known, phase, declined: false },
                    ],
                };
            let taken = one(5, 20, false, OfferPhase::Waiting);
            let done = one(5, 20, false, OfferPhase::Dismissed);
            &&& spec_arrived(start, 7, 3, 20, plain) == taken
            &&& spec_arrived(start, 7, 3, 20, whose(PartyKind::Unread)) == taken
            &&& spec_arrived(taken, 7, 3, 20, plain) == taken
            &&& spec_arrived(taken, 7, 3, 20, known) == one(5, 20, true, OfferPhase::Waiting)
            &&& spec_arrived(done, 7, 3, 20, plain) == done
            &&& spec_arrived(done, 7, 3, 20, known) == one(5, 20, true, OfferPhase::Dismissed)
            &&& spec_arrived(done, 7, 3, 21, plain) == one(6, 21, false, OfferPhase::Waiting)
            &&& spec_arrived(taken, 7, 3, 21, known) == one(6, 21, true, OfferPhase::Waiting)
            &&& spec_arrived(start, 7, 3, 20, invited(3, Some(0))) == start
            &&& spec_arrived(start, 7, 3, 20, invited(3, Some(86_399_999))) == start
            &&& spec_arrived(start, 7, 3, 20, invited(3, Some(86_400_000))) == taken
            &&& spec_arrived(start, 7, 3, 20, invited(3, None)) == taken
            &&& spec_arrived(start, 7, 3, 20, invited(4, Some(0))) == taken
            &&& spec_arrived(start, 7, 3, 20, whose(PartyKind::SameUser)) == start
            &&& spec_arrived(start, 7, 3, 20, whose(PartyKind::OwnAccount)) == start
            &&& spec_arrived(start, 7, 3, 20, ArrivalFacts { ignored: true, ..plain }) == start
            &&& spec_arrived(taken, 7, 3, 20, whose(PartyKind::OwnAccount)) == OffersModel {
                next: 6,
                offers: Seq::empty(),
            }
        }),
{
    let one = |key: u64, bundle: u64, known: bool, phase: OfferPhase|
        Offer { key, room: 7, sender: 3, bundle, known, phase, declined: false };
    let new = |bundle: u64, known: bool|
        SavedOffer { room: 7, sender: 3, bundle, known, dismissed: false, declined: false };
    let taken = one(5, 20, false, OfferPhase::Waiting);
    let done = one(5, 20, false, OfferPhase::Dismissed);
    lemma_put_first(5, new(20, false));
    lemma_put_second(6, taken, new(20, false));
    lemma_put_second(6, taken, new(20, true));
    lemma_put_second(6, done, new(20, false));
    lemma_put_second(6, done, new(20, true));
    lemma_put_second(6, done, new(21, false));
    lemma_put_second(6, taken, new(21, true));
}

/// HX-8 in values. Persons 3 and 5 have two offers each and person 4 has one;
/// the account has reason to hear from person 5 alone. The last of each list is
/// the new one.
proof fn lemma_hx8_who_goes_in_values()
    ensures
        ({
            let offer = |key: u64, sender: u64, phase: OfferPhase|
                Offer {
                    key,
                    room: key,
                    sender,
                    bundle: key,
                    known: sender == 5,
                    phase,
                    declined: phase is Dismissed,
                };
            let there = |z: OfferPhase, y: OfferPhase, a: OfferPhase, b: OfferPhase, c: OfferPhase|
                seq![
                    offer(0, 5, z),
                    offer(1, 4, y),
                    offer(2, 3, a),
                    offer(3, 3, b),
                    offer(4, 5, c),
                ];
            let goes = |offers: Seq<Offer>, sender: u64, own: bool|
                spec_to_go(
                    offers.push(offer(5, sender, OfferPhase::Waiting)),
                    own,
                    offers.len() as int,
                );
            let w = OfferPhase::Waiting;
            let f = OfferPhase::Fetching;
            let d = OfferPhase::Dismissed;
            // The oldest of the stranger who has the most.
            &&& goes(there(w, w, w, w, w), 6, false) == Some(
                2int,
            )
            // What the user is done with goes first: a newer one, that of a person
            // who has fewer, and also a known person's for a stranger's.
            &&& goes(there(w, w, w, d, w), 6, false) == Some(3int)
            &&& goes(there(w, d, w, w, w), 6, false) == Some(1int)
            &&& goes(there(w, w, w, w, d), 6, false) == Some(
                4int,
            )
            // Of these the oldest, whoever has it and whoever sent the new one.
            &&& goes(there(d, d, w, w, w), 6, false) == Some(0int)
            &&& goes(there(w, d, w, w, d), 5, false) == Some(
                1int,
            )
            // Not one that is being fetched.
            &&& goes(there(w, w, f, w, w), 6, false) == Some(3int)
            &&& goes(there(w, w, f, f, w), 6, false) == Some(
                1int,
            )
            // The new one counts: person 4 has as many now, and the older offer.
            &&& goes(there(w, w, w, w, w), 4, false) == Some(
                1int,
            )
            // Person 5 loses one that the user is not done with only where no
            // stranger's may go, and only to somebody the account has reason to
            // hear from.
            &&& goes(there(w, w, w, w, w), 5, false) == Some(2int)
            &&& goes(seq![offer(0, 5, w), offer(4, 5, w)], 5, false) == Some(0int)
            &&& goes(seq![offer(0, 5, w), offer(4, 5, w)], 6, false) is None
            &&& goes(seq![offer(0, 5, w), offer(4, 5, d)], 6, false) == Some(
                1int,
            )
            // Whoever has too many loses one of their own, though the user is done
            // with one of somebody else.
            &&& goes(there(w, w, w, w, w), 5, true) == Some(0int)
            &&& goes(there(w, d, w, w, d), 5, true) == Some(4int)
            &&& goes(there(f, d, w, w, w), 5, true) == Some(4int)
            &&& goes(there(w, d, f, f, w), 3, true) is None
        }),
{
    let (w, f, d) = (OfferPhase::Waiting, OfferPhase::Fetching, OfferPhase::Dismissed);
    lemma_goes_of_five(w, w, w, w, w, 6, false, Some(2));
    lemma_goes_of_five(w, w, w, d, w, 6, false, Some(3));
    lemma_goes_of_five(w, d, w, w, w, 6, false, Some(1));
    lemma_goes_of_five(w, w, w, w, d, 6, false, Some(4));
    lemma_goes_of_five(d, d, w, w, w, 6, false, Some(0));
    lemma_goes_of_five(w, d, w, w, d, 5, false, Some(1));
    lemma_goes_of_five(w, w, f, w, w, 6, false, Some(3));
    lemma_goes_of_five(w, w, f, f, w, 6, false, Some(1));
    lemma_goes_of_five(w, w, w, w, w, 4, false, Some(1));
    lemma_goes_of_five(w, w, w, w, w, 5, false, Some(2));
    lemma_goes_of_five(w, w, w, w, w, 5, true, Some(0));
    lemma_goes_of_five(w, d, w, w, d, 5, true, Some(4));
    lemma_goes_of_five(f, d, w, w, w, 5, true, Some(4));
    lemma_goes_of_five(w, d, f, f, w, 3, true, None);
    lemma_goes_of_two(w, 5, Some(0));
    lemma_goes_of_two(w, 6, None);
    lemma_goes_of_two(d, 6, Some(1));
}

/// HX-8. What fits is kept, and nothing goes for it, whoever sent the others.
pub proof fn lemma_hx8_what_fits_is_kept(m: OffersModel, new: SavedOffer)
    requires
        spec_sound(m),
        !spec_offers(m.offers, new.room, new.sender),
        m.offers.len() <= 511,
        spec_of(m.offers, new.sender) <= 127,
        m.next < u64::MAX,
        !new.dismissed,
    ensures
        spec_put(m, new) == (OffersModel {
            next: (m.next + 1) as u64,
            offers: m.offers.push(
                Offer {
                    key: m.next,
                    room: new.room,
                    sender: new.sender,
                    bundle: new.bundle,
                    known: new.known,
                    phase: OfferPhase::Waiting,
                    declined: new.declined,
                },
            ),
        }),
{
    lemma_fits(m, new);
}

/// HX-8. A person with 128 offers of which none is being fetched or dismissed
/// loses the first of them for a further one, also where all 512 are there, and
/// nobody else loses one.
pub proof fn lemma_hx8_the_own_oldest_goes(m: OffersModel, new: SavedOffer, first: int)
    requires
        spec_sound(m),
        m.next < u64::MAX,
        !spec_offers(m.offers, new.room, new.sender),
        spec_of(m.offers, new.sender) == 128,
        0 <= first < m.offers.len(),
        m.offers[first].sender == new.sender,
        forall|i: int| 0 <= i < first ==> (#[trigger] m.offers[i]).sender != new.sender,
        forall|i: int|
            0 <= i < m.offers.len() && (#[trigger] m.offers[i]).sender == new.sender ==> {
                m.offers[i].phase == OfferPhase::Waiting || m.offers[i].phase == OfferPhase::Failed
            },
    ensures
        spec_put(m, new).offers.len() == m.offers.len(),
        spec_put(m, new).offers.drop_last() == m.offers.remove(first),
        spec_put(m, new).offers.last().key == m.next,
{
    let all = spec_with_new(m, new);
    lemma_with_new(m, new);
    lemma_to_go(all, true, m.offers.len() as int);
    assert(spec_may_go(all, true, all[first]));
    let i = spec_to_go(all, true, m.offers.len() as int)->0;
    assert(all[i] == m.offers[i]);
}

/// HX-8. What nobody can do to another person. Whoever loses an offer to somebody
/// else's bundle had it in a full list, and it was not being fetched. If the user
/// was not done with it, there was none that they were done with, and its sender is
/// a stranger wherever the other is one. If they were, it was the oldest of these.
pub proof fn lemma_hx8_what_is_safe_from_others(
    m: OffersModel,
    room: u64,
    sender: u64,
    bundle: u64,
    facts: ArrivalFacts,
    lost: Offer,
)
    requires
        spec_sound(m),
        m.offers.contains(lost),
        lost.sender != sender,
        !spec_arrived(m, room, sender, bundle, facts).offers.contains(lost),
    ensures
        m.offers.len() == 512,
        lost.phase != OfferPhase::Fetching,
        lost.phase != OfferPhase::Dismissed ==> {
            &&& forall|i: int|
                0 <= i < m.offers.len() ==> (#[trigger] m.offers[i]).phase != OfferPhase::Dismissed
            &&& lost.known ==> facts.known || exists|i: int|
                0 <= i < m.offers.len() && (#[trigger] m.offers[i]).sender == sender
                    && m.offers[i].known
        },
        lost.phase == OfferPhase::Dismissed ==> forall|i: int|
            0 <= i < m.offers.len() && (#[trigger] m.offers[i]).phase == OfferPhase::Dismissed
                ==> lost.key <= m.offers[i].key,
{
    let new = spec_new_offer(
        m,
        SavedOffer { room, sender, bundle, known: facts.known, dismissed: false, declined: false },
    );
    lemma_lost(m, room, sender, bundle, facts, lost);
    assert forall|i: int|
        0 <= i < m.offers.len() && (#[trigger] m.offers[i]).phase
            == OfferPhase::Dismissed implies spec_can_go(m.offers, new, false, m.offers[i]) by {
        assert(m.offers.contains(m.offers[i]));
    }
    lemma_reason(m.offers, new, sender);
    lemma_reason(m.offers, new, lost.sender);
    assert(m.offers[m.offers.index_of(lost)] == lost);
}

/// HX-8. Among strangers, and among those the account has reason to hear from,
/// nobody can push out an offer that the user is not done with of a person who has
/// no more than they have, unless all they have themselves is being fetched.
pub proof fn lemma_hx8_only_who_has_more_loses(
    m: OffersModel,
    room: u64,
    sender: u64,
    bundle: u64,
    facts: ArrivalFacts,
    lost: Offer,
    theirs: Offer,
)
    requires
        spec_sound(m),
        m.offers.contains(lost),
        lost.sender != sender,
        !spec_arrived(m, room, sender, bundle, facts).offers.contains(lost),
        lost.phase != OfferPhase::Dismissed,
        m.offers.contains(theirs),
        theirs.sender == sender,
        theirs.phase != OfferPhase::Fetching,
        spec_has_reason(m.offers, lost.sender) <==> spec_has_reason(m.offers, sender)
            || facts.known,
    ensures
        spec_of(m.offers, lost.sender) > spec_of(m.offers, sender),
{
    let new = spec_new_offer(
        m,
        SavedOffer { room, sender, bundle, known: facts.known, dismissed: false, declined: false },
    );
    lemma_lost(m, room, sender, bundle, facts, lost);
    lemma_reason(m.offers, new, lost.sender);
    assert(spec_can_go(m.offers, new, false, theirs));
}

/// HX-9. Over any run a key names one offer: whatever has it at two moments is
/// of the same room and person, and the same bundle.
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
        a.bundle == b.bundle,
{
    lemma_run_sound(m, inputs, i, i);
    lemma_one_offer(spec_run(m, inputs.take(i)), a, a);
    let was = lemma_was_there(m, inputs, i, j, b);
    lemma_one_offer(spec_run(m, inputs.take(i)), a, was);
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
    let (before, after) = (spec_run(m, inputs.take(i)), spec_run(m, inputs.take(j)));
    lemma_offer(before.offers, key);
    lemma_offer(after.offers, key);
    if let Some(offer) = spec_offer(after.offers, key) {
        let was = lemma_was_there(m, inputs, i, j, offer);
        assert(before.offers[before.offers.index_of(was)] == was);
    }
}

/// HX-9, HX-10. Over any run, an approval gets the bundle that the notice was
/// about: under the key of an offer that was seen once there is never one of another
/// room, person or bundle, and what an approval of that key fetches is what was
/// seen. So an approval, a not-now and the end of a fetch need name no bundle.
pub proof fn lemma_hx9_an_approval_gets_what_was_seen(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    i: int,
    j: int,
    seen: Offer,
)
    requires
        spec_sound(m),
        0 <= i <= j < inputs.len(),
        spec_run(m, inputs.take(i)).offers.contains(seen),
    ensures
        spec_offer(spec_run(m, inputs.take(j)).offers, seen.key) matches Some(there) ==> {
            &&& there.room == seen.room
            &&& there.sender == seen.sender
            &&& there.bundle == seen.bundle
        },
        inputs[j] matches OfferInput::Approved { key, .. } && key == seen.key ==> match (
        spec_action_at(m, inputs, j)) {
            OfferAction::Fetch { key, room, sender, bundle } => key == seen.key && room == seen.room
                && sender == seen.sender && bundle == seen.bundle,
            _ => true,
        },
{
    let (then, now) = (spec_run(m, inputs.take(i)), spec_run(m, inputs.take(j)));
    lemma_run_sound(m, inputs, i, i);
    lemma_run_sound(m, inputs, i, j);
    lemma_one_offer(then, seen, seen);
    lemma_offer(now.offers, seen.key);
    if let Some(there) = spec_offer(now.offers, seen.key) {
        lemma_hx9_a_key_names_one_offer(m, inputs, i, j, seen, there);
    }
}

/// HX-9. Where the account starts again in the same run of kyubi, with the counter
/// as it was, no key that a window still has names any of the new offers, then or
/// later.
pub proof fn lemma_hx9_a_new_start_reuses_no_key(
    before: OffersModel,
    saved: Seq<SavedOffer>,
    inputs: Seq<OfferInput>,
    i: int,
    key: u64,
)
    requires
        key < before.next,
        0 <= i <= inputs.len(),
    ensures
        spec_offer(spec_run(spec_restored(saved, before.next), inputs.take(i)).offers, key) is None,
{
    let start = spec_restored(saved, before.next);
    lemma_restored(saved, before.next);
    lemma_offer(start.offers, key);
    if let Some(offer) = spec_offer(start.offers, key) {
        assert(start.offers.contains(offer));
    }
    assert(inputs.take(0) =~= Seq::empty());
    lemma_hx9_what_is_gone_stays_gone(start, inputs, 0, i, key);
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
    lemma_run_sound(m, inputs, i, i);
    lemma_run_sound(m, inputs, j, j);
    lemma_run_one_more(m, inputs, i);
    let (_, fetching) = lemma_fetch_starts(spec_run(m, inputs.take(i)), inputs[i]);
    let (waits, _) = lemma_fetch_starts(spec_run(m, inputs.take(j)), inputs[j]);
    lemma_ended_between(m, inputs, i + 1, j, fetching, waits);
}

/// HX-10 in values. An offer that waits, approved from a notice that said one
/// thing of the person, where another holds now.
proof fn lemma_hx10_what_the_notice_said_in_values()
    ensures
        ({
            let m = OffersModel {
                next: 6,
                offers: seq![
                    Offer {
                        key: 5,
                        room: 7,
                        sender: 3,
                        bundle: 20,
                        known: false,
                        phase: OfferPhase::Waiting,
                        declined: false,
                    },
                ],
            };
            let gets = |shown_as: KnownAs, identity: PersonIdentity|
                spec_step(
                    m,
                    OfferInput::Approved {
                        key: 5,
                        shown_as,
                        now: OfferFacts { identity, ..spec_a_good_offer() },
                    },
                ).1;
            let fetch = OfferAction::Fetch { key: 5, room: 7, sender: 3, bundle: 20 };
            let again = |known_as: KnownAs| OfferAction::ShowAgain { key: 5, known_as };
            &&& gets(KnownAs::Verified, PersonIdentity::Verified) == fetch
            &&& gets(KnownAs::Verified, PersonIdentity::NotVerified) == again(KnownAs::NotVerified)
            &&& gets(KnownAs::Verified, PersonIdentity::Replaced) == again(KnownAs::Replaced)
            &&& gets(KnownAs::NotVerified, PersonIdentity::Verified) == fetch
            &&& gets(KnownAs::NotVerified, PersonIdentity::NotVerified) == fetch
            &&& gets(KnownAs::NotVerified, PersonIdentity::Replaced) == again(KnownAs::Replaced)
            &&& gets(KnownAs::Replaced, PersonIdentity::Verified) == fetch
            &&& gets(KnownAs::Replaced, PersonIdentity::NotVerified) == fetch
            &&& gets(KnownAs::Replaced, PersonIdentity::Replaced) == fetch
            &&& gets(KnownAs::Replaced, PersonIdentity::Changed) == (OfferAction::Refused {
                key: 5,
                why: OfferRefusal::IdentityChanged,
            })
        }),
{
}

/// HX-11. What is still said of an offer after another bundle took its place
/// changes nothing: neither the end of its fetch, nor an approval, nor a
/// not-now.
pub proof fn lemma_hx11_nothing_reaches_the_newer_offer(
    m: OffersModel,
    old_one: Offer,
    bundle: u64,
    facts: ArrivalFacts,
    end: FetchEnd,
    shown_as: KnownAs,
    now: OfferFacts,
    any: u64,
)
    requires
        spec_sound(m),
        m.offers.contains(old_one),
        bundle != old_one.bundle,
    ensures
        ({
            let newer = spec_step(
                m,
                OfferInput::Arrived { room: old_one.room, sender: old_one.sender, bundle, facts },
            ).0;
            &&& spec_step(newer, OfferInput::Ended { key: old_one.key, end }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& spec_step(newer, OfferInput::Approved { key: old_one.key, shown_as, now }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& spec_step(newer, OfferInput::NotNow { key: old_one.key }) == (
                newer,
                OfferAction::Nothing,
            )
            &&& !spec_wanted(newer, old_one.key, any)
        }),
{
    let (room, sender) = (old_one.room, old_one.sender);
    let input = OfferInput::Arrived { room, sender, bundle, facts };
    let newer = spec_step(m, input).0;
    assert forall|i: int| 0 <= i < newer.offers.len() implies (#[trigger] newer.offers[i]).key
        != old_one.key by {
        assert(newer.offers.contains(newer.offers[i]));
        if newer.offers[i].key == old_one.key {
            let new = SavedOffer {
                room,
                sender,
                bundle,
                known: facts.known,
                dismissed: false,
                declined: false,
            };
            if spec_kept(sender, facts) {
                let was = lemma_put_origin(m, new, newer.offers[i]);
                lemma_one_offer(m, old_one, was);
            } else {
                lemma_without(m.offers, Gone::Pair(room, sender));
            }
        }
    }
    lemma_offer(newer.offers, old_one.key);
    assert(spec_phased(newer.offers, old_one.key, OfferPhase::Dismissed, true) =~= newer.offers);
}

/// HX-10, HX-11. The only offer there is, in another phase.
proof fn lemma_phased_one(was: Offer, phase: OfferPhase, declined: bool)
    ensures
        spec_offer(seq![was], was.key) == Some(was),
        spec_phased(seq![was], was.key, phase, declined) == seq![Offer { phase, declined, ..was }],
{
    assert(spec_phased(seq![was], was.key, phase, declined) =~= seq![
        Offer { phase, declined, ..was },
    ]);
}

/// HX-7, HX-11 in values. Room 7, person 3: what not now leaves. It is said of the
/// person's next bundle as well, and of the one after it, until the user gets one;
/// and nothing else says it.
proof fn lemma_hx11_what_not_now_leaves_in_values()
    ensures
        ({
            let facts = ArrivalFacts {
                whose: PartyKind::Other,
                ignored: false,
                known: false,
                invite: None,
            };
            let one = |key: u64, bundle: u64, phase: OfferPhase, declined: bool|
                OffersModel {
                    next: (key + 1) as u64,
                    offers: seq![
                        Offer { key, room: 7, sender: 3, bundle, known: false, phase, declined },
                    ],
                };
            let after = |m: OffersModel, input: OfferInput| spec_step(m, input).0;
            let comes = |bundle: u64| OfferInput::Arrived { room: 7, sender: 3, bundle, facts };
            let get = |key: u64|
                OfferInput::Approved {
                    key,
                    shown_as: KnownAs::NotVerified,
                    now: spec_a_good_offer(),
                };
            let (w, f) = (OfferPhase::Waiting, OfferPhase::Fetching);
            let (x, d) = (OfferPhase::Failed, OfferPhase::Dismissed);
            let not_now = OfferInput::NotNow { key: 5 };
            &&& after(one(5, 20, w, false), not_now) == one(5, 20, d, true)
            &&& after(one(5, 20, x, false), not_now) == one(5, 20, d, true)
            &&& after(one(5, 20, f, false), not_now) == one(
                5,
                20,
                d,
                true,
            )
            // The same bundle again, and the next two.
            &&& after(one(5, 20, d, true), comes(20)) == one(5, 20, d, true)
            &&& after(one(5, 20, d, true), comes(21)) == one(6, 21, w, true)
            &&& after(one(6, 21, w, true), comes(22)) == one(
                7,
                22,
                w,
                true,
            )
            // The user gets it after all: whatever comes of it, that is their answer.
            &&& after(one(6, 21, w, true), get(6)) == one(6, 21, f, false)
            &&& after(
                one(6, 21, f, false),
                OfferInput::Ended { key: 6, end: FetchEnd::FailedForNow },
            ) == one(6, 21, x, false)
            &&& after(one(6, 21, f, false), OfferInput::Ended { key: 6, end: FetchEnd::Done })
                == one(6, 21, d, false)
            &&& after(one(6, 21, d, false), comes(22)) == one(
                7,
                22,
                w,
                false,
            )
            // Nobody has said anything yet.
            &&& after(one(5, 20, w, false), comes(21)) == one(6, 21, w, false)
        }),
{
    let one = |key: u64, bundle: u64, phase: OfferPhase, declined: bool|
        Offer { key, room: 7, sender: 3, bundle, known: false, phase, declined };
    let new = |bundle: u64|
        SavedOffer { room: 7, sender: 3, bundle, known: false, dismissed: false, declined: false };
    let (w, f) = (OfferPhase::Waiting, OfferPhase::Fetching);
    let (x, d) = (OfferPhase::Failed, OfferPhase::Dismissed);
    lemma_put_second(6, one(5, 20, d, true), new(20));
    lemma_put_second(6, one(5, 20, d, true), new(21));
    lemma_put_second(7, one(6, 21, w, true), new(22));
    lemma_put_second(7, one(6, 21, d, false), new(22));
    lemma_put_second(6, one(5, 20, w, false), new(21));
    lemma_phased_one(one(5, 20, w, false), d, true);
    lemma_phased_one(one(5, 20, x, false), d, true);
    lemma_phased_one(one(5, 20, f, false), d, true);
    lemma_phased_one(one(6, 21, w, true), f, false);
    lemma_phased_one(one(6, 21, f, false), x, false);
    lemma_phased_one(one(6, 21, f, false), d, false);
}

/// HX-11. What the user is done with stays so over any run, as long as it is
/// remembered. So the same bundle, found again, is not offered again, and only
/// another one of this person for this room is.
pub proof fn lemma_hx11_dismissed_for_good(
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
        a.phase == OfferPhase::Dismissed,
    ensures
        b.phase == OfferPhase::Dismissed,
{
    lemma_run_sound(m, inputs, i, i);
    lemma_one_offer(spec_run(m, inputs.take(i)), a, a);
    let was = lemma_was_there(m, inputs, i, j, b);
    lemma_one_offer(spec_run(m, inputs.take(i)), a, was);
}

/// Whether an input takes the word back that lets the offer `offer` be
/// imported.
pub closed spec fn spec_takes_back(input: OfferInput, offer: Offer) -> bool {
    match input {
        OfferInput::Arrived { room, sender, bundle, facts } => room == offer.room && sender
            == offer.sender && (bundle != offer.bundle || !spec_kept(sender, facts)),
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
/// start: a bundle that may be imported was approved by the user, as that very
/// bundle, with facts that allow it and that say no less of the person than the
/// notice did; and nothing since took that back.
pub proof fn lemma_hx15_only_what_was_approved(
    m: OffersModel,
    inputs: Seq<OfferInput>,
    offer: Offer,
    bundle: u64,
)
    requires
        spec_sound(m),
        forall|i: int|
            0 <= i < m.offers.len() ==> (#[trigger] m.offers[i]).phase != OfferPhase::Fetching,
        spec_run(m, inputs).offers.contains(offer),
        spec_wanted(spec_run(m, inputs), offer.key, bundle),
    ensures
        bundle == offer.bundle,
        exists|i: int|
            {
                &&& 0 <= i < inputs.len()
                &&& (#[trigger] inputs[i]) matches OfferInput::Approved { key, shown_as, now }
                    && key == offer.key && (spec_judged(now) matches Ok(known_as) && spec_sureness(
                    known_as,
                ) >= spec_sureness(shown_as))
                &&& spec_action_at(m, inputs, i) == (OfferAction::Fetch {
                    key: offer.key,
                    room: offer.room,
                    sender: offer.sender,
                    bundle,
                })
                &&& forall|k: int|
                    i < k < inputs.len() ==> !spec_takes_back(#[trigger] inputs[k], offer)
            },
{
    let n = inputs.len() as int;
    assert(inputs.take(n) =~= inputs);
    let after = spec_run(m, inputs);
    lemma_run_sound(m, inputs, n, n);
    lemma_offer(after.offers, offer.key);
    lemma_one_offer(after, offer, spec_offer(after.offers, offer.key)->0);
    let i = lemma_approved_before(m, inputs, n, offer);
    assert(spec_starts(spec_run(m, inputs.take(i)), inputs[i], offer));
}

/// HX-11, HX-12 in values. Person 3 offers the history of rooms 7 and 8, and
/// person 4 that of the same two; the user said not now to the first and is getting
/// the third: what each of the four endings leaves.
proof fn lemma_hx12_endings_in_values()
    ensures
        ({
            let offer = |key: u64, room: u64, sender: u64, phase: OfferPhase|
                Offer {
                    key,
                    room,
                    sender,
                    bundle: key,
                    known: false,
                    phase,
                    declined: phase is Dismissed,
                };
            let a = offer(0, 7, 3, OfferPhase::Dismissed);
            let b = offer(1, 8, 3, OfferPhase::Waiting);
            let c = offer(2, 7, 4, OfferPhase::Fetching);
            let d = offer(3, 8, 4, OfferPhase::Failed);
            let four = OffersModel { next: 4, offers: seq![a, b, c, d] };
            let left = |input: OfferInput| spec_step(four, input).0.offers;
            // What the user is done with, what waits, and what is being fetched.
            &&& left(OfferInput::InvitationAccepted { room: 7, sender: 3 }) == seq![b, c, d]
            &&& left(OfferInput::InvitationAccepted { room: 8, sender: 3 }) == seq![a, c, d]
            &&& left(OfferInput::InvitationAccepted { room: 7, sender: 4 }) == seq![a, b, d]
            &&& left(OfferInput::Left { room: 7 }) == seq![b, d]
            &&& left(OfferInput::Left { room: 8 }) == seq![a, c]
            &&& left(OfferInput::Ignored { sender: 3 }) == seq![c, d]
            &&& left(OfferInput::Ignored { sender: 4 }) == seq![a, b]
            &&& left(OfferInput::NotNow { key: 1 }) == seq![
                a,
                Offer { phase: OfferPhase::Dismissed, declined: true, ..b },
                c,
                d,
            ]
        }),
{
    reveal_with_fuel(spec_without, 5);
    let offer = |key: u64, room: u64, sender: u64, phase: OfferPhase|
        Offer { key, room, sender, bundle: key, known: false, phase, declined: phase is Dismissed };
    let a = offer(0, 7, 3, OfferPhase::Dismissed);
    let b = offer(1, 8, 3, OfferPhase::Waiting);
    let c = offer(2, 7, 4, OfferPhase::Fetching);
    let d = offer(3, 8, 4, OfferPhase::Failed);
    let four = seq![a, b, c, d];
    assert(four.drop_last() =~= seq![a, b, c]);
    assert(four.drop_last().drop_last() =~= seq![a, b]);
    assert(four.drop_last().drop_last().drop_last() =~= seq![a]);
    assert(spec_without(four, Gone::Pair(7, 3)) =~= seq![b, c, d]);
    assert(spec_without(four, Gone::Pair(8, 3)) =~= seq![a, c, d]);
    assert(spec_without(four, Gone::Pair(7, 4)) =~= seq![a, b, d]);
    assert(spec_without(four, Gone::Room(7)) =~= seq![b, d]);
    assert(spec_without(four, Gone::Room(8)) =~= seq![a, c]);
    assert(spec_without(four, Gone::Sender(3)) =~= seq![c, d]);
    assert(spec_without(four, Gone::Sender(4)) =~= seq![a, b]);
    assert(spec_phased(four, 1, OfferPhase::Dismissed, true) =~= seq![
        a,
        Offer { phase: OfferPhase::Dismissed, declined: true, ..b },
        c,
        d,
    ]);
}

/// HX-13 in values. A list with two bundles of person 3 for one room gives one
/// offer, the later, which takes over that the user declined the other; one that
/// was dismissed stays so; and the first key is the one that was asked for.
proof fn lemma_hx13_restored_in_values()
    ensures
        ({
            let saved = |room: u64, sender: u64, bundle: u64, dismissed: bool|
                SavedOffer { room, sender, bundle, known: false, dismissed, declined: dismissed };
            spec_restored(
                seq![saved(7, 3, 20, true), saved(8, 4, 21, true), saved(7, 3, 22, false)],
                10,
            ) == OffersModel {
                next: 13,
                offers: seq![
                    Offer {
                        key: 11,
                        room: 8,
                        sender: 4,
                        bundle: 21,
                        known: false,
                        phase: OfferPhase::Dismissed,
                        declined: true,
                    },
                    Offer {
                        key: 12,
                        room: 7,
                        sender: 3,
                        bundle: 22,
                        known: false,
                        phase: OfferPhase::Waiting,
                        declined: true,
                    },
                ],
            }
        }),
{
    let entry = |room: u64, sender: u64, bundle: u64, dismissed: bool|
        SavedOffer { room, sender, bundle, known: false, dismissed, declined: dismissed };
    let (a, b, c) = (entry(7, 3, 20, true), entry(8, 4, 21, true), entry(7, 3, 22, false));
    let saved = seq![a, b, c];
    reveal_with_fuel(spec_restored, 4);
    reveal_with_fuel(spec_without, 3);
    assert(saved.drop_last() =~= seq![a, b]);
    let one = seq![spec_back(a, 10)];
    let two = seq![spec_back(a, 10), spec_back(b, 11)];
    lemma_put_few(OffersModel { next: 11, offers: one }, b);
    assert(spec_put(OffersModel { next: 11, offers: one }, b).offers =~= two);
    lemma_put_few(OffersModel { next: 12, offers: two }, c);
    assert(spec_declined(two, 7, 3)) by {
        assert(two[0].room == 7 && two[0].sender == 3 && two[0].declined);
    }
    assert(two.drop_last() =~= one);
    assert(spec_put(OffersModel { next: 12, offers: two }, c).offers =~= seq![
        Offer {
            key: 11,
            room: 8,
            sender: 4,
            bundle: 21,
            known: false,
            phase: OfferPhase::Dismissed,
            declined: true,
        },
        Offer {
            key: 12,
            room: 7,
            sender: 3,
            bundle: 22,
            known: false,
            phase: OfferPhase::Waiting,
            declined: true,
        },
    ]);
}

/// HX-13. What is written down and read back is all of it, in its order: only
/// the keys are new, and what was being fetched or had failed waits.
pub proof fn lemma_hx13_there_and_back(m: OffersModel, first: u64)
    requires
        spec_sound(m),
        first + m.offers.len() <= u64::MAX,
    ensures
        ({
            let back = spec_restored(
                m.offers.map_values(|offer: Offer| spec_saved(offer)),
                first,
            ).offers;
            &&& back.len() == m.offers.len()
            &&& forall|i: int|
                0 <= i < back.len() ==> #[trigger] back[i] == (Offer {
                    key: (first + i) as u64,
                    phase: if m.offers[i].phase == OfferPhase::Dismissed {
                        OfferPhase::Dismissed
                    } else {
                        OfferPhase::Waiting
                    },
                    ..m.offers[i]
                })
        }),
{
    let saved = m.offers.map_values(|offer: Offer| spec_saved(offer));
    lemma_saved_as_written(m);
    lemma_as_written(saved, first);
}

/// The facts of an offer that may be shown: somebody not verified, in a room
/// that both are in, from a device they signed.
spec fn spec_a_good_offer() -> OfferFacts {
    OfferFacts {
        whose: PartyKind::Other,
        membership: Some(Membership::Joined),
        their_membership: Some(Membership::Joined),
        ignored: false,
        device: SenderDevice::Signed,
        identity: PersonIdentity::NotVerified,
    }
}

/// HX-20 in values. Six people offer the history of room 7. The first is being
/// fetched, the fourth has not joined, and of the other four the oldest finds no
/// place. Once the user is done with the newest, it has one.
proof fn lemma_hx20_shown_in_values()
    ensures
        ({
            let offer = |key: u64, phase: OfferPhase|
                Offer {
                    key,
                    room: 7,
                    sender: key,
                    bundle: key,
                    known: false,
                    phase,
                    declined: phase is Dismissed,
                };
            let six = |last: OfferPhase|
                seq![
                    offer(1, OfferPhase::Fetching),
                    offer(2, OfferPhase::Waiting),
                    offer(3, OfferPhase::Failed),
                    offer(4, OfferPhase::Waiting),
                    offer(5, OfferPhase::Waiting),
                    offer(6, last),
                ];
            let good = spec_a_good_offer();
            let facts = seq![
                FreshFacts { key: 1, now: good },
                FreshFacts { key: 2, now: good },
                FreshFacts {
                    key: 3,
                    now: OfferFacts { identity: PersonIdentity::Verified, ..good },
                },
                FreshFacts { key: 4, now: OfferFacts { their_membership: None, ..good } },
                FreshFacts {
                    key: 5,
                    now: OfferFacts { identity: PersonIdentity::Replaced, ..good },
                },
                FreshFacts { key: 6, now: good },
            ];
            let shown = |offer: Offer, known_as: KnownAs|
                ShownOffer { offer, known_as: Some(known_as) };
            &&& spec_shown(six(OfferPhase::Waiting), 7, facts) == seq![
                shown(offer(1, OfferPhase::Fetching), KnownAs::NotVerified),
                shown(offer(3, OfferPhase::Failed), KnownAs::Verified),
                shown(offer(5, OfferPhase::Waiting), KnownAs::Replaced),
                shown(offer(6, OfferPhase::Waiting), KnownAs::NotVerified),
            ]
            &&& spec_shown(six(OfferPhase::Dismissed), 7, facts) == seq![
                shown(offer(1, OfferPhase::Fetching), KnownAs::NotVerified),
                shown(offer(2, OfferPhase::Waiting), KnownAs::NotVerified),
                shown(offer(3, OfferPhase::Failed), KnownAs::Verified),
                shown(offer(5, OfferPhase::Waiting), KnownAs::Replaced),
            ]
            &&& spec_shown(six(OfferPhase::Waiting), 8, facts) == Seq::<ShownOffer>::empty()
            &&& spec_shown(six(OfferPhase::Waiting), 7, Seq::empty()) == seq![
                ShownOffer { offer: offer(1, OfferPhase::Fetching), known_as: None },
            ]
        }),
{
    reveal_with_fuel(spec_shown_as, 7);
    let offer = |key: u64, phase: OfferPhase|
        Offer {
            key,
            room: 7,
            sender: key,
            bundle: key,
            known: false,
            phase,
            declined: phase is Dismissed,
        };
    let six = |last: OfferPhase|
        seq![
            offer(1, OfferPhase::Fetching),
            offer(2, OfferPhase::Waiting),
            offer(3, OfferPhase::Failed),
            offer(4, OfferPhase::Waiting),
            offer(5, OfferPhase::Waiting),
            offer(6, last),
        ];
    let good = spec_a_good_offer();
    let facts = seq![
        FreshFacts { key: 1, now: good },
        FreshFacts { key: 2, now: good },
        FreshFacts { key: 3, now: OfferFacts { identity: PersonIdentity::Verified, ..good } },
        FreshFacts { key: 4, now: OfferFacts { their_membership: None, ..good } },
        FreshFacts { key: 5, now: OfferFacts { identity: PersonIdentity::Replaced, ..good } },
        FreshFacts { key: 6, now: good },
    ];
    assert(spec_shown_as(facts, 1) == Some(KnownAs::NotVerified));
    assert(spec_shown_as(facts, 2) == Some(KnownAs::NotVerified));
    assert(spec_shown_as(facts, 3) == Some(KnownAs::Verified));
    assert(spec_shown_as(facts, 4) is None);
    assert(spec_shown_as(facts, 6) == Some(KnownAs::NotVerified));
    let shown = |key: u64, phase: OfferPhase, known_as: KnownAs|
        ShownOffer { offer: offer(key, phase), known_as: Some(known_as) };
    let (w, d) = (OfferPhase::Waiting, OfferPhase::Dismissed);
    assert(spec_shown(six(w), 7, facts) =~= seq![
        shown(1, OfferPhase::Fetching, KnownAs::NotVerified),
        shown(3, OfferPhase::Failed, KnownAs::Verified),
        shown(5, w, KnownAs::Replaced),
        shown(6, w, KnownAs::NotVerified),
    ]) by {
        reveal_with_fuel(spec_shown_in, 7);
        reveal_with_fuel(spec_held, 7);
    }
    assert(spec_shown(six(d), 7, facts) =~= seq![
        shown(1, OfferPhase::Fetching, KnownAs::NotVerified),
        shown(2, w, KnownAs::NotVerified),
        shown(3, OfferPhase::Failed, KnownAs::Verified),
        shown(5, w, KnownAs::Replaced),
    ]) by {
        reveal_with_fuel(spec_shown_in, 7);
        reveal_with_fuel(spec_held, 7);
    }
    assert(spec_shown(six(w), 8, facts) =~= Seq::empty()) by {
        reveal_with_fuel(spec_shown_in, 7);
        reveal_with_fuel(spec_held, 7);
    }
    assert(spec_shown(six(w), 7, Seq::empty()) =~= seq![
        ShownOffer { offer: offer(1, OfferPhase::Fetching), known_as: None },
    ]) by {
        reveal_with_fuel(spec_shown_in, 7);
        reveal_with_fuel(spec_held, 7);
    }
}

/// HX-20 in values. Five people offer the history of room 7, each in a phase, and
/// some after the user said not now to what they offered before.
proof fn lemma_hx20_who_comes_first_in_values()
    ensures
        ({
            let offer = |key: u64, phase: OfferPhase, declined: bool|
                Offer { key, room: 7, sender: key, bundle: key, known: false, phase, declined };
            let fact = |key: u64| FreshFacts { key, now: spec_a_good_offer() };
            let facts = seq![fact(1), fact(2), fact(3), fact(4), fact(5)];
            let shown = |offer: Offer| ShownOffer { offer, known_as: Some(KnownAs::NotVerified) };
            let (w, x) = (OfferPhase::Waiting, OfferPhase::Failed);
            let new = |key: u64| offer(key, w, false);
            let behind = |key: u64| offer(key, w, true);
            let failed = |key: u64| offer(key, x, false);
            // Newer ones do not push out one whose fetch failed for now, unless it may
            // not be approved any more.
            &&& spec_shown(seq![failed(1), new(2), new(3), new(4), new(5)], 7, facts) == seq![
                shown(failed(1)),
                shown(new(3)),
                shown(new(4)),
                shown(new(5)),
            ]
            &&& spec_shown(seq![failed(1), new(2), new(3), new(4), new(5)], 7, facts.skip(1))
                == seq![
                shown(new(2)),
                shown(new(3)),
                shown(new(4)),
                shown(new(5)),
            ]
            // Also five of them.
            &&& spec_shown(seq![failed(1), failed(2), failed(3), failed(4), failed(5)], 7, facts)
                == seq![
                shown(failed(1)),
                shown(failed(2)),
                shown(failed(3)),
                shown(failed(4)),
                shown(failed(5)),
            ]
            // The newest gets no place behind four others,
            &&& spec_shown(seq![new(1), new(2), new(3), new(4), behind(5)], 7, facts) == seq![
                shown(new(1)),
                shown(new(2)),
                shown(new(3)),
                shown(new(4)),
            ]
            // and with a place it comes last, though it is older.
            &&& spec_shown(seq![new(1), behind(2), new(3)], 7, facts) == seq![
                shown(new(1)),
                shown(new(3)),
                shown(behind(2)),
            ]
            &&& spec_shown(seq![behind(1), behind(2), behind(3), new(4), failed(5)], 7, facts)
                == seq![shown(new(4)), shown(failed(5)), shown(behind(2)), shown(behind(3))]
        }),
{
    hide(spec_shown_as);
    let offer = |key: u64, phase: OfferPhase, declined: bool|
        Offer { key, room: 7, sender: key, bundle: key, known: false, phase, declined };
    let fact = |key: u64| FreshFacts { key, now: spec_a_good_offer() };
    let facts = seq![fact(1), fact(2), fact(3), fact(4), fact(5)];
    let less = facts.skip(1);
    let shown = |offer: Offer| ShownOffer { offer, known_as: Some(KnownAs::NotVerified) };
    let (w, x) = (OfferPhase::Waiting, OfferPhase::Failed);
    let new = |key: u64| offer(key, w, false);
    let behind = |key: u64| offer(key, w, true);
    let failed = |key: u64| offer(key, x, false);
    assert(less =~= seq![fact(2), fact(3), fact(4), fact(5)]);
    let sure = Some(KnownAs::NotVerified);
    assert(spec_shown_as(facts, 1) == sure && spec_shown_as(facts, 2) == sure && spec_shown_as(
        facts,
        3,
    ) == sure && spec_shown_as(facts, 4) == sure && spec_shown_as(facts, 5) == sure) by {
        reveal_with_fuel(spec_shown_as, 6);
    }
    assert(spec_shown_as(less, 1) is None && spec_shown_as(less, 2) == sure && spec_shown_as(
        less,
        3,
    ) == sure && spec_shown_as(less, 4) == sure && spec_shown_as(less, 5) == sure) by {
        reveal_with_fuel(spec_shown_as, 6);
    }
    assert(spec_shown(seq![failed(1), new(2), new(3), new(4), new(5)], 7, facts) =~= seq![
        shown(failed(1)),
        shown(new(3)),
        shown(new(4)),
        shown(new(5)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 6);
        reveal_with_fuel(spec_held, 6);
    }
    assert(spec_shown(seq![failed(1), new(2), new(3), new(4), new(5)], 7, less) =~= seq![
        shown(new(2)),
        shown(new(3)),
        shown(new(4)),
        shown(new(5)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 6);
        reveal_with_fuel(spec_held, 6);
    }
    assert(spec_shown(seq![failed(1), failed(2), failed(3), failed(4), failed(5)], 7, facts)
        =~= seq![
        shown(failed(1)),
        shown(failed(2)),
        shown(failed(3)),
        shown(failed(4)),
        shown(failed(5)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 6);
        reveal_with_fuel(spec_held, 6);
    }
    assert(spec_shown(seq![new(1), new(2), new(3), new(4), behind(5)], 7, facts) =~= seq![
        shown(new(1)),
        shown(new(2)),
        shown(new(3)),
        shown(new(4)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 6);
        reveal_with_fuel(spec_held, 6);
    }
    assert(spec_shown(seq![new(1), behind(2), new(3)], 7, facts) =~= seq![
        shown(new(1)),
        shown(new(3)),
        shown(behind(2)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 4);
        reveal_with_fuel(spec_held, 4);
    }
    assert(spec_shown(seq![behind(1), behind(2), behind(3), new(4), failed(5)], 7, facts) =~= seq![
        shown(new(4)),
        shown(failed(5)),
        shown(behind(2)),
        shown(behind(3)),
    ]) by {
        reveal_with_fuel(spec_shown_in, 6);
        reveal_with_fuel(spec_held, 6);
    }
}

/// HX-20. A hidden offer takes nobody's place: what is shown is the same without
/// any offer that may not be shown now, or that the user is done with.
pub proof fn lemma_hx20_a_hidden_offer_takes_no_place(
    offers: Seq<Offer>,
    room: u64,
    facts: Seq<FreshFacts>,
    i: int,
)
    requires
        0 <= i < offers.len(),
        offers[i].phase != OfferPhase::Fetching,
        spec_shown_as(facts, offers[i].key) is None || offers[i].phase == OfferPhase::Dismissed,
    ensures
        spec_shown(offers, room, facts) == spec_shown(offers.remove(i), room, facts),
{
    let places = MOST_SHOWN - spec_held(offers, room, facts);
    lemma_hidden(offers, room, facts, false, places, i);
    let first = spec_shown_in(offers, room, facts, false, places);
    lemma_hidden(offers, room, facts, true, MOST_SHOWN - first.len(), i);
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
    let key = |for_room: bool, sender: bool, signing: bool, session: u64|
        BundledKey { for_room, own_sender_key: sender, own_signing_key: signing, session };
    let six = seq![
        key(false, false, false, 1),
        key(true, false, true, 2),
        key(true, false, false, 2),
        key(true, false, false, 2),
        key(true, false, false, 1),
        key(true, true, false, 3),
    ];
    lemma_one_more_key(six, 0);
    lemma_one_more_key(six, 1);
    lemma_one_more_key(six, 2);
    lemma_one_more_key(six, 3);
    lemma_one_more_key(six, 4);
    lemma_one_more_key(six, 5);
    assert(six.take(6) =~= six);
    assert(spec_places(six) =~= seq![2int, 4]);
    let two = seq![key(false, false, false, 1), key(true, true, true, 2)];
    lemma_one_more_key(two, 0);
    lemma_one_more_key(two, 1);
    assert(two.take(2) =~= two);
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
