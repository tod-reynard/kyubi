// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The person panel's decisions: what it asks the homeserver, which rooms
//! are mutual, whether a device of the person can read what the account
//! sends, where a long text is cut (D440, D441), what the profile's other
//! accounts add to it (D442), and the block of one device (D444).
//!
//! Component 111 of [verification.md](../../../docs/verification.md),
//! properties PV-1 to PV-39.
//!
//! Asking for a profile tells servers whom the user looks at, so
//! [`person_asks`] lets a request out only for something the user did.
//! [`mutual_rooms`] lets the homeserver's answer name no room the account is
//! not in. [`device_reads`] says what kyubi's patched copy of
//! matrix-sdk-crypto 0.20.1 (`crates/matrix-sdk-crypto`, D444) does with the
//! account's room keys, when a message is sent and when a device asks for a
//! key, not what kyubi would like it to do.
//!
//! [`looked_through`] says through which other accounts of the profile the
//! panel looks, [`look_asks`] what each asks its own homeserver,
//! [`shared_rooms`] puts the rooms of all of them together, [`opens_as`] says
//! as which account a room opens once the user has chosen one, and
//! [`next_account`] goes round those it may open as.
//!
//! [`block_button`] says whether a device can be blocked and what its button
//! does, [`block_covers`] which accounts of the profile set or lift the block
//! where the user wants more than the panel's own to, and [`block_step`] what
//! each of them does next until it is done.
use vstd::prelude::*;

verus! {

/// Why the panel may ask the homeserver something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The user opened the panel.
    Opened,
    /// The user asked again, by the panel's refresh. Its *Load the profile* is
    /// no refresh: nobody asked yet, so it counts as opening the panel.
    Refreshed,
    /// The panel came back with a saved window; the user did nothing.
    Restored,
    /// The user pressed the button that fetches the person's devices.
    KeysAsked,
}

/// What is known when the panel may ask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonFacts {
    /// Whether the person is the account's own user.
    pub own: bool,
    /// Whether the homeserver offers the mutual-rooms request.
    pub mutual_offered: bool,
    /// Whether matrix-sdk keeps the person's device list up to date by
    /// itself, as it does for everyone the account shares an encrypted room
    /// with.
    pub devices_followed: bool,
}

/// What the panel asks the homeserver, each at most once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonAsk {
    /// The person's profile.
    pub profile: bool,
    /// The rooms the server says both are in.
    pub mutual: bool,
    /// The person's devices and identity: a key query.
    pub devices: bool,
}

/// A room or a space, as the account's store and the homeserver's answer have
/// it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomSeen {
    /// The account is joined to the room.
    pub joined: bool,
    /// The account's store says the person is joined to it.
    pub here: bool,
    /// The homeserver's answer names it.
    pub said: bool,
}

/// `security.encryption.send_to`: which devices the account shares its room keys with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SendTo {
    /// `all-devices`, matrix-sdk's `AllDevices`.
    All,
    /// `cross-signed-devices`, matrix-sdk's `IdentityBasedStrategy`.
    CrossSigned,
    /// `verified-devices`, matrix-sdk's `OnlyTrustedDevices`.
    Verified,
}

/// The account's own cross-signing identity, as its store has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnIdentity {
    /// There is none.
    Missing,
    /// There is one, and this device has not verified it.
    Unverified,
    /// There is one, and this device has verified it.
    Verified,
}

/// The person's cross-signing identity, as the account's store has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnerIdentity {
    /// There is none.
    Missing,
    /// There is one, and it is not in violation of a verification. Whether
    /// the account verified it is not said here.
    Current,
    /// The person is no longer verified as they were: their identity changed,
    /// or the account's own did. matrix-sdk's verification violation.
    Changed,
}

/// matrix-sdk's local trust state of a device.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// None was set.
    Unset,
    /// Marked as verified on this device.
    Verified,
    /// Marked as one whose trust is passed over.
    Ignored,
    /// Blocked: matrix-sdk's `BlackListed`.
    Blocked,
}

/// A device of the person, as the account's store has it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonDevice {
    /// It is the very device the account runs on.
    pub this: bool,
    /// Its user is the account's own user.
    pub own_user: bool,
    /// The person's identity signed it.
    pub signed: bool,
    /// It is verified by cross-signing: the person's identity signed it, and
    /// the account verified that identity.
    pub verified: bool,
    /// Its local trust state.
    pub trust: Trust,
    /// It is a dehydrated device, which the server keeps for a user without
    /// one at hand.
    pub dehydrated: bool,
}

/// Why the account can send nothing in an encrypted room the person is in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unsent {
    /// The account has no cross-signing identity.
    NoOwnIdentity,
    /// The account's own identity is not verified on this device.
    OwnUnverified,
    /// The person is no longer verified as they were: their identity changed,
    /// or the account's own did.
    OwnerChanged,
}

/// Whether a device can read what the account sends, and if not, why.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceReads {
    /// It gets the keys.
    Reads,
    /// It gets none, since the person's identity did not sign it, or there is
    /// no such identity.
    NotSigned,
    /// It gets none, since the account has not verified it, neither itself
    /// nor through the person.
    NotVerified,
    /// It gets none, since it is blocked.
    Blocked,
    /// It gets none, since it is a dehydrated device and the person is no
    /// longer verified as they were: their identity changed, or the account's
    /// own did.
    IdentityChanged,
    /// It is not sent the keys, since the person's identity did not sign it,
    /// but it is another device of the account's own user that the account
    /// holds as verified and does not block, and such a device gets any key it
    /// asks for.
    OnRequest,
    /// No device gets any: the account can send nothing at all until this is
    /// dealt with.
    NothingSent(Unsent),
}

/// What a text of a profile is, which decides how much of it is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The biography.
    Bio,
    /// Any other field.
    Other,
}

/// PV-17. The most characters of a biography that are shown (D440).
pub const BIO_CHARS: usize = 4_000;

/// PV-17. The most lines of a biography that are shown (D440).
pub const BIO_LINES: usize = 60;

/// PV-17. The most characters of any other field that are shown (D440).
pub const FIELD_CHARS: usize = 256;

/// PV-17. The most lines of any other field that are shown (D440).
pub const FIELD_LINES: usize = 1;

/// PV-1 to PV-4. What each cause asks for.
pub closed spec fn spec_person_asks(cause: Cause, facts: PersonFacts) -> PersonAsk {
    match cause {
        Cause::Opened | Cause::Refreshed => PersonAsk {
            profile: true,
            mutual: facts.mutual_offered && !facts.own,
            devices: false,
        },
        Cause::Restored => PersonAsk { profile: false, mutual: false, devices: false },
        Cause::KeysAsked => PersonAsk {
            profile: false,
            mutual: false,
            devices: !facts.devices_followed,
        },
    }
}

/// PV-5. Whether a room is mutual: the account is joined to it, and the store
/// or the server says that the person is in it.
pub closed spec fn spec_mutual(room: RoomSeen) -> bool {
    room.joined && (room.here || room.said)
}

/// PV-5 and PV-6. The places of the mutual rooms, in the list's order.
pub closed spec fn spec_mutual_places(rooms: Seq<RoomSeen>) -> Seq<int>
    decreases rooms.len(),
{
    if rooms.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_mutual_places(rooms.drop_last());
        if spec_mutual(rooms.last()) {
            before.push(rooms.len() - 1)
        } else {
            before
        }
    }
}

/// PV-10. What `AllDevices` does with a device that is not this one: a
/// blocked one gets nothing, a dehydrated one only what a signature of an
/// identity in good order allows, and any other everything.
pub closed spec fn spec_reads_all(owner: OwnerIdentity, device: PersonDevice) -> DeviceReads {
    if device.trust == Trust::Blocked {
        DeviceReads::Blocked
    } else if !device.dehydrated {
        DeviceReads::Reads
    } else if owner == OwnerIdentity::Missing || !device.signed {
        DeviceReads::NotSigned
    } else if owner == OwnerIdentity::Changed {
        DeviceReads::IdentityChanged
    } else {
        DeviceReads::Reads
    }
}

/// PV-11. What `OnlyTrustedDevices` does with a device that is not this one:
/// the local trust state decides where one is set, and cross-signing where
/// none is.
pub closed spec fn spec_reads_verified(device: PersonDevice) -> DeviceReads {
    match device.trust {
        Trust::Blocked => DeviceReads::Blocked,
        Trust::Ignored | Trust::Verified => DeviceReads::Reads,
        Trust::Unset => if device.verified {
            DeviceReads::Reads
        } else {
            DeviceReads::NotVerified
        },
    }
}

/// PV-8 to PV-12. What a device is given when the account sends a message, in
/// the order matrix-sdk-crypto decides it: first what keeps the whole message
/// from being sent, then the device.
pub closed spec fn spec_given_when_sent(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
) -> DeviceReads {
    match send_to {
        SendTo::All => if device.this {
            DeviceReads::Reads
        } else {
            spec_reads_all(owner, device)
        },
        SendTo::Verified => if device.this {
            DeviceReads::Reads
        } else {
            spec_reads_verified(device)
        },
        SendTo::CrossSigned => if own == OwnIdentity::Missing {
            DeviceReads::NothingSent(Unsent::NoOwnIdentity)
        } else if own == OwnIdentity::Unverified {
            DeviceReads::NothingSent(Unsent::OwnUnverified)
        } else if owner == OwnerIdentity::Changed {
            DeviceReads::NothingSent(Unsent::OwnerChanged)
        } else if device.this {
            DeviceReads::Reads
        } else if device.trust == Trust::Blocked {
            DeviceReads::Blocked
        } else if owner == OwnerIdentity::Current && device.signed {
            DeviceReads::Reads
        } else {
            DeviceReads::NotSigned
        },
    }
}

/// PV-16. Whether the account gives a device any room key it asks for: another
/// device of its own user that it holds as verified, by the local trust state
/// or by cross-signing, and does not block. A dehydrated device asks for
/// nothing.
pub closed spec fn spec_given_when_asked(device: PersonDevice) -> bool {
    &&& device.own_user
    &&& !device.this
    &&& !device.dehydrated
    &&& device.trust != Trust::Blocked
    &&& device.trust == Trust::Verified || device.verified
}

/// PV-8 to PV-12 and PV-16. Whether a device can read what the account sends:
/// what it is given with a message, and where that is nothing and the message
/// goes out all the same, whether it is given the key when it asks.
pub closed spec fn spec_device_reads(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
) -> DeviceReads {
    let sent = spec_given_when_sent(send_to, own, owner, device);
    match sent {
        DeviceReads::Reads | DeviceReads::NothingSent(_) => sent,
        _ => if spec_given_when_asked(device) {
            DeviceReads::OnRequest
        } else {
            sent
        },
    }
}

/// PV-13. How many line breaks, `'\n'`, a text has.
pub closed spec fn spec_breaks(text: Seq<char>) -> nat
    decreases text.len(),
{
    if text.len() == 0 {
        0
    } else if text.last() == '\n' {
        spec_breaks(text.drop_last()) + 1
    } else {
        spec_breaks(text.drop_last())
    }
}

/// PV-13. How many lines a text has: none when it is empty, and otherwise one
/// more than it has line breaks, since a break stands between two lines.
pub closed spec fn spec_lines(text: Seq<char>) -> nat {
    if text.len() == 0 {
        0
    } else {
        spec_breaks(text) + 1
    }
}

/// PV-13. Whether the first `shown` characters of a text keep to both limits.
pub closed spec fn spec_fits(
    text: Seq<char>,
    shown: int,
    most_chars: int,
    most_lines: int,
) -> bool {
    shown <= most_chars && spec_lines(text.subrange(0, shown)) <= most_lines
}

/// PV-13 and PV-14. Whether `shown` characters are the longest beginning of a
/// text that keeps to both limits.
pub closed spec fn spec_is_cut(
    text: Seq<char>,
    most_chars: int,
    most_lines: int,
    shown: int,
) -> bool {
    &&& 0 <= shown <= text.len()
    &&& spec_fits(text, shown, most_chars, most_lines)
    &&& forall|longer: int|
        shown < longer <= text.len() ==> !#[trigger] spec_fits(text, longer, most_chars, most_lines)
}

/// PV-17. Whether `shown` characters are the longest beginning of a field's
/// text that keeps to the limits of its kind.
pub closed spec fn spec_field_cut(text: Seq<char>, field: Field, shown: int) -> bool {
    match field {
        Field::Bio => spec_is_cut(text, BIO_CHARS as int, BIO_LINES as int, shown),
        Field::Other => spec_is_cut(text, FIELD_CHARS as int, FIELD_LINES as int, shown),
    }
}

/// Decides what the panel asks the homeserver.
///
/// - PV-1: a panel that came back with a saved window asks nothing.
/// - PV-2: the profile is asked exactly when the user opened the panel or
///   asked again.
/// - PV-3: the mutual rooms are asked exactly when the profile is, the server
///   offers it and the person is not the account's own user.
/// - PV-4: the devices are asked exactly when the user pressed the button
///   that says so and matrix-sdk does not keep the person's device list up to
///   date by itself, and then nothing else is.
/// - PV-15: the function has no precondition and never panics.
pub fn person_asks(cause: Cause, facts: PersonFacts) -> (ask: PersonAsk)
    ensures
        ask == spec_person_asks(cause, facts),
        // PV-1.
        cause == Cause::Restored ==> !ask.profile && !ask.mutual && !ask.devices,
        // PV-2.
        ask.profile <==> cause == Cause::Opened || cause == Cause::Refreshed,
        // PV-3. Never without the profile, of oneself, or where the server
        // does not offer it; and always otherwise.
        ask.mutual ==> ask.profile && !facts.own && facts.mutual_offered,
        ask.profile && !facts.own && facts.mutual_offered ==> ask.mutual,
        // PV-4.
        ask.devices <==> cause == Cause::KeysAsked && !facts.devices_followed,
        ask.devices ==> !ask.profile && !ask.mutual,
{
    match cause {
        Cause::Opened | Cause::Refreshed => PersonAsk {
            profile: true,
            mutual: facts.mutual_offered && !facts.own,
            devices: false,
        },
        Cause::Restored => PersonAsk { profile: false, mutual: false, devices: false },
        Cause::KeysAsked => PersonAsk {
            profile: false,
            mutual: false,
            devices: !facts.devices_followed,
        },
    }
}

/// Decides which rooms the account and the person are both in, as places into
/// `rooms`.
///
/// - PV-5: exactly the rooms the account is joined to and that the store or
///   the server's answer says the person is in, spaces among them.
/// - PV-6: each once, in the order of `rooms`.
/// - PV-7: the server's word adds no room the account is not joined to.
/// - PV-15: the function has no precondition and never panics.
pub fn mutual_rooms(rooms: &[RoomSeen]) -> (places: Vec<usize>)
    ensures
        places@.map_values(|place: usize| place as int) == spec_mutual_places(rooms@),
        // PV-5 and PV-7. Every place is of a room the account is joined to,
        // and that one of the two names.
        forall|k: int| 0 <= k < places@.len() ==> (#[trigger] places@[k]) < rooms@.len(),
        forall|k: int| 0 <= k < places@.len() ==> rooms@[(#[trigger] places@[k]) as int].joined,
        forall|k: int|
            0 <= k < places@.len() ==> rooms@[(#[trigger] places@[k]) as int].here
                || rooms@[places@[k] as int].said,
        // PV-5. No such room is left out, whichever of the two names it.
        forall|i: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).joined && rooms@[i].here ==> exists|
                k: int,
            |
                0 <= k < places@.len() && (#[trigger] places@[k]) as int == i,
        forall|i: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).joined && rooms@[i].said ==> exists|
                k: int,
            |
                0 <= k < places@.len() && (#[trigger] places@[k]) as int == i,
        // PV-6.
        forall|j: int, k: int|
            0 <= j < k < places@.len() ==> (#[trigger] places@[j]) < (#[trigger] places@[k]),
{
    let mut places: Vec<usize> = Vec::new();
    let mut next: usize = 0;
    while next < rooms.len()
        invariant
            next <= rooms@.len(),
            places@.len() == spec_mutual_places(rooms@.subrange(0, next as int)).len(),
            forall|k: int|
                0 <= k < places@.len() ==> (#[trigger] places@[k]) as int == spec_mutual_places(
                    rooms@.subrange(0, next as int),
                )[k],
        decreases rooms@.len() - next,
    {
        let room = rooms[next];
        proof {
            let read = rooms@.subrange(0, next as int);
            assert(rooms@.subrange(0, next + 1) =~= read.push(room));
            lemma_one_room_more(read, room);
        }
        if room.joined && (room.here || room.said) {
            places.push(next);
        }
        next += 1;
    }
    proof {
        assert(rooms@.subrange(0, next as int) =~= rooms@);
        lemma_places_are_the_mutual_rooms(rooms@);
        let answer = spec_mutual_places(rooms@);
        assert forall|i: int|
            0 <= i < rooms@.len() && spec_mutual(#[trigger] rooms@[i]) implies exists|k: int|
            0 <= k < places@.len() && (#[trigger] places@[k]) as int == i by {
            assert(answer.contains(i));
            let k = choose|k: int| 0 <= k < answer.len() && answer[k] == i;
            assert(places@[k] as int == i);
        }
    }
    places
}

/// Decides whether a device of the person can read what the account sends in
/// an encrypted room they are both in, as kyubi's patched copy of
/// matrix-sdk-crypto 0.20.1 (D444) shares the room keys with a message
/// (`share_strategy.rs`) and hands them to a device that asks
/// (`should_share_key`, `gossiping/machine.rs`).
///
/// - PV-8: under `cross-signed-devices` nothing is sent at all while the
///   account has no identity, while its identity is not verified on this
///   device, or while the person is no longer verified as they were, since
///   their identity changed or the account's own did, told in that order.
///   Under the other two values nothing keeps the whole message.
/// - PV-9: whatever `send_to` says, a blocked device other than the one the
///   account runs on never reads, with a message or by asking, and is said to
///   be blocked wherever a message goes out. Under `cross-signed-devices` any
///   other device then reads exactly when the person's identity signed it; no
///   local trust state but a block counts.
/// - PV-10: under `all-devices` a device reads unless it is blocked, or is a
///   dehydrated one that the person's identity did not sign or whose person
///   is no longer verified as they were.
/// - PV-11: under `verified-devices` a blocked device does not read, one
///   marked as verified or as ignored does, and any other exactly when it is
///   verified by cross-signing.
/// - PV-12: the device the account runs on reads whatever is sent.
/// - PV-16: where a message goes out and a device of the account's own user is
///   not given its key, a device other than this one that the account holds as
///   verified gets the key when it asks, unless it is blocked. A dehydrated
///   device does not ask.
/// - PV-15: the function has no precondition and never panics.
pub fn device_reads(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
) -> (reads: DeviceReads)
    ensures
        reads == spec_device_reads(send_to, own, owner, device),
        // PV-8. When nothing is sent, and what is told of it.
        reads == DeviceReads::NothingSent(Unsent::NoOwnIdentity) <==> send_to == SendTo::CrossSigned
            && own == OwnIdentity::Missing,
        reads == DeviceReads::NothingSent(Unsent::OwnUnverified) <==> send_to == SendTo::CrossSigned
            && own == OwnIdentity::Unverified,
        reads == DeviceReads::NothingSent(Unsent::OwnerChanged) <==> send_to == SendTo::CrossSigned
            && own == OwnIdentity::Verified && owner == OwnerIdentity::Changed,
        // PV-9 to PV-12. When a device reads, under each value.
        send_to == SendTo::CrossSigned ==> (reads == DeviceReads::Reads <==> own
            == OwnIdentity::Verified && owner != OwnerIdentity::Changed && (device.this || (
        device.trust != Trust::Blocked && device.signed && owner != OwnerIdentity::Missing))),
        send_to == SendTo::All ==> (reads == DeviceReads::Reads <==> device.this || (device.trust
            != Trust::Blocked && (device.dehydrated ==> device.signed && owner
            == OwnerIdentity::Current))),
        send_to == SendTo::Verified ==> (reads == DeviceReads::Reads <==> device.this
            || device.trust == Trust::Verified || device.trust == Trust::Ignored || (device.trust
            == Trust::Unset && device.verified)),
        // And why one alone does not, each reason exactly when it is true.
        reads == DeviceReads::Blocked <==> !device.this && device.trust == Trust::Blocked && (
        send_to == SendTo::CrossSigned ==> own == OwnIdentity::Verified && owner
            != OwnerIdentity::Changed),
        reads == DeviceReads::NotVerified <==> send_to == SendTo::Verified && !device.this
            && device.trust == Trust::Unset && !device.verified,
        reads == DeviceReads::IdentityChanged <==> send_to == SendTo::All && !device.this
            && device.trust != Trust::Blocked && device.dehydrated && device.signed && owner
            == OwnerIdentity::Changed,
        reads == DeviceReads::NotSigned ==> !device.signed || owner == OwnerIdentity::Missing,
        // PV-9. The promise of a block, under every value of `send_to`: such a
        // device gets no key, neither with a message nor by asking.
        !device.this && device.trust == Trust::Blocked ==> reads != DeviceReads::Reads && reads
            != DeviceReads::OnRequest,
        // PV-16. When a device gets the keys only by asking: under
        // `cross-signed-devices` one that is not signed, and never a blocked
        // one.
        reads == DeviceReads::OnRequest <==> send_to == SendTo::CrossSigned && own
            == OwnIdentity::Verified && owner != OwnerIdentity::Changed && device.own_user
            && !device.this && !device.dehydrated && (!device.signed || owner
            == OwnerIdentity::Missing) && (device.trust == Trust::Verified || (device.trust
            != Trust::Blocked && device.verified)),
        // And no device that gets any key it asks for is said to get none.
        device.own_user && !device.dehydrated && (device.trust == Trust::Verified || (device.trust
            != Trust::Blocked && device.verified)) ==> reads != DeviceReads::Blocked && reads
            != DeviceReads::NotSigned && reads != DeviceReads::NotVerified && reads
            != DeviceReads::IdentityChanged,
{
    let sent = given_when_sent(send_to, own, owner, device);
    match sent {
        DeviceReads::Reads | DeviceReads::NothingSent(_) => sent,
        _ => if given_when_asked(device) {
            DeviceReads::OnRequest
        } else {
            sent
        },
    }
}

/// PV-8 to PV-12. What a device is given when the account sends a message.
fn given_when_sent(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
) -> (reads: DeviceReads)
    ensures
        reads == spec_given_when_sent(send_to, own, owner, device),
{
    match send_to {
        SendTo::All => if device.this {
            DeviceReads::Reads
        } else {
            reads_all(owner, device)
        },
        SendTo::Verified => if device.this {
            DeviceReads::Reads
        } else {
            reads_verified(device)
        },
        SendTo::CrossSigned => match own {
            OwnIdentity::Missing => DeviceReads::NothingSent(Unsent::NoOwnIdentity),
            OwnIdentity::Unverified => DeviceReads::NothingSent(Unsent::OwnUnverified),
            OwnIdentity::Verified => match owner {
                OwnerIdentity::Changed => DeviceReads::NothingSent(Unsent::OwnerChanged),
                _ if device.this => DeviceReads::Reads,
                _ if matches!(device.trust, Trust::Blocked) => DeviceReads::Blocked,
                OwnerIdentity::Current if device.signed => DeviceReads::Reads,
                _ => DeviceReads::NotSigned,
            },
        },
    }
}

/// PV-10. What `all-devices` gives a device that is not this one.
fn reads_all(owner: OwnerIdentity, device: PersonDevice) -> (reads: DeviceReads)
    ensures
        reads == spec_reads_all(owner, device),
{
    if matches!(device.trust, Trust::Blocked) {
        DeviceReads::Blocked
    } else if !device.dehydrated {
        DeviceReads::Reads
    } else if !device.signed {
        DeviceReads::NotSigned
    } else {
        match owner {
            OwnerIdentity::Missing => DeviceReads::NotSigned,
            OwnerIdentity::Changed => DeviceReads::IdentityChanged,
            OwnerIdentity::Current => DeviceReads::Reads,
        }
    }
}

/// PV-11. What `verified-devices` gives a device that is not this one.
fn reads_verified(device: PersonDevice) -> (reads: DeviceReads)
    ensures
        reads == spec_reads_verified(device),
{
    match device.trust {
        Trust::Blocked => DeviceReads::Blocked,
        Trust::Ignored | Trust::Verified => DeviceReads::Reads,
        Trust::Unset => if device.verified {
            DeviceReads::Reads
        } else {
            DeviceReads::NotVerified
        },
    }
}

/// PV-16. Whether the account gives a device any room key it asks for.
fn given_when_asked(device: PersonDevice) -> (given: bool)
    ensures
        given == spec_given_when_asked(device),
{
    let asks = device.own_user && !device.this && !device.dehydrated;
    match device.trust {
        Trust::Blocked => false,
        Trust::Verified => asks,
        _ => asks && device.verified,
    }
}

/// Decides how many characters of a long text are shown, from its start.
///
/// - PV-13: at most `most_chars` characters and at most `most_lines` lines.
///   `'\n'` stands between two lines, so a text that ends with one has an
///   empty last line; the empty text has no line.
/// - PV-14: no longer beginning keeps to both limits. So the answer is the
///   text's length exactly when all of it does, and a text with too many
///   lines is cut before the line break, not after it.
/// - PV-15: the function has no precondition and never panics.
pub fn text_cut(text: &[char], most_chars: usize, most_lines: usize) -> (shown: usize)
    ensures
        spec_is_cut(text@, most_chars as int, most_lines as int, shown as int),
        // PV-13.
        shown <= text@.len(),
        shown <= most_chars,
        most_lines == 0 ==> shown == 0,
        most_lines == 1 ==> forall|k: int| 0 <= k < shown ==> (#[trigger] text@[k]) != '\n',
        // PV-14. A text that is cut is cut at the limit or before a line
        // break, and one without a line break only at the limit.
        shown < text@.len() ==> shown == most_chars || most_lines == 0 || text@[shown as int]
            == '\n',
        most_lines > 0 && (forall|k: int| 0 <= k < text@.len() ==> (#[trigger] text@[k]) != '\n')
            ==> shown == if text@.len() <= most_chars {
            text@.len()
        } else {
            most_chars as nat
        },
{
    if most_lines == 0 {
        proof {
            lemma_a_cut_goes_no_further(text@, most_chars as int, 0, 0);
        }
        return 0;
    }
    let mut shown: usize = 0;
    // How many line breaks may still be shown.
    let mut left: usize = most_lines - 1;
    while shown < text.len() && shown < most_chars && (text[shown] != '\n' || left > 0)
        invariant
            shown <= text@.len(),
            shown <= most_chars,
            spec_breaks(text@.subrange(0, shown as int)) + left + 1 == most_lines,
            most_lines == 1 ==> forall|k: int| 0 <= k < shown ==> (#[trigger] text@[k]) != '\n',
        decreases text@.len() - shown,
    {
        proof {
            lemma_one_character_more(text@, shown as int);
        }
        if text[shown] == '\n' {
            left -= 1;
        }
        shown += 1;
    }
    proof {
        if shown < text@.len() {
            lemma_one_character_more(text@, shown as int);
        }
        lemma_a_cut_goes_no_further(text@, most_chars as int, most_lines as int, shown as int);
    }
    shown
}

/// Decides how many characters of a field of a profile are shown, from its
/// start: the longest beginning within the limits of D440.
///
/// - PV-17: a biography is cut at 4,000 characters and 60 lines, any other
///   field at 256 characters and one line, each as [`text_cut`] cuts (PV-13,
///   PV-14).
/// - PV-15: the function has no precondition and never panics.
pub fn field_cut(text: &[char], field: Field) -> (shown: usize)
    ensures
        spec_field_cut(text@, field, shown as int),
        // PV-17. The limits in numbers.
        field == Field::Bio ==> spec_is_cut(text@, 4_000, 60, shown as int),
        field == Field::Other ==> spec_is_cut(text@, 256, 1, shown as int),
        // What that is in the text, for a caller that reads no further.
        shown <= text@.len(),
        field == Field::Bio ==> shown <= 4_000,
        field == Field::Other ==> shown <= 256 && forall|k: int|
            0 <= k < shown ==> (#[trigger] text@[k]) != '\n',
        field == Field::Bio && shown < text@.len() ==> shown == 4_000 || text@[shown as int]
            == '\n',
        field == Field::Other && shown < text@.len() ==> shown == 256 || text@[shown as int]
            == '\n',
{
    match field {
        Field::Bio => text_cut(text, BIO_CHARS, BIO_LINES),
        Field::Other => text_cut(text, FIELD_CHARS, FIELD_LINES),
    }
}

/// A room added at the end adds its place, or nothing.
proof fn lemma_one_room_more(rooms: Seq<RoomSeen>, room: RoomSeen)
    ensures
        spec_mutual_places(rooms.push(room)) == if spec_mutual(room) {
            spec_mutual_places(rooms).push(rooms.len() as int)
        } else {
            spec_mutual_places(rooms)
        },
{
    assert(rooms.push(room).drop_last() =~= rooms);
}

/// PV-5 and PV-6. The places are those of the mutual rooms, all of them, and
/// they rise.
proof fn lemma_places_are_the_mutual_rooms(rooms: Seq<RoomSeen>)
    ensures
        forall|k: int|
            0 <= k < spec_mutual_places(rooms).len() ==> 0 <= (#[trigger] spec_mutual_places(
                rooms,
            )[k]) < rooms.len() && spec_mutual(rooms[spec_mutual_places(rooms)[k]]),
        forall|j: int, k: int|
            0 <= j < k < spec_mutual_places(rooms).len() ==> (#[trigger] spec_mutual_places(
                rooms,
            )[j]) < (#[trigger] spec_mutual_places(rooms)[k]),
        forall|i: int|
            0 <= i < rooms.len() && spec_mutual(#[trigger] rooms[i]) ==> spec_mutual_places(
                rooms,
            ).contains(i),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let fewer = rooms.drop_last();
        let before = spec_mutual_places(fewer);
        let places = spec_mutual_places(rooms);
        lemma_places_are_the_mutual_rooms(fewer);
        assert forall|i: int|
            0 <= i < rooms.len() && spec_mutual(#[trigger] rooms[i]) implies places.contains(i) by {
            if i == rooms.len() - 1 {
                assert(places[before.len() as int] == i);
            } else {
                assert(fewer[i] == rooms[i]);
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(places[k] == i);
            }
        }
    }
}

/// How many line breaks one character more brings, from none at the start.
proof fn lemma_one_character_more(text: Seq<char>, shown: int)
    requires
        0 <= shown < text.len(),
    ensures
        spec_breaks(text.subrange(0, 0)) == 0,
        spec_breaks(text.subrange(0, shown + 1)) == spec_breaks(text.subrange(0, shown))
            + if text[shown] == '\n' {
            1nat
        } else {
            0nat
        },
{
    assert(text.subrange(0, shown + 1).drop_last() =~= text.subrange(0, shown));
}

/// A longer beginning has no fewer line breaks.
proof fn lemma_breaks_never_fall(text: Seq<char>, shown: int, longer: int)
    requires
        0 <= shown <= longer <= text.len(),
    ensures
        spec_breaks(text.subrange(0, shown)) <= spec_breaks(text.subrange(0, longer)),
    decreases longer - shown,
{
    if shown < longer {
        lemma_breaks_never_fall(text, shown, longer - 1);
        lemma_one_character_more(text, longer - 1);
    }
}

/// PV-14. Where one character more breaks a limit, every longer beginning does.
proof fn lemma_a_cut_goes_no_further(text: Seq<char>, chars: int, lines: int, shown: int)
    requires
        0 <= shown <= text.len(),
        spec_fits(text, shown, chars, lines),
        shown < text.len() ==> !spec_fits(text, shown + 1, chars, lines),
    ensures
        spec_is_cut(text, chars, lines, shown),
{
    assert forall|longer: int| shown < longer <= text.len() implies !#[trigger] spec_fits(
        text,
        longer,
        chars,
        lines,
    ) by {
        lemma_breaks_never_fall(text, shown + 1, longer);
    }
}

/// The breaks of two texts in a row are those of both.
proof fn lemma_breaks_add_up(first: Seq<char>, rest: Seq<char>)
    ensures
        spec_breaks(first + rest) == spec_breaks(first) + spec_breaks(rest),
    decreases rest.len(),
{
    if rest.len() > 0 {
        lemma_breaks_add_up(first, rest.drop_last());
        assert((first + rest).drop_last() =~= first + rest.drop_last());
    }
}

/// A text without a line break has none, and one of nothing else has as many as
/// it has characters.
proof fn lemma_breaks_of_one_kind(text: Seq<char>)
    ensures
        (forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) != '\n') ==> spec_breaks(text)
            == 0,
        (forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) == '\n') ==> spec_breaks(text)
            == text.len(),
    decreases text.len(),
{
    if text.len() > 0 {
        lemma_breaks_of_one_kind(text.drop_last());
    }
}

/// PV-13 and PV-14. A text whose characters are all line breaks, or none of
/// them, is cut at the nearer limit.
proof fn lemma_cut_of_one_kind(text: Seq<char>, chars: int, lines: int, shown: int)
    requires
        0 <= shown <= text.len(),
        shown <= chars,
        lines >= 1,
        ({
            ||| (forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) != '\n') && (shown
                == text.len() || shown == chars)
            ||| (forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]) == '\n') && shown
                < lines && (shown == text.len() || shown == chars || shown == lines - 1)
        }),
    ensures
        spec_is_cut(text, chars, lines, shown),
{
    lemma_breaks_of_one_kind(text.subrange(0, shown));
    if shown < text.len() {
        lemma_breaks_of_one_kind(text.subrange(0, shown + 1));
    }
    lemma_a_cut_goes_no_further(text, chars, lines, shown);
}

/// A room, for the examples below.
pub closed spec fn spec_room(joined: bool, here: bool, said: bool) -> RoomSeen {
    RoomSeen { joined, here, said }
}

/// A device that nothing is known of but that it is another person's: neither
/// signed nor verified, with no local trust state, not dehydrated.
pub closed spec fn spec_plain_device() -> PersonDevice {
    PersonDevice {
        this: false,
        own_user: false,
        signed: false,
        verified: false,
        trust: Trust::Unset,
        dehydrated: false,
    }
}

/// PV-5 and PV-6 in a list written out: first three rooms the person is in, by
/// the store's word, the server's and both.
pub proof fn lemma_pv5_rooms_in_values()
    ensures
        spec_mutual_places(
            seq![
                spec_room(true, true, false),
                spec_room(true, false, true),
                spec_room(true, true, true),
                // Neither.
                spec_room(true, false, false),
                // Rooms the account is not joined to.
                spec_room(false, false, true),
                spec_room(false, true, true),
                spec_room(true, false, true),
            ],
        ) == seq![0int, 1, 2, 6],
        spec_mutual_places(Seq::empty()) == Seq::<int>::empty(),
{
    let r0 = Seq::<RoomSeen>::empty();
    let r1 = r0.push(spec_room(true, true, false));
    let r2 = r1.push(spec_room(true, false, true));
    let r3 = r2.push(spec_room(true, true, true));
    let r4 = r3.push(spec_room(true, false, false));
    let r5 = r4.push(spec_room(false, false, true));
    let r6 = r5.push(spec_room(false, true, true));
    let r7 = r6.push(spec_room(true, false, true));
    lemma_one_room_more(r0, spec_room(true, true, false));
    lemma_one_room_more(r1, spec_room(true, false, true));
    lemma_one_room_more(r2, spec_room(true, true, true));
    lemma_one_room_more(r3, spec_room(true, false, false));
    lemma_one_room_more(r4, spec_room(false, false, true));
    lemma_one_room_more(r5, spec_room(false, true, true));
    lemma_one_room_more(r6, spec_room(true, false, true));
    assert(r7 =~= seq![
        spec_room(true, true, false),
        spec_room(true, false, true),
        spec_room(true, true, true),
        spec_room(true, false, false),
        spec_room(false, false, true),
        spec_room(false, true, true),
        spec_room(true, false, true),
    ]);
}

/// PV-7. Of two lists that differ only in what the server says, the one has
/// no room more than the other but rooms the account is joined to and that the
/// server names in it.
pub proof fn lemma_pv7_the_servers_word_adds_only_joined_rooms(
    rooms: Seq<RoomSeen>,
    other: Seq<RoomSeen>,
)
    requires
        rooms.len() == other.len(),
        forall|i: int|
            0 <= i < rooms.len() ==> (#[trigger] rooms[i]).joined == (#[trigger] other[i]).joined
                && rooms[i].here == other[i].here,
    ensures
        forall|i: int| #[trigger]
            spec_mutual_places(other).contains(i) && !spec_mutual_places(rooms).contains(i) ==> 0
                <= i < other.len() && other[i].joined && other[i].said && !other[i].here,
{
    lemma_places_are_the_mutual_rooms(rooms);
    lemma_places_are_the_mutual_rooms(other);
    assert forall|i: int| #[trigger]
        spec_mutual_places(other).contains(i) && !spec_mutual_places(rooms).contains(i) implies 0
        <= i < other.len() && other[i].joined && other[i].said && !other[i].here by {
        let places = spec_mutual_places(other);
        let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
        assert(!spec_mutual(rooms[i]));
    }
}

/// PV-9. What blocking a device changes, under every value of `send_to`: a
/// device other than the one the account runs on gets no key any more, with a
/// message or by asking, and is told to be blocked wherever a message goes out;
/// what keeps the whole message back is told as before; and the device the
/// account runs on is not touched. So a block never lets a device read.
pub proof fn lemma_pv9_a_block_holds_under_every_value(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
)
    ensures
        ({
            let before = spec_device_reads(send_to, own, owner, device);
            let blocked = spec_device_reads(
                send_to,
                own,
                owner,
                PersonDevice { trust: Trust::Blocked, ..device },
            );
            &&& !device.this ==> blocked != DeviceReads::Reads && blocked != DeviceReads::OnRequest
            &&& !device.this && !(before is NothingSent) ==> blocked == DeviceReads::Blocked
            &&& before is NothingSent || blocked is NothingSent || device.this ==> blocked == before
        }),
{
}

/// PV-9. Under `cross-signed-devices` no local trust state but a block changes
/// whether a device reads, nor any answer about another person's device. Only
/// an own device marked as verified may be told apart by it, since it gets the
/// key when it asks (PV-16).
pub proof fn lemma_pv9_no_other_trust_counts(
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
    trust: Trust,
)
    requires
        device.trust != Trust::Blocked,
        trust != Trust::Blocked,
    ensures
        spec_device_reads(SendTo::CrossSigned, own, owner, PersonDevice { trust, ..device })
            == DeviceReads::Reads <==> spec_device_reads(SendTo::CrossSigned, own, owner, device)
            == DeviceReads::Reads,
        !device.own_user ==> spec_device_reads(
            SendTo::CrossSigned,
            own,
            owner,
            PersonDevice { trust, ..device },
        ) == spec_device_reads(SendTo::CrossSigned, own, owner, device),
{
}

/// PV-16. Of two devices that differ only in whose they are, the account's own
/// user's or another person's, the answers differ only where the other person's
/// gets no key with a message that goes out for want of a signature, and then
/// the own one, held as verified, gets it by asking. So another person's device
/// never does, and a blocked one is blocked whosever it is.
pub proof fn lemma_pv16_only_a_refusal_of_an_own_device_gives_way(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
)
    ensures
        ({
            let ours = spec_device_reads(
                send_to,
                own,
                owner,
                PersonDevice { own_user: true, ..device },
            );
            let theirs = spec_device_reads(
                send_to,
                own,
                owner,
                PersonDevice { own_user: false, ..device },
            );
            &&& theirs != DeviceReads::OnRequest
            &&& ours != theirs ==> ours == DeviceReads::OnRequest && theirs
                == DeviceReads::NotSigned
            &&& device.trust == Trust::Blocked ==> ours == theirs
            &&& ours == DeviceReads::OnRequest ==> !device.this && !device.dehydrated && (
            device.trust == Trust::Verified || device.verified)
        }),
{
}

/// PV-8 to PV-12 in devices written out: first one its owner did not sign, under
/// each value.
pub proof fn lemma_pv_devices_in_values()
    ensures
        ({
            let device = spec_plain_device();
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::NotSigned
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::NotVerified
        }),
        // One its owner signed, whom the account has not verified.
        ({
            let device = PersonDevice { signed: true, ..spec_plain_device() };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::NotVerified
        }),
        // The same one, blocked: it reads under none.
        ({
            let device = PersonDevice {
                signed: true,
                trust: Trust::Blocked,
                ..spec_plain_device()
            };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Blocked
        }),
        // A blocked one that its owner did not sign, and one of a person
        // without an identity, are blocked rather than unsigned.
        ({
            let device = PersonDevice { trust: Trust::Blocked, ..spec_plain_device() };
            let own = OwnIdentity::Verified;
            &&& spec_device_reads(SendTo::CrossSigned, own, OwnerIdentity::Current, device)
                == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::CrossSigned, own, OwnerIdentity::Missing, device)
                == DeviceReads::Blocked
        }),
        // Where the default lets no message go out, that is told of a blocked
        // device too; under the other two it is blocked.
        ({
            let device = PersonDevice { trust: Trust::Blocked, ..spec_plain_device() };
            let own = OwnIdentity::Unverified;
            let owner = OwnerIdentity::Changed;
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device)
                == DeviceReads::NothingSent(Unsent::OwnUnverified)
            &&& spec_device_reads(SendTo::CrossSigned, OwnIdentity::Verified, owner, device)
                == DeviceReads::NothingSent(Unsent::OwnerChanged)
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Blocked
        }),
        // An account that has not verified itself on this device sends
        // nothing under the default, and does under the other two.
        ({
            let device = PersonDevice { signed: true, ..spec_plain_device() };
            let own = OwnIdentity::Unverified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device)
                == DeviceReads::NothingSent(Unsent::OwnUnverified)
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::NotVerified
        }),
        // A person who is no longer verified as they were: an ordinary device
        // and a dehydrated one.
        ({
            let device = PersonDevice { signed: true, ..spec_plain_device() };
            let stored = PersonDevice { signed: true, dehydrated: true, ..spec_plain_device() };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Changed;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::All, own, owner, stored) == DeviceReads::IdentityChanged
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device)
                == DeviceReads::NothingSent(Unsent::OwnerChanged)
        }),
        // A dehydrated device of a person without an identity.
        ({
            let device = PersonDevice { dehydrated: true, ..spec_plain_device() };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Missing;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::NotSigned
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::NotSigned
        }),
        // The device the account runs on, in an account without an identity.
        ({
            let device = PersonDevice { this: true, own_user: true, ..spec_plain_device() };
            let own = OwnIdentity::Missing;
            let owner = OwnerIdentity::Missing;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device)
                == DeviceReads::NothingSent(Unsent::NoOwnIdentity)
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Reads
        }),
{
}

/// PV-16 in devices of the account's own user written out, none the one it runs
/// on: first one verified by cross-signing and blocked, which gets no key by
/// asking either, and the same device of another person.
pub proof fn lemma_pv16_own_devices_in_values()
    ensures
        ({
            let theirs = PersonDevice {
                signed: true,
                verified: true,
                trust: Trust::Blocked,
                ..spec_plain_device()
            };
            let device = PersonDevice { own_user: true, ..theirs };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::All, own, owner, theirs) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, theirs) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::Verified, own, owner, theirs) == DeviceReads::Blocked
        }),
        // One marked as verified here that the identity did not sign. Where
        // nothing is sent, nothing is told of the device.
        ({
            let device = PersonDevice {
                own_user: true,
                trust: Trust::Verified,
                ..spec_plain_device()
            };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::OnRequest
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::CrossSigned, OwnIdentity::Unverified, owner, device)
                == DeviceReads::NothingSent(Unsent::OwnUnverified)
        }),
        // One that is not held as verified gets none by asking either, blocked
        // or not.
        ({
            let device = PersonDevice { own_user: true, ..spec_plain_device() };
            let blocked = PersonDevice { trust: Trust::Blocked, ..device };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::NotSigned
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::NotVerified
            &&& spec_device_reads(SendTo::All, own, owner, blocked) == DeviceReads::Blocked
        }),
        // A dehydrated one asks for nothing.
        ({
            let device = PersonDevice {
                own_user: true,
                signed: true,
                verified: true,
                trust: Trust::Blocked,
                dehydrated: true,
                ..spec_plain_device()
            };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::Blocked
        }),
{
}

/// PV-13. A text's lines, taken off one at a time: a stretch without a line
/// break is one line, or none when it is empty, and what stands before a break
/// is one line more than what stands after it, of which an empty rest is one.
pub proof fn lemma_pv13_a_break_stands_between_two_lines(first: Seq<char>, rest: Seq<char>)
    requires
        forall|k: int| 0 <= k < first.len() ==> (#[trigger] first[k]) != '\n',
    ensures
        spec_lines(first) == if first.len() == 0 {
            0nat
        } else {
            1nat
        },
        spec_lines(first.push('\n') + rest) == if rest.len() == 0 {
            2nat
        } else {
            1 + spec_lines(rest)
        },
{
    lemma_breaks_of_one_kind(first);
    assert(first.push('\n').drop_last() =~= first);
    lemma_breaks_add_up(first.push('\n'), rest);
}

/// PV-14. Looser limits never show less, so the same limits always show the
/// same.
pub proof fn lemma_pv14_looser_limits_show_no_less(
    text: Seq<char>,
    chars: int,
    lines: int,
    shown: int,
    more_chars: int,
    more_lines: int,
    more_shown: int,
)
    requires
        chars <= more_chars,
        lines <= more_lines,
        spec_is_cut(text, chars, lines, shown),
        spec_is_cut(text, more_chars, more_lines, more_shown),
    ensures
        shown <= more_shown,
{
    if more_shown < shown {
        assert(spec_fits(text, shown, more_chars, more_lines));
    }
}

/// PV-13 and PV-14 in texts written out: the limit of characters, the limit of
/// lines, and how many characters are shown.
pub proof fn lemma_pv14_cuts_in_values()
    ensures
        spec_is_cut("abcdef"@, 4, 1, 4),
        // A text no longer than the limit, and one of wide characters.
        spec_is_cut("abc"@, 4, 1, 3),
        spec_is_cut("abc"@, 3, 1, 3),
        spec_is_cut("é猫x"@, 2, 1, 2),
        // The limit of lines: up to the break, not over it.
        spec_is_cut("ab\ncd"@, 9, 1, 2),
        spec_is_cut("ab\ncd"@, 9, 2, 5),
        spec_is_cut("a\nb\nc"@, 9, 2, 3),
        // Whichever is met first.
        spec_is_cut("ab\ncd"@, 1, 1, 1),
        spec_is_cut("ab\ncd"@, 4, 2, 4),
        // The cut may stand right after a break.
        spec_is_cut("ab\ncd"@, 3, 2, 3),
        // An empty line is a line, also the one after a break at the end and
        // the one before a break at the start.
        spec_is_cut("a\n\nb"@, 9, 2, 2),
        spec_is_cut("ab\n"@, 9, 1, 2),
        spec_is_cut("ab\n"@, 9, 2, 3),
        spec_is_cut("\nab"@, 9, 1, 0),
        // Only `'\n'` is a break.
        spec_is_cut("a\rb"@, 9, 1, 3),
        // Nothing to show, and nothing allowed.
        spec_is_cut(""@, 9, 9, 0),
        spec_is_cut("ab"@, 9, 0, 0),
        spec_is_cut("ab"@, 0, 9, 0),
{
    assert(spec_is_cut("abcdef"@, 4, 1, 4)) by {
        reveal_strlit("abcdef");
        let text = "abcdef"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_one_character_more(text, 3);
        lemma_one_character_more(text, 4);
        lemma_a_cut_goes_no_further(text, 4, 1, 4);
    }
    assert(spec_is_cut("abc"@, 4, 1, 3) && spec_is_cut("abc"@, 3, 1, 3)) by {
        reveal_strlit("abc");
        let text = "abc"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_a_cut_goes_no_further(text, 4, 1, 3);
        lemma_a_cut_goes_no_further(text, 3, 1, 3);
    }
    assert(spec_is_cut("é猫x"@, 2, 1, 2)) by {
        reveal_strlit("é猫x");
        let text = "é猫x"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_a_cut_goes_no_further(text, 2, 1, 2);
    }
    assert(spec_is_cut("ab\ncd"@, 9, 1, 2) && spec_is_cut("ab\ncd"@, 9, 2, 5) && spec_is_cut(
        "ab\ncd"@,
        1,
        1,
        1,
    ) && spec_is_cut("ab\ncd"@, 4, 2, 4) && spec_is_cut("ab\ncd"@, 3, 2, 3)) by {
        reveal_strlit("ab\ncd");
        let text = "ab\ncd"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_one_character_more(text, 3);
        lemma_one_character_more(text, 4);
        lemma_a_cut_goes_no_further(text, 9, 1, 2);
        lemma_a_cut_goes_no_further(text, 9, 2, 5);
        lemma_a_cut_goes_no_further(text, 1, 1, 1);
        lemma_a_cut_goes_no_further(text, 4, 2, 4);
        lemma_a_cut_goes_no_further(text, 3, 2, 3);
    }
    assert(spec_is_cut("a\nb\nc"@, 9, 2, 3)) by {
        reveal_strlit("a\nb\nc");
        let text = "a\nb\nc"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_one_character_more(text, 3);
        lemma_a_cut_goes_no_further(text, 9, 2, 3);
    }
    assert(spec_is_cut("a\n\nb"@, 9, 2, 2)) by {
        reveal_strlit("a\n\nb");
        let text = "a\n\nb"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_a_cut_goes_no_further(text, 9, 2, 2);
    }
    assert(spec_is_cut("ab\n"@, 9, 1, 2) && spec_is_cut("ab\n"@, 9, 2, 3)) by {
        reveal_strlit("ab\n");
        let text = "ab\n"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_a_cut_goes_no_further(text, 9, 1, 2);
        lemma_a_cut_goes_no_further(text, 9, 2, 3);
    }
    assert(spec_is_cut("\nab"@, 9, 1, 0)) by {
        reveal_strlit("\nab");
        let text = "\nab"@;
        lemma_one_character_more(text, 0);
        lemma_a_cut_goes_no_further(text, 9, 1, 0);
    }
    assert(spec_is_cut("a\rb"@, 9, 1, 3)) by {
        reveal_strlit("a\rb");
        let text = "a\rb"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_a_cut_goes_no_further(text, 9, 1, 3);
    }
    assert(spec_is_cut(""@, 9, 9, 0)) by {
        reveal_strlit("");
        let text = ""@;
        lemma_a_cut_goes_no_further(text, 9, 9, 0);
    }
}

/// PV-17 in texts written out, how many characters of a biography and of any
/// other field are shown: first texts of characters as long as the limit, and
/// one longer.
pub proof fn lemma_pv17_fields_in_values()
    ensures
        spec_field_cut(Seq::new(4_000, |k: int| 'a'), Field::Bio, 4_000),
        spec_field_cut(Seq::new(4_001, |k: int| 'a'), Field::Bio, 4_000),
        spec_field_cut(Seq::new(256, |k: int| 'a'), Field::Other, 256),
        spec_field_cut(Seq::new(257, |k: int| 'a'), Field::Other, 256),
        // Lines: 59 breaks part 60 lines, and a 60th begins one too many.
        spec_field_cut(Seq::new(59, |k: int| '\n'), Field::Bio, 59),
        spec_field_cut(Seq::new(60, |k: int| '\n'), Field::Bio, 59),
        spec_field_cut("ab\ncd"@, Field::Bio, 5),
        spec_field_cut("ab\ncd"@, Field::Other, 2),
        // Nothing to show.
        spec_field_cut(""@, Field::Bio, 0),
        spec_field_cut(""@, Field::Other, 0),
{
    lemma_cut_of_one_kind(Seq::new(4_000, |k: int| 'a'), 4_000, 60, 4_000);
    lemma_cut_of_one_kind(Seq::new(4_001, |k: int| 'a'), 4_000, 60, 4_000);
    lemma_cut_of_one_kind(Seq::new(256, |k: int| 'a'), 256, 1, 256);
    lemma_cut_of_one_kind(Seq::new(257, |k: int| 'a'), 256, 1, 256);
    lemma_cut_of_one_kind(Seq::new(59, |k: int| '\n'), 4_000, 60, 59);
    lemma_cut_of_one_kind(Seq::new(60, |k: int| '\n'), 4_000, 60, 59);
    assert(spec_is_cut("ab\ncd"@, 4_000, 60, 5) && spec_is_cut("ab\ncd"@, 256, 1, 2)) by {
        reveal_strlit("ab\ncd");
        let text = "ab\ncd"@;
        lemma_one_character_more(text, 0);
        lemma_one_character_more(text, 1);
        lemma_one_character_more(text, 2);
        lemma_one_character_more(text, 3);
        lemma_one_character_more(text, 4);
        lemma_a_cut_goes_no_further(text, 4_000, 60, 5);
        lemma_a_cut_goes_no_further(text, 256, 1, 2);
    }
    assert(spec_is_cut(""@, 4_000, 60, 0) && spec_is_cut(""@, 256, 1, 0)) by {
        reveal_strlit("");
        lemma_a_cut_goes_no_further(""@, 4_000, 60, 0);
        lemma_a_cut_goes_no_further(""@, 256, 1, 0);
    }
}

/// One account of the window's profile, as the panel may look through it
/// (D442).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Local {
    /// Its slot is empty: the account was removed, or moved to another
    /// profile.
    pub gone: bool,
    /// It is syncing, so it may be asked.
    pub online: bool,
    /// The person is this account's own user.
    pub itself: bool,
    /// Its user is of the person's homeserver.
    pub same_server: bool,
    /// It keeps the person's device list up to date by itself, as far as is
    /// known.
    pub follows: bool,
}

/// Which accounts the panel looks through, as places into the profile's.
#[derive(Clone, PartialEq, Eq)]
pub struct Through {
    /// Those whose shared rooms are listed beside the panel's own, rising.
    pub rooms: Vec<usize>,
    /// The one the devices' names come through.
    pub names: Option<usize>,
}

/// What is known when an account other than the panel's may ask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LookFacts {
    /// It is syncing.
    pub online: bool,
    /// Whether the person is this account's own user.
    pub own: bool,
    /// Whether this account's homeserver offers the mutual-rooms request.
    pub mutual_offered: bool,
    /// Whether this account keeps the person's device list up to date by
    /// itself.
    pub follows: bool,
    /// Whether it is the one the devices' names come through:
    /// [`Through::names`].
    pub names: bool,
    /// Whether it is one of those whose shared rooms are listed:
    /// [`Through::rooms`].
    pub rooms: bool,
}

/// What an account other than the panel's asks its homeserver, each at most
/// once.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LookAsk {
    /// The rooms the server says it shares with the person.
    pub mutual: bool,
    /// The names of the person's devices.
    pub names: bool,
}

/// An account is joined to a room or a space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct In {
    /// A number the shell gives each room, the same through every account.
    pub room: u64,
    /// The account's place among the profile's.
    pub account: usize,
    /// This account knows that the person is in the room too: its own
    /// [`mutual_rooms`] answered it.
    pub person: bool,
}

/// A room that at least one account shares with the person.
#[derive(Clone, PartialEq, Eq)]
pub struct SharedRoom {
    /// The room's number, as in [`In`].
    pub room: u64,
    /// The account it opens as.
    pub opens: usize,
    /// The accounts looked through that are joined to it, rising: its badges.
    pub accounts: Vec<usize>,
}

/// PV-18 and PV-19. Whether the panel looks through other accounts at all:
/// its own is a place of the list, is not gone, and is not the person.
pub closed spec fn spec_looks(view: int, accounts: Seq<Local>) -> bool {
    0 <= view < accounts.len() && !accounts[view].gone && !accounts[view].itself
}

/// PV-18. The places, rising, of the accounts other than `view` that are
/// neither gone nor the person.
pub closed spec fn spec_others(view: int, accounts: Seq<Local>) -> Seq<int>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_others(view, accounts.drop_last());
        let place = accounts.len() - 1;
        if place != view && !accounts.last().gone && !accounts.last().itself {
            before.push(place)
        } else {
            before
        }
    }
}

/// PV-18. The accounts whose shared rooms are listed beside the panel's own.
pub closed spec fn spec_rooms_through(view: int, accounts: Seq<Local>) -> Seq<int> {
    if spec_looks(view, accounts) {
        spec_others(view, accounts)
    } else {
        Seq::empty()
    }
}

/// PV-20. How good a source of the devices' names an account other than the
/// panel's is: 0 where it is none, and otherwise more is better.
pub closed spec fn spec_name_worth(account: Local) -> int {
    if account.gone || !account.same_server {
        0
    } else if account.itself {
        3
    } else if account.follows {
        2
    } else if account.online {
        1
    } else {
        0
    }
}

/// PV-20. The best source of the devices' names among the accounts other than
/// `view`, the first of the best ones.
pub closed spec fn spec_best_source(view: int, accounts: Seq<Local>) -> Option<int>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        None
    } else {
        let before = spec_best_source(view, accounts.drop_last());
        let place = accounts.len() - 1;
        let worth = spec_name_worth(accounts.last());
        let better = match before {
            Some(best) => worth > spec_name_worth(accounts[best]),
            None => worth > 0,
        };
        if place != view && better {
            Some(place)
        } else {
            before
        }
    }
}

/// PV-19 and PV-20. The account the devices' names come through.
pub closed spec fn spec_names_through(view: int, unnamed: bool, accounts: Seq<Local>) -> Option<
    int,
> {
    if unnamed && spec_looks(view, accounts) && !accounts[view].same_server {
        spec_best_source(view, accounts)
    } else {
        None
    }
}

/// An account's place, as a number of the specification.
pub closed spec fn spec_as_place(place: Option<usize>) -> Option<int> {
    match place {
        Some(place) => Some(place as int),
        None => None,
    }
}

/// Decides which accounts of the profile the panel looks through, as places
/// into `accounts`, the profile's in the order of its rail. `view` is the
/// panel's account; `unnamed` says that some device the panel's account lists
/// has no name there.
///
/// - PV-18: the shared rooms are those of every account other than the
///   panel's that is neither gone nor the person, rising; and of none where
///   the panel's account is gone, is the person, or is no place of the list.
/// - PV-19: names are taken through another account only where a device has
///   none, the panel looks through others, and its account is on another
///   homeserver than the person.
/// - PV-20: they come through an account on the person's homeserver that is
///   not gone: the person's own, else one that follows the person's devices,
///   else one that is online; the first of the list among equals. The first
///   two need not be online, since what they know is in their store.
/// - PV-27: the function has no precondition and never panics.
pub fn looked_through(view: usize, unnamed: bool, accounts: &[Local]) -> (through: Through)
    ensures
        through.rooms@.map_values(|place: usize| place as int) == spec_rooms_through(
            view as int,
            accounts@,
        ),
        spec_as_place(through.names) == spec_names_through(view as int, unnamed, accounts@),
        // PV-18. None is the panel's own, gone, or the person, and the panel's
        // own is neither gone nor the person.
        forall|k: int|
            0 <= k < through.rooms@.len() ==> (#[trigger] through.rooms@[k]) < accounts@.len()
                && through.rooms@[k] != view,
        forall|k: int|
            0 <= k < through.rooms@.len() ==> !accounts@[(#[trigger] through.rooms@[k]) as int].gone
                && !accounts@[through.rooms@[k] as int].itself,
        through.rooms@.len() > 0 ==> view < accounts@.len() && !accounts@[view as int].gone
            && !accounts@[view as int].itself,
        // PV-18. No other account is left out, offline ones included.
        view < accounts@.len() && !accounts@[view as int].gone && !accounts@[view as int].itself
            ==> forall|i: int|
            0 <= i < accounts@.len() && i != view && !(#[trigger] accounts@[i]).gone
                && !accounts@[i].itself ==> exists|k: int|
                0 <= k < through.rooms@.len() && (#[trigger] through.rooms@[k]) as int == i,
        // PV-18. Rising, so each once.
        forall|j: int, k: int|
            0 <= j < k < through.rooms@.len() ==> (#[trigger] through.rooms@[j]) < (
            #[trigger] through.rooms@[k]),
        // PV-19. When names are taken through another account.
        through.names is Some ==> unnamed && view < accounts@.len() && !accounts@[view as int].gone
            && !accounts@[view as int].itself && !accounts@[view as int].same_server,
        // PV-20. Who may give them.
        through.names matches Some(k) ==> k < accounts@.len() && k != view
            && !accounts@[k as int].gone && accounts@[k as int].same_server && (
        accounts@[k as int].itself || accounts@[k as int].follows || accounts@[k as int].online),
        // PV-20. Where one may, one does.
        unnamed && view < accounts@.len() && !accounts@[view as int].gone
            && !accounts@[view as int].itself && !accounts@[view as int].same_server ==> forall|
            i: int,
        |
            0 <= i < accounts@.len() && i != view && (#[trigger] accounts@[i]).same_server
                && !accounts@[i].gone && (accounts@[i].itself || accounts@[i].follows
                || accounts@[i].online) ==> through.names is Some,
        // PV-20. No other that may is the person where the one taken is not,
        // nor follows where the one taken neither follows nor is the person.
        through.names matches Some(k) ==> forall|i: int|
            0 <= i < accounts@.len() && i != view && (#[trigger] accounts@[i]).same_server
                && !accounts@[i].gone ==> (accounts@[i].itself ==> accounts@[k as int].itself) && (
            accounts@[i].follows ==> accounts@[k as int].follows || accounts@[k as int].itself),
        // PV-20. And none that stands before it would do as well.
        through.names matches Some(k) ==> forall|i: int|
            0 <= i < k && i != view && (#[trigger] accounts@[i]).same_server && !accounts@[i].gone
                ==> !accounts@[i].itself && (accounts@[i].follows ==> accounts@[k as int].itself)
                && (accounts@[i].online ==> accounts@[k as int].itself
                || accounts@[k as int].follows),
{
    let mut rooms: Vec<usize> = Vec::new();
    let mut names: Option<usize> = None;
    proof {
        lemma_others(view as int, accounts@);
        lemma_best_source(view as int, accounts@);
    }
    if !looks(view, accounts) {
        return Through { rooms, names };
    }
    let elsewhere = unnamed && !accounts[view].same_server;
    let mut next: usize = 0;
    while next < accounts.len()
        invariant
            next <= accounts@.len(),
            rooms@.map_values(|place: usize| place as int) == spec_others(
                view as int,
                accounts@.subrange(0, next as int),
            ),
            spec_as_place(names) == if elsewhere {
                spec_best_source(view as int, accounts@.subrange(0, next as int))
            } else {
                None
            },
        decreases accounts@.len() - next,
    {
        let account = accounts[next];
        proof {
            let read = accounts@.subrange(0, next as int);
            assert(accounts@.subrange(0, next + 1).drop_last() =~= read);
            lemma_best_source(view as int, read);
        }
        if next != view {
            if !account.gone && !account.itself {
                rooms.push(next);
            }
            let least = match names {
                Some(best) => name_worth(accounts[best]),
                None => 0,
            };
            if elsewhere && name_worth(account) > least {
                names = Some(next);
            }
        }
        next += 1;
    }
    proof {
        assert(accounts@.subrange(0, next as int) =~= accounts@);
        let places = spec_others(view as int, accounts@);
        assert forall|k: int| 0 <= k < rooms@.len() implies (#[trigger] rooms@[k]) as int
            == places[k] by {}
        assert forall|i: int|
            0 <= i < accounts@.len() && i != view && !(#[trigger] accounts@[i]).gone
                && !accounts@[i].itself implies exists|k: int|
            0 <= k < rooms@.len() && (#[trigger] rooms@[k]) as int == i by {
            assert(places.contains(i));
        }
    }
    Through { rooms, names }
}

/// PV-18 and PV-19. Whether the panel looks through other accounts at all.
fn looks(view: usize, accounts: &[Local]) -> (looks: bool)
    ensures
        looks == spec_looks(view as int, accounts@),
{
    stays(accounts, view)
}

/// PV-28. Whether an account stands in the profile and is not the person.
fn stays(accounts: &[Local], account: usize) -> (stays: bool)
    ensures
        stays == spec_stays(accounts@, account),
{
    account < accounts.len() && !accounts[account].gone && !accounts[account].itself
}

/// PV-20. How good a source of the devices' names an account is.
fn name_worth(account: Local) -> (worth: u8)
    ensures
        worth as int == spec_name_worth(account),
{
    if account.gone || !account.same_server {
        0
    } else if account.itself {
        3
    } else {
        match (account.follows, account.online) {
            (true, _) => 2,
            (false, true) => 1,
            (false, false) => 0,
        }
    }
}

/// PV-18. The others are the accounts that are neither the panel's, gone nor
/// the person, all of them, and they rise.
proof fn lemma_others(view: int, accounts: Seq<Local>)
    ensures
        forall|i: int| #[trigger]
            spec_others(view, accounts).contains(i) <==> 0 <= i < accounts.len() && i != view
                && !accounts[i].gone && !accounts[i].itself,
        forall|k: int|
            0 <= k < spec_others(view, accounts).len() ==> 0 <= (#[trigger] spec_others(
                view,
                accounts,
            )[k]) < accounts.len() && spec_others(view, accounts)[k] != view
                && !accounts[spec_others(view, accounts)[k]].gone && !accounts[spec_others(
                view,
                accounts,
            )[k]].itself,
        forall|j: int, k: int|
            0 <= j < k < spec_others(view, accounts).len() ==> (#[trigger] spec_others(
                view,
                accounts,
            )[j]) < (#[trigger] spec_others(view, accounts)[k]),
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let fewer = accounts.drop_last();
        let before = spec_others(view, fewer);
        let places = spec_others(view, accounts);
        lemma_others(view, fewer);
        assert forall|i: int| #[trigger]
            places.contains(i) <==> 0 <= i < accounts.len() && i != view && !accounts[i].gone
                && !accounts[i].itself by {
            if places.len() > before.len() {
                assert(places[before.len() as int] == accounts.len() - 1);
            }
            if before.contains(i) {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(places[k] == i);
            }
        }
    }
}

/// PV-20. The best source is an account other than the panel's that has names
/// to give, none is better and none before it as good; and there is none only
/// where no account has any.
proof fn lemma_best_source(view: int, accounts: Seq<Local>)
    ensures
        match spec_best_source(view, accounts) {
            Some(best) => {
                &&& 0 <= best < accounts.len()
                &&& best != view
                &&& spec_name_worth(accounts[best]) > 0
                &&& forall|i: int|
                    0 <= i < accounts.len() && i != view ==> spec_name_worth(#[trigger] accounts[i])
                        <= spec_name_worth(accounts[best])
                &&& forall|i: int|
                    0 <= i < best && i != view ==> spec_name_worth(#[trigger] accounts[i])
                        < spec_name_worth(accounts[best])
            },
            None => forall|i: int|
                0 <= i < accounts.len() && i != view ==> spec_name_worth(#[trigger] accounts[i])
                    == 0,
        },
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let fewer = accounts.drop_last();
        lemma_best_source(view, fewer);
        assert forall|i: int| 0 <= i < accounts.len() - 1 implies #[trigger] accounts[i]
            == fewer[i] by {}
    }
}

/// PV-21 and PV-22. What an account other than the panel's asks.
pub closed spec fn spec_look_asks(cause: Cause, facts: LookFacts) -> LookAsk {
    if !facts.online || facts.own {
        LookAsk { mutual: false, names: false }
    } else {
        match cause {
            Cause::Opened | Cause::Refreshed => LookAsk {
                mutual: facts.mutual_offered && facts.rooms,
                names: facts.names && !facts.follows,
            },
            Cause::KeysAsked => LookAsk { mutual: false, names: facts.names && !facts.follows },
            Cause::Restored => LookAsk { mutual: false, names: false },
        }
    }
}

/// Decides what an account of the profile other than the panel's asks its own
/// homeserver, when its turn in the queue of D332 has come.
///
/// - PV-21: the rooms it shares with the person, exactly when the user opened
///   the panel or asked again, the account is online and one of those whose
///   shared rooms are listed, its server offers the request and the person is
///   not the account's own user.
/// - PV-22: the names of the person's devices, exactly when the user did
///   something (opened, asked again or asked for the devices), the account is
///   online, it is the one the names come through, and it neither follows the
///   person's devices nor is the person.
/// - PV-27: the function has no precondition and never panics.
pub fn look_asks(cause: Cause, facts: LookFacts) -> (ask: LookAsk)
    ensures
        ask == spec_look_asks(cause, facts),
        // PV-21 and PV-22. A restored panel asks nothing through anybody, an
        // account that is offline is not asked, and none asks about itself.
        cause == Cause::Restored || !facts.online || facts.own ==> !ask.mutual && !ask.names,
        // PV-21. The button for the devices asks for no rooms, no server is
        // asked what it does not offer, and none for rooms that would not be
        // listed.
        ask.mutual ==> (cause == Cause::Opened || cause == Cause::Refreshed) && facts.mutual_offered
            && facts.rooms,
        // PV-21. And always otherwise.
        (cause == Cause::Opened || cause == Cause::Refreshed) && facts.online && !facts.own
            && facts.mutual_offered && facts.rooms ==> ask.mutual,
        // PV-22. Only through the account the names come through, and only
        // where its own store does not have them; and always otherwise.
        ask.names ==> facts.names && !facts.follows,
        cause != Cause::Restored && facts.online && !facts.own && facts.names && !facts.follows
            ==> ask.names,
{
    let may = facts.online && !facts.own;
    let names = may && facts.names && !facts.follows;
    match cause {
        Cause::Opened | Cause::Refreshed => LookAsk {
            mutual: may && facts.mutual_offered && facts.rooms,
            names,
        },
        Cause::KeysAsked => LookAsk { mutual: false, names },
        Cause::Restored => LookAsk { mutual: false, names: false },
    }
}

/// The setting `privacy.people.other_accounts` of a profile (D1204): when its other
/// accounts ask their own homeservers about a person whom the panel of one shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OthersAsk {
    /// Never. They give what this computer has of them.
    Never,
    /// Only when the user asks again. The default.
    OnRefresh,
    /// Also when the user opens the view or asks for the devices, of somebody whom
    /// the panel's own account has met (D714).
    Always,
}

/// Decides whether the profile's other accounts take their turns for what the
/// user did in a person's view. `others` is the profile's setting. Where it was
/// not read, the shell gives `OnRefresh`.
///
/// - PV-39: never with `Never`. With `OnRefresh` exactly when the user asks again.
///   With `Always` not for a view that came back; always when the user asks again;
///   and when they open the view or ask for the devices only where the
///   panel's own account has `met` the person: they share a room, or are the
///   same. A link can name anybody, and who sends one may run the server of
///   the person it names. Were every account to ask about them at one click,
///   that server would learn which of its users belongs to the reader (D714).
/// - PV-27: the function has no precondition and never panics.
pub fn others_asked(cause: Cause, met: bool, others: OthersAsk) -> (asked: bool)
    ensures
        asked <==> match others {
            OthersAsk::Never => false,
            OthersAsk::OnRefresh => cause == Cause::Refreshed,
            OthersAsk::Always => cause == Cause::Refreshed || met && cause != Cause::Restored,
        },
        // PV-39. The same by what the user did, and not by the setting.
        cause == Cause::Restored ==> !asked,
        cause == Cause::Refreshed ==> (asked <==> others != OthersAsk::Never),
        cause == Cause::Opened || cause == Cause::KeysAsked ==> (asked <==> others
            == OthersAsk::Always && met),
{
    match cause {
        Cause::Opened | Cause::KeysAsked => match others {
            OthersAsk::Always => met,
            OthersAsk::Never | OthersAsk::OnRefresh => false,
        },
        Cause::Refreshed => match others {
            OthersAsk::Never => false,
            OthersAsk::OnRefresh | OthersAsk::Always => true,
        },
        Cause::Restored => false,
    }
}

/// PV-28. Whether an entry counts: the panel looks through others at all, and
/// the entry is of its own account or of one whose shared rooms are listed.
pub closed spec fn spec_counts(view: int, accounts: Seq<Local>, entry: In) -> bool {
    spec_looks(view, accounts) && (entry.account == view || spec_rooms_through(
        view,
        accounts,
    ).contains(entry.account as int))
}

/// PV-23. The rooms listed, each once: those of the entries that count and say
/// that the person is in the room, in the order of the first such entries.
pub closed spec fn spec_rooms_seen(view: int, accounts: Seq<Local>, seen: Seq<In>) -> Seq<u64>
    decreases seen.len(),
{
    if seen.len() == 0 {
        Seq::empty()
    } else {
        let before = spec_rooms_seen(view, accounts, seen.drop_last());
        let entry = seen.last();
        if spec_counts(view, accounts, entry) && entry.person && !before.contains(entry.room) {
            before.push(entry.room)
        } else {
            before
        }
    }
}

/// PV-24. Whether an entry that counts says that an account is joined to a
/// room, whatever it says of the person.
pub closed spec fn spec_is_in(
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    room: u64,
    account: usize,
) -> bool {
    exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).room == room && seen[i].account == account
            && spec_counts(view, accounts, seen[i])
}

/// PV-24 and PV-25. Whether a room of the answer has the accounts it must
/// have, `within`, and opens as the one it must.
pub closed spec fn spec_is_shared(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    room: u64,
    opens: usize,
    within: Seq<usize>,
) -> bool {
    &&& within.len() > 0
    &&& forall|m: int, n: int|
        0 <= m < n < within.len() ==> (#[trigger] within[m]) < (#[trigger] within[n])
    &&& forall|account: usize| #[trigger]
        within.contains(account) <==> spec_is_in(view as int, accounts, seen, room, account)
    &&& opens == if within.contains(view) {
        view
    } else {
        within[0]
    }
}

/// PV-28, said of one account and not through [`looked_through`]: it stands in
/// the profile and is not the person.
pub closed spec fn spec_stays(accounts: Seq<Local>, account: usize) -> bool {
    account < accounts.len() && !accounts[account as int].gone && !accounts[account as int].itself
}

/// PV-23. Whether an answer lists a room.
pub closed spec fn spec_lists(shared: Seq<SharedRoom>, room: u64) -> bool {
    exists|k: int| 0 <= k < shared.len() && (#[trigger] shared[k]).room == room
}

/// PV-23. Whether some account that stays says that the person is in a room.
pub closed spec fn spec_is_told(accounts: Seq<Local>, seen: Seq<In>, room: u64) -> bool {
    exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).room == room && seen[i].person && spec_stays(
            accounts,
            seen[i].account,
        )
}

/// PV-24. Whether a list has an entry for an account in a room, whatever else
/// it says.
pub closed spec fn spec_has_entry(seen: Seq<In>, room: u64, account: usize) -> bool {
    exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).room == room && seen[i].account == account
}

/// PV-23. Whether some account that stays says that the person is in the one
/// room before any says so of the other.
pub closed spec fn spec_first_before(
    accounts: Seq<Local>,
    seen: Seq<In>,
    one: u64,
    other: u64,
) -> bool {
    exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).room == one && seen[i].person && spec_stays(
            accounts,
            seen[i].account,
        ) && forall|h: int|
            0 <= h <= i && (#[trigger] seen[h]).person && spec_stays(accounts, seen[h].account)
                ==> seen[h].room != other
}

/// Puts together the rooms and spaces the accounts share with the person.
/// `view` is the panel's account, `accounts` the profile's, as
/// [`looked_through`] takes them, and `seen` holds an entry for each account in
/// each room it is joined to, in any order, a repeat changing nothing.
///
/// - PV-28: an entry counts only where the panel looks through others at all,
///   and is of its own account or of one whose shared rooms [`looked_through`]
///   lists. So the answer is empty for a panel whose account is the person, and
///   an account that is gone, or is the person, is in no room of it.
/// - PV-23: a room stands in the answer exactly when some entry of it counts
///   and says that the person is there; once, in the order of the first such
///   entries.
/// - PV-24: a room's accounts are exactly those with an entry of it that counts,
///   whether that account knows of the person or not; each once, rising.
/// - PV-25: a room opens as the panel's account where that one is in it, and
///   otherwise as the first of its accounts.
/// - PV-27: the function has no precondition and never panics.
pub fn shared_rooms(view: usize, accounts: &[Local], seen: &[In]) -> (shared: Vec<SharedRoom>)
    ensures
        shared@.map_values(|shared: SharedRoom| shared.room) == spec_rooms_seen(
            view as int,
            accounts@,
            seen@,
        ),
        forall|k: int|
            0 <= k < shared@.len() ==> spec_is_shared(
                view,
                accounts@,
                seen@,
                (#[trigger] shared@[k]).room,
                shared@[k].opens,
                shared@[k].accounts@,
            ),
        // PV-28. Nothing is listed for a panel whose account is gone, is the
        // person, or is no place of the profile.
        view >= accounts@.len() || accounts@[view as int].gone || accounts@[view as int].itself
            ==> shared@.len() == 0,
        // PV-28. No account that is gone, or is the person, has a badge, and
        // no room opens as one.
        forall|k: int, m: int|
            0 <= k < shared@.len() && 0 <= m < shared@[k].accounts@.len() ==> (
            #[trigger] shared@[k].accounts@[m]) < accounts@.len()
                && !accounts@[shared@[k].accounts@[m] as int].gone
                && !accounts@[shared@[k].accounts@[m] as int].itself,
        forall|k: int|
            0 <= k < shared@.len() ==> (#[trigger] shared@[k]).opens < accounts@.len()
                && !accounts@[shared@[k].opens as int].gone
                && !accounts@[shared@[k].opens as int].itself,
        // PV-23. No room is left out that an account knows the person to be
        // in, whichever account that is.
        view < accounts@.len() && !accounts@[view as int].gone && !accounts@[view as int].itself
            ==> forall|i: int|
            0 <= i < seen@.len() && (#[trigger] seen@[i]).person && spec_stays(
                accounts@,
                seen@[i].account,
            ) ==> spec_lists(shared@, seen@[i].room),
        // PV-23. And none is listed that no account says it of.
        forall|k: int|
            0 <= k < shared@.len() ==> spec_is_told(accounts@, seen@, (#[trigger] shared@[k]).room),
        // PV-23. Each room once, in the order in which they are first told of.
        forall|j: int, k: int|
            0 <= j < k < shared@.len() ==> (#[trigger] shared@[j]).room != (
            #[trigger] shared@[k]).room && spec_first_before(
                accounts@,
                seen@,
                shared@[j].room,
                shared@[k].room,
            ),
        // PV-24. No account that is in a listed room is left out, whether it
        // knows of the person or not.
        forall|k: int, i: int|
            0 <= k < shared@.len() && 0 <= i < seen@.len() && (#[trigger] seen@[i]).room == (
            #[trigger] shared@[k]).room && spec_stays(accounts@, seen@[i].account)
                ==> shared@[k].accounts@.contains(seen@[i].account),
        // PV-24. And none is there without an entry.
        forall|k: int, m: int|
            0 <= k < shared@.len() && 0 <= m < shared@[k].accounts@.len() ==> spec_has_entry(
                seen@,
                shared@[k].room,
                #[trigger] shared@[k].accounts@[m],
            ),
        // PV-24. Each account once, rising.
        forall|k: int, m: int, n: int|
            0 <= k < shared@.len() && 0 <= m < n < shared@[k].accounts@.len() ==> (
            #[trigger] shared@[k].accounts@[m]) < (#[trigger] shared@[k].accounts@[n]),
        // PV-25. The panel's account where it is in the room, and otherwise
        // the least of those that are.
        forall|k: int, m: int|
            0 <= k < shared@.len() && 0 <= m < shared@[k].accounts@.len() && (
            #[trigger] shared@[k].accounts@[m]) == view ==> shared@[k].opens == view,
        forall|k: int|
            0 <= k < shared@.len() ==> (#[trigger] shared@[k]).accounts@.contains(shared@[k].opens),
        forall|k: int, m: int|
            0 <= k < shared@.len() && 0 <= m < shared@[k].accounts@.len() ==> shared@[k].opens
                == view || shared@[k].opens <= #[trigger] shared@[k].accounts@[m],
{
    let mut shared: Vec<SharedRoom> = Vec::new();
    if !looks(view, accounts) {
        proof {
            lemma_nothing_seen(view as int, accounts@, seen@);
        }
        return shared;
    }
    let mut next: usize = 0;
    while next < seen.len()
        invariant
            next <= seen@.len(),
            spec_looks(view as int, accounts@),
            shared@.map_values(|shared: SharedRoom| shared.room) == spec_rooms_seen(
                view as int,
                accounts@,
                seen@.subrange(0, next as int),
            ),
            forall|k: int|
                0 <= k < shared@.len() ==> spec_is_shared(
                    view,
                    accounts@,
                    seen@,
                    (#[trigger] shared@[k]).room,
                    shared@[k].opens,
                    shared@[k].accounts@,
                ),
        decreases seen@.len() - next,
    {
        let entry = seen[next];
        proof {
            assert(seen@.subrange(0, next + 1).drop_last() =~= seen@.subrange(0, next as int));
            lemma_pv28_counts_in_facts(view, accounts@, entry);
        }
        if entry.person && stays(accounts, entry.account) && !lists(&shared, entry.room) {
            let within = accounts_in(accounts, seen, entry.room);
            proof {
                lemma_is_in_in_facts(view, accounts@, seen@, entry.room);
            }
            assert(within@.contains(entry.account));
            let opens = if has(&within, view) {
                view
            } else {
                within[0]
            };
            shared.push(SharedRoom { room: entry.room, opens, accounts: within });
        }
        next += 1;
    }
    proof {
        assert(seen@.subrange(0, next as int) =~= seen@);
        lemma_rooms_seen(view, accounts@, seen@);
        lemma_shared_in_facts(view, accounts@, seen@, shared@);
    }
    shared
}

/// PV-23. Whether a room is listed already.
fn lists(shared: &[SharedRoom], room: u64) -> (listed: bool)
    ensures
        listed == shared@.map_values(|shared: SharedRoom| shared.room).contains(room),
{
    let ghost rooms = shared@.map_values(|shared: SharedRoom| shared.room);
    let mut next: usize = 0;
    while next < shared.len()
        invariant
            next <= shared@.len(),
            rooms == shared@.map_values(|shared: SharedRoom| shared.room),
            forall|k: int| 0 <= k < next ==> (#[trigger] rooms[k]) != room,
        decreases shared@.len() - next,
    {
        if shared[next].room == room {
            assert(rooms[next as int] == room);
            return true;
        }
        next += 1;
    }
    false
}

/// PV-25 and PV-29. Whether an account is one of a list.
fn has(accounts: &[usize], account: usize) -> (has: bool)
    ensures
        has == accounts@.contains(account),
{
    let mut next: usize = 0;
    while next < accounts.len()
        invariant
            next <= accounts@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] accounts@[k]) != account,
        decreases accounts@.len() - next,
    {
        if accounts[next] == account {
            return true;
        }
        next += 1;
    }
    false
}

/// PV-24. The accounts that stay and have an entry of a room, rising: each
/// entry of the room marks its account, and the marked ones are the answer.
fn accounts_in(accounts: &[Local], seen: &[In], room: u64) -> (within: Vec<usize>)
    ensures
        forall|m: int, n: int|
            0 <= m < n < within@.len() ==> (#[trigger] within@[m]) < (#[trigger] within@[n]),
        forall|account: usize| #[trigger]
            within@.contains(account) <==> spec_stays(accounts@, account) && spec_has_entry(
                seen@,
                room,
                account,
            ),
{
    let mut marked: Vec<bool> = Vec::new();
    while marked.len() < accounts.len()
        invariant
            marked@.len() <= accounts@.len(),
            forall|a: int| 0 <= a < marked@.len() ==> !(#[trigger] marked@[a]),
        decreases accounts@.len() - marked@.len(),
    {
        marked.push(false);
    }
    let mut next: usize = 0;
    while next < seen.len()
        invariant
            next <= seen@.len(),
            marked@.len() == accounts@.len(),
            forall|a: usize|
                a < marked@.len() ==> (#[trigger] marked@[a as int] <==> spec_stays(accounts@, a)
                    && spec_has_entry(seen@.subrange(0, next as int), room, a)),
        decreases seen@.len() - next,
    {
        let entry = seen[next];
        proof {
            let read = seen@.subrange(0, next as int);
            assert(seen@.subrange(0, next + 1) =~= read.push(entry));
            lemma_one_entry_more(read, entry, room);
        }
        if entry.room == room && stays(accounts, entry.account) {
            marked.set(entry.account, true);
        }
        next += 1;
    }
    proof {
        assert(seen@.subrange(0, next as int) =~= seen@);
    }
    let mut within: Vec<usize> = Vec::new();
    let mut account: usize = 0;
    while account < marked.len()
        invariant
            account <= marked@.len(),
            forall|m: int| 0 <= m < within@.len() ==> (#[trigger] within@[m]) < account,
            forall|m: int, n: int|
                0 <= m < n < within@.len() ==> (#[trigger] within@[m]) < (#[trigger] within@[n]),
            forall|a: usize| #[trigger] within@.contains(a) <==> a < account && marked@[a as int],
        decreases marked@.len() - account,
    {
        let ghost before = within@;
        if marked[account] {
            proof {
                assert forall|a: usize| #[trigger]
                    before.push(account).contains(a) <==> before.contains(a) || a == account by {
                    lemma_one_account_more(before, account, a);
                }
            }
            within.push(account);
        }
        account += 1;
    }
    within
}

/// An account added at the end is in the list with those before it.
proof fn lemma_one_account_more(before: Seq<usize>, added: usize, account: usize)
    ensures
        before.push(added).contains(account) <==> before.contains(account) || account == added,
{
    let after = before.push(added);
    assert(after[before.len() as int] == added);
    if before.contains(account) {
        let k = choose|k: int| 0 <= k < before.len() && before[k] == account;
        assert(after[k] == account);
    }
}

/// PV-24. An entry added at the end puts its account in its room, and nothing
/// else.
proof fn lemma_one_entry_more(read: Seq<In>, entry: In, room: u64)
    ensures
        forall|account: usize| #[trigger]
            spec_has_entry(read.push(entry), room, account) <==> spec_has_entry(read, room, account)
                || (entry.room == room && entry.account == account),
{
    let more = read.push(entry);
    assert forall|account: usize| #[trigger]
        spec_has_entry(more, room, account) <==> spec_has_entry(read, room, account) || (entry.room
            == room && entry.account == account) by {
        assert(more[read.len() as int] == entry);
        if spec_has_entry(read, room, account) {
            let i = choose|i: int|
                0 <= i < read.len() && (#[trigger] read[i]).room == room && read[i].account
                    == account;
            assert(more[i] == read[i]);
        }
    }
}

/// PV-24 and PV-28. Where the panel looks through others, an account is in a
/// room exactly when it stays and has an entry of it.
proof fn lemma_is_in_in_facts(view: usize, accounts: Seq<Local>, seen: Seq<In>, room: u64)
    requires
        spec_looks(view as int, accounts),
    ensures
        forall|account: usize| #[trigger]
            spec_is_in(view as int, accounts, seen, room, account) <==> spec_stays(
                accounts,
                account,
            ) && spec_has_entry(seen, room, account),
{
    assert forall|i: int| 0 <= i < seen.len() implies (spec_counts(
        view as int,
        accounts,
        #[trigger] seen[i],
    ) <==> spec_stays(accounts, seen[i].account)) by {
        lemma_pv28_counts_in_facts(view, accounts, seen[i]);
    }
}

/// PV-28. A panel that looks through nobody lists nothing.
proof fn lemma_nothing_seen(view: int, accounts: Seq<Local>, seen: Seq<In>)
    requires
        !spec_looks(view, accounts),
    ensures
        spec_rooms_seen(view, accounts, seen) =~= Seq::<u64>::empty(),
    decreases seen.len(),
{
    if seen.len() > 0 {
        lemma_nothing_seen(view, accounts, seen.drop_last());
    }
}

/// PV-23. The rooms seen are those that an account that stays tells of, all of
/// them, each once and in the order in which they are first told of.
proof fn lemma_rooms_seen(view: usize, accounts: Seq<Local>, seen: Seq<In>)
    requires
        spec_looks(view as int, accounts),
    ensures
        ({
            let rooms = spec_rooms_seen(view as int, accounts, seen);
            &&& forall|k: int|
                0 <= k < rooms.len() ==> spec_is_told(accounts, seen, #[trigger] rooms[k])
            &&& forall|i: int|
                0 <= i < seen.len() && (#[trigger] seen[i]).person && spec_stays(
                    accounts,
                    seen[i].account,
                ) ==> rooms.contains(seen[i].room)
            &&& forall|j: int, k: int|
                0 <= j < k < rooms.len() ==> (#[trigger] rooms[j]) != (#[trigger] rooms[k])
                    && spec_first_before(accounts, seen, rooms[j], rooms[k])
        }),
    decreases seen.len(),
{
    if seen.len() > 0 {
        let fewer = seen.drop_last();
        let last = seen.last();
        let before = spec_rooms_seen(view as int, accounts, fewer);
        let rooms = spec_rooms_seen(view as int, accounts, seen);
        lemma_rooms_seen(view, accounts, fewer);
        lemma_pv28_counts_in_facts(view, accounts, last);
        assert forall|i: int|
            0 <= i < seen.len() && (#[trigger] seen[i]).person && spec_stays(
                accounts,
                seen[i].account,
            ) implies rooms.contains(seen[i].room) by {
            let room = seen[i].room;
            if i < fewer.len() {
                assert(fewer[i] == seen[i]);
            }
            if before.contains(room) {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == room;
                assert(rooms[k] == room);
            } else {
                assert(rooms[before.len() as int] == room);
            }
        }
        assert forall|j: int, k: int| 0 <= j < k < rooms.len() implies (#[trigger] rooms[j]) != (
        #[trigger] rooms[k]) && spec_first_before(accounts, seen, rooms[j], rooms[k]) by {
            let one = rooms[j];
            let other = rooms[k];
            let i = if k < before.len() {
                choose|i: int|
                    0 <= i < fewer.len() && (#[trigger] fewer[i]).room == one && fewer[i].person
                        && spec_stays(accounts, fewer[i].account) && forall|h: int|
                        0 <= h <= i && (#[trigger] fewer[h]).person && spec_stays(
                            accounts,
                            fewer[h].account,
                        ) ==> fewer[h].room != other
            } else {
                choose|i: int|
                    0 <= i < fewer.len() && (#[trigger] fewer[i]).room == one && fewer[i].person
                        && spec_stays(accounts, fewer[i].account)
            };
            assert forall|h: int|
                0 <= h <= i && (#[trigger] seen[h]).person && spec_stays(
                    accounts,
                    seen[h].account,
                ) implies seen[h].room != other by {
                assert(seen[h] == fewer[h]);
            }
        }
    }
}

/// PV-23 to PV-25 and PV-28. What the literal clauses of [`shared_rooms`] say,
/// from its answer in the terms of the specification.
proof fn lemma_shared_in_facts(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    shared: Seq<SharedRoom>,
)
    requires
        spec_looks(view as int, accounts),
        shared.map_values(|shared: SharedRoom| shared.room) == spec_rooms_seen(
            view as int,
            accounts,
            seen,
        ),
        forall|k: int|
            0 <= k < shared.len() ==> spec_is_shared(
                view,
                accounts,
                seen,
                (#[trigger] shared[k]).room,
                shared[k].opens,
                shared[k].accounts@,
            ),
    ensures
        forall|k: int|
            0 <= k < shared.len() ==> (#[trigger] shared[k]).room == spec_rooms_seen(
                view as int,
                accounts,
                seen,
            )[k],
        forall|room: u64|
            spec_rooms_seen(view as int, accounts, seen).contains(room) ==> #[trigger] spec_lists(
                shared,
                room,
            ),
        forall|k: int, m: int|
            0 <= k < shared.len() && 0 <= m < shared[k].accounts@.len() ==> spec_stays(
                accounts,
                #[trigger] shared[k].accounts@[m],
            ) && spec_has_entry(seen, shared[k].room, shared[k].accounts@[m]),
        forall|k: int|
            0 <= k < shared.len() ==> (#[trigger] shared[k]).accounts@.contains(shared[k].opens)
                && spec_stays(accounts, shared[k].opens),
        forall|k: int, i: int|
            0 <= k < shared.len() && 0 <= i < seen.len() && (#[trigger] seen[i]).room == (
            #[trigger] shared[k]).room && spec_stays(accounts, seen[i].account)
                ==> shared[k].accounts@.contains(seen[i].account),
{
    assert forall|k: int, m: int|
        0 <= k < shared.len() && 0 <= m < shared[k].accounts@.len() implies spec_stays(
        accounts,
        #[trigger] shared[k].accounts@[m],
    ) && spec_has_entry(seen, shared[k].room, shared[k].accounts@[m]) by {
        lemma_is_in_in_facts(view, accounts, seen, shared[k].room);
        assert(shared[k].accounts@.contains(shared[k].accounts@[m]));
    }
    assert forall|k: int, i: int|
        0 <= k < shared.len() && 0 <= i < seen.len() && (#[trigger] seen[i]).room == (
        #[trigger] shared[k]).room && spec_stays(
            accounts,
            seen[i].account,
        ) implies shared[k].accounts@.contains(seen[i].account) by {
        lemma_is_in_in_facts(view, accounts, seen, shared[k].room);
        assert(spec_has_entry(seen, shared[k].room, seen[i].account));
    }
}

/// PV-29. The account a room opens as: the one chosen where it is in the room,
/// and otherwise the one the room opens as by itself.
pub closed spec fn spec_opens_as(
    accounts: Seq<usize>,
    opens: usize,
    chosen: Option<usize>,
) -> usize {
    match chosen {
        Some(account) => if accounts.contains(account) {
            account
        } else {
            opens
        },
        None => opens,
    }
}

/// Decides as which account a room opens, once the user may have chosen one.
/// `accounts` and `opens` are those of its [`SharedRoom`] as it is now, and
/// `chosen` is the account the user last chose for the room, by a badge or by
/// [`next_account`].
///
/// - PV-29: the chosen account where it is among the room's, and otherwise
///   `opens`, so also where none was chosen.
/// - PV-27: the function has no precondition and never panics.
pub fn opens_as(accounts: &[usize], opens: usize, chosen: Option<usize>) -> (as_account: usize)
    ensures
        as_account == spec_opens_as(accounts@, opens, chosen),
        // PV-29. The user's choice holds while the account is in the room.
        forall|k: int|
            0 <= k < accounts@.len() && chosen == Some(#[trigger] accounts@[k]) ==> as_account
                == accounts@[k],
        // PV-29. Without a choice, or once the account is no longer there, the
        // room opens as it would by itself.
        chosen is None ==> as_account == opens,
        (forall|k: int| 0 <= k < accounts@.len() ==> chosen != Some(#[trigger] accounts@[k]))
            ==> as_account == opens,
{
    match chosen {
        Some(account) if has(accounts, account) => account,
        _ => opens,
    }
}

/// PV-26. The first place an account stands at among those of a room.
pub closed spec fn spec_place_of(accounts: Seq<usize>, at: usize) -> Option<int>
    decreases accounts.len(),
{
    if accounts.len() == 0 {
        None
    } else {
        let before = spec_place_of(accounts.drop_last(), at);
        if before is None && accounts.last() == at {
            Some(accounts.len() - 1)
        } else {
            before
        }
    }
}

/// PV-26. The account after `at`, the first where none is.
pub closed spec fn spec_next_account(accounts: Seq<usize>, at: usize) -> Option<usize> {
    if accounts.len() == 0 {
        None
    } else {
        match spec_place_of(accounts, at) {
            Some(place) => if place + 1 < accounts.len() {
                Some(accounts[place + 1])
            } else {
                Some(accounts[0])
            },
            None => Some(accounts[0]),
        }
    }
}

/// Decides which account a room would open as next, when the user asks for
/// another than `at`, the one [`opens_as`] says it opens as now.
///
/// - PV-26: the one after `at` in the room's order, the first after the last;
///   the first where `at` is not among them; none for an empty list. An
///   account named twice counts where it stands first.
/// - PV-27: the function has no precondition and never panics.
pub fn next_account(accounts: &[usize], at: usize) -> (next: Option<usize>)
    ensures
        next == spec_next_account(accounts@, at),
        // PV-26. None for an empty list alone.
        next is None <==> accounts@.len() == 0,
        // PV-26. From one that has another after it, to that one.
        forall|i: int, after: int|
            0 <= i && after == i + 1 && after < accounts@.len() && (#[trigger] accounts@[i]) == at
                && (forall|j: int| 0 <= j < i ==> (#[trigger] accounts@[j]) != at) ==> next == Some(
                #[trigger] accounts@[after],
            ),
        // PV-26. From the last, or from one not among them, to the first.
        accounts@.len() > 0 && (forall|j: int|
            0 <= j < accounts@.len() - 1 ==> (#[trigger] accounts@[j]) != at) ==> next == Some(
            accounts@[0],
        ),
{
    if accounts.is_empty() {
        return None;
    }
    let mut place: usize = 0;
    while place < accounts.len() && accounts[place] != at
        invariant
            place <= accounts@.len(),
            forall|j: int| 0 <= j < place ==> (#[trigger] accounts@[j]) != at,
        decreases accounts@.len() - place,
    {
        place += 1;
    }
    proof {
        lemma_place_of(accounts@, at);
    }
    if place < accounts.len() - 1 {
        Some(accounts[place + 1])
    } else {
        Some(accounts[0])
    }
}

/// PV-26. The place found is the first one the account stands at, and there is
/// none only where it is not in the list.
proof fn lemma_place_of(accounts: Seq<usize>, at: usize)
    ensures
        match spec_place_of(accounts, at) {
            Some(place) => 0 <= place < accounts.len() && accounts[place] == at && forall|j: int|
                0 <= j < place ==> (#[trigger] accounts[j]) != at,
            None => forall|j: int| 0 <= j < accounts.len() ==> (#[trigger] accounts[j]) != at,
        },
    decreases accounts.len(),
{
    if accounts.len() > 0 {
        let fewer = accounts.drop_last();
        lemma_place_of(fewer, at);
        assert forall|j: int| 0 <= j < fewer.len() implies #[trigger] accounts[j] == fewer[j] by {}
    }
}

/// PV-18 to PV-20. An account that is gone gives nothing more, neither rooms
/// nor names, and takes nothing of another's with it: every other account
/// that was looked through still is, and the names come through the same one
/// if they did not come through it. Where it is the panel's own, nobody is
/// looked through.
pub proof fn lemma_pv18_a_gone_account_takes_only_its_own(
    view: int,
    unnamed: bool,
    accounts: Seq<Local>,
    left: int,
)
    requires
        0 <= left < accounts.len(),
    ensures
        ({
            let after = accounts.update(left, Local { gone: true, ..accounts[left] });
            let rooms = spec_rooms_through(view, accounts);
            let rooms_after = spec_rooms_through(view, after);
            let names = spec_names_through(view, unnamed, accounts);
            let names_after = spec_names_through(view, unnamed, after);
            &&& !rooms_after.contains(left)
            &&& names_after != Some(left)
            &&& left == view ==> rooms_after.len() == 0 && names_after is None
            &&& left != view ==> forall|i: int|
                i != left ==> (#[trigger] rooms_after.contains(i) <==> rooms.contains(i))
            &&& left != view && names != Some(left) ==> names_after == names
        }),
{
    let after = accounts.update(left, Local { gone: true, ..accounts[left] });
    lemma_others(view, accounts);
    lemma_others(view, after);
    lemma_best_source(view, accounts);
    lemma_best_source(view, after);
    assert forall|i: int| 0 <= i < accounts.len() && i != left implies #[trigger] accounts[i]
        == after[i] by {}
}

/// PV-20 and PV-22. Whatever the user did, the names of the account chosen are
/// in its own store, since it is the person or follows their devices, or it
/// asks for them, and never both. So the choice falls on none that has no names
/// and may not ask. Whether its rooms are listed changes nothing of that.
pub proof fn lemma_pv22_names_are_read_or_asked_for(
    view: int,
    accounts: Seq<Local>,
    cause: Cause,
    offered: bool,
    rooms: bool,
)
    ensures
        spec_names_through(view, true, accounts) matches Some(k) ==> 0 <= k < accounts.len() && ({
            let source = accounts[k];
            let facts = LookFacts {
                online: source.online,
                own: source.itself,
                mutual_offered: offered,
                follows: source.follows,
                names: true,
                rooms,
            };
            cause != Cause::Restored ==> (spec_look_asks(cause, facts).names <==> !source.itself
                && !source.follows)
        }),
{
    lemma_best_source(view, accounts);
}

/// PV-18, PV-21 and PV-28. Of a profile's accounts, exactly those ask for
/// their rooms whose answer would then count: other than the panel's, online,
/// neither gone nor the person, and only where the panel looks through others
/// at all.
pub proof fn lemma_pv21_only_what_would_be_listed_is_asked_for(
    view: usize,
    accounts: Seq<Local>,
    other: usize,
    cause: Cause,
    offered: bool,
    names: bool,
    entry: In,
)
    requires
        other < accounts.len(),
        entry.account == other,
    ensures
        ({
            let account = accounts[other as int];
            let facts = LookFacts {
                online: account.online,
                own: account.itself,
                mutual_offered: offered,
                follows: account.follows,
                names,
                rooms: spec_rooms_through(view as int, accounts).contains(other as int),
            };
            let asks = spec_look_asks(cause, facts).mutual;
            &&& asks <==> (cause == Cause::Opened || cause == Cause::Refreshed) && offered
                && account.online && other != view && !account.gone && !account.itself && view
                < accounts.len() && !accounts[view as int].gone && !accounts[view as int].itself
            &&& asks ==> spec_counts(view as int, accounts, entry)
        }),
{
    lemma_others(view as int, accounts);
}

/// PV-21. An account that is online, and whose rooms are listed, asks for them
/// exactly when it would if the panel were its own (PV-3).
pub proof fn lemma_pv21_the_rule_of_the_panels_account(
    cause: Cause,
    facts: LookFacts,
    followed: bool,
)
    requires
        facts.online,
        facts.rooms,
    ensures
        spec_look_asks(cause, facts).mutual == spec_person_asks(
            cause,
            PersonFacts {
                own: facts.own,
                mutual_offered: facts.mutual_offered,
                devices_followed: followed,
            },
        ).mutual,
{
}

/// An account that is online, on another homeserver than the person, and
/// knows nothing of them, for the examples below.
pub closed spec fn spec_plain_local() -> Local {
    Local { gone: false, online: true, itself: false, same_server: false, follows: false }
}

/// PV-18 to PV-20 in a profile written out: the panel's account, one like it,
/// one that is offline, and five on the person's homeserver: online, two that
/// follow the person's devices, the person's own, and one that is gone.
pub proof fn lemma_pv18_to_pv20_in_values()
    ensures
        ({
            let plain = spec_plain_local();
            let near = Local { same_server: true, ..plain };
            let follows = Local { same_server: true, follows: true, online: false, ..plain };
            let person = Local { same_server: true, itself: true, online: false, ..plain };
            let accounts = seq![
                plain,
                plain,
                Local { online: false, ..plain },
                near,
                follows,
                follows,
                person,
                Local { gone: true, ..person },
            ];
            &&& spec_rooms_through(0, accounts) == seq![1int, 2, 3, 4, 5]
            &&& spec_rooms_through(3, accounts) == seq![
                0int,
                1,
                2,
                4,
                5,
            ]
            // The panel's account is the person, is gone, or is no place.
            &&& spec_rooms_through(6, accounts) == Seq::<int>::empty()
            &&& spec_rooms_through(7, accounts) == Seq::<int>::empty()
            &&& spec_rooms_through(8, accounts) == Seq::<
                int,
            >::empty()
            // The names: the person's own account, else the first that
            // follows, else one that is online, else none.
            &&& spec_names_through(0, true, accounts) == Some(6int)
            &&& spec_names_through(0, true, accounts.take(6)) == Some(4int)
            &&& spec_names_through(0, true, accounts.take(4)) == Some(3int)
            &&& spec_names_through(0, true, accounts.take(3)) == None::<
                int,
            >
            // Every device has a name, or the panel's account is on the
            // person's homeserver or is the person.
            &&& spec_names_through(0, false, accounts) == None::<int>
            &&& spec_names_through(3, true, accounts) == None::<int>
            &&& spec_names_through(6, true, accounts) == None::<int>
        }),
        // One on the person's homeserver that is offline and does not follow
        // has no names and cannot ask.
        ({
            let plain = spec_plain_local();
            let away = Local { same_server: true, online: false, ..plain };
            &&& spec_names_through(0, true, seq![plain, away]) == None::<int>
            &&& spec_names_through(1, true, seq![Local { online: true, ..away }, plain]) == Some(
                0int,
            )
        }),
{
    let plain = spec_plain_local();
    let near = Local { same_server: true, ..plain };
    let follows = Local { same_server: true, follows: true, online: false, ..plain };
    let person = Local { same_server: true, itself: true, online: false, ..plain };
    let accounts = seq![
        plain,
        plain,
        Local { online: false, ..plain },
        near,
        follows,
        follows,
        person,
        Local { gone: true, ..person },
    ];
    let away = Local { same_server: true, online: false, ..plain };
    lemma_best_source(0, accounts);
    lemma_best_source(0, accounts.take(6));
    lemma_best_source(0, accounts.take(4));
    lemma_best_source(0, accounts.take(3));
    lemma_best_source(0, seq![plain, away]);
    lemma_best_source(1, seq![Local { online: true, ..away }, plain]);
    reveal_with_fuel(spec_others, 9);
}

/// PV-28. Whether an entry counts, in the facts of the two accounts alone: the
/// panel's is a place of the profile, neither gone nor the person, and so is
/// the entry's.
pub proof fn lemma_pv28_counts_in_facts(view: usize, accounts: Seq<Local>, entry: In)
    ensures
        spec_counts(view as int, accounts, entry) <==> view < accounts.len()
            && !accounts[view as int].gone && !accounts[view as int].itself && entry.account
            < accounts.len() && !accounts[entry.account as int].gone
            && !accounts[entry.account as int].itself,
{
    lemma_others(view as int, accounts);
}

/// PV-28. An account that leaves takes its entries with it, at once and
/// although the caller still holds them: the answer is the one for a list
/// without them, and every other entry counts as before.
pub proof fn lemma_pv28_an_account_that_leaves_takes_its_entries(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    left: usize,
)
    requires
        left < accounts.len(),
        left != view,
    ensures
        ({
            let after = accounts.update(left as int, Local { gone: true, ..accounts[left as int] });
            let kept = seen.filter(|entry: In| entry.account != left);
            &&& spec_rooms_seen(view as int, after, seen) == spec_rooms_seen(
                view as int,
                accounts,
                kept,
            )
            &&& forall|room: u64, account: usize| #[trigger]
                spec_is_in(view as int, after, seen, room, account) <==> account != left
                    && spec_is_in(view as int, accounts, seen, room, account)
        }),
    decreases seen.len(),
{
    let gone = Local { gone: true, ..accounts[left as int] };
    let after = accounts.update(left as int, gone);
    let stays = |entry: In| entry.account != left;
    reveal(Seq::filter);
    if seen.len() > 0 {
        let fewer = seen.drop_last();
        let last = seen.last();
        lemma_pv28_an_account_that_leaves_takes_its_entries(view, accounts, fewer, left);
        lemma_pv28_counts_in_facts(view, accounts, last);
        lemma_pv28_counts_in_facts(view, after, last);
        assert(fewer.filter(stays).push(last).drop_last() =~= fewer.filter(stays));
    }
    assert forall|room: u64, account: usize| #[trigger]
        spec_is_in(view as int, after, seen, room, account) <==> account != left && spec_is_in(
            view as int,
            accounts,
            seen,
            room,
            account,
        ) by {
        assert forall|i: int| 0 <= i < seen.len() implies (spec_counts(
            view as int,
            after,
            #[trigger] seen[i],
        ) <==> seen[i].account != left && spec_counts(view as int, accounts, seen[i])) by {
            lemma_pv28_counts_in_facts(view, accounts, seen[i]);
            lemma_pv28_counts_in_facts(view, after, seen[i]);
        }
    }
}

/// PV-24 and PV-25. A room's accounts and the one it opens as are the only
/// ones that meet the rule.
pub proof fn lemma_pv24_only_one_answer(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    room: u64,
    opens: usize,
    within: Seq<usize>,
    other_opens: usize,
    other_within: Seq<usize>,
)
    requires
        spec_is_shared(view, accounts, seen, room, opens, within),
        spec_is_shared(view, accounts, seen, room, other_opens, other_within),
    ensures
        within == other_within,
        opens == other_opens,
{
    lemma_rising_lists_are_equal(within, other_within);
}

/// Two rising lists of the same accounts are one list.
proof fn lemma_rising_lists_are_equal(one: Seq<usize>, other: Seq<usize>)
    requires
        forall|m: int, n: int| 0 <= m < n < one.len() ==> (#[trigger] one[m]) < (#[trigger] one[n]),
        forall|m: int, n: int|
            0 <= m < n < other.len() ==> (#[trigger] other[m]) < (#[trigger] other[n]),
        forall|account: usize| #[trigger] one.contains(account) <==> other.contains(account),
    ensures
        one == other,
    decreases one.len(),
{
    if one.len() == 0 {
        if other.len() > 0 {
            assert(one.contains(other[0]));
        }
    } else {
        assert(one.contains(one.last()));
        assert(one.contains(other.last()));
        let fewer = one.drop_last();
        let other_fewer = other.drop_last();
        assert forall|account: usize| #[trigger]
            fewer.contains(account) <==> other_fewer.contains(account) by {
            assert(one =~= fewer.push(one.last()));
            assert(other =~= other_fewer.push(other.last()));
            assert(one.contains(account) <==> other.contains(account));
        }
        lemma_rising_lists_are_equal(fewer, other_fewer);
        assert(other =~= other_fewer.push(other.last()));
    }
}

/// PV-23 to PV-25 and PV-28 in a list written out. The profile is three plain
/// accounts, one that is gone and one that is the person. One entry is given
/// twice; room 3 is known to be shared by account 1 alone, though account 2
/// has an entry of it first; room 5 is known to be shared by nobody, and rooms
/// 8 and 6 only by the account that is gone and by the person's own.
pub proof fn lemma_pv23_to_pv25_in_values()
    ensures
        ({
            let plain = spec_plain_local();
            let accounts = seq![
                plain,
                plain,
                Local { online: false, ..plain },
                Local { gone: true, ..plain },
                Local { itself: true, same_server: true, ..plain },
            ];
            let seen = seq![
                In { room: 3, account: 2, person: false },
                In { room: 7, account: 2, person: true },
                In { room: 5, account: 0, person: false },
                In { room: 8, account: 3, person: true },
                In { room: 7, account: 0, person: false },
                In { room: 7, account: 2, person: true },
                In { room: 9, account: 1, person: true },
                In { room: 6, account: 4, person: true },
                In { room: 3, account: 1, person: true },
                In { room: 3, account: 3, person: true },
                In { room: 3, account: 4, person: true },
                In { room: 7, account: 5, person: true },
            ];
            &&& spec_rooms_seen(0, accounts, seen) == seq![7u64, 9, 3]
            &&& spec_is_shared(0, accounts, seen, 7, 0, seq![0usize, 2])
            &&& spec_is_shared(0, accounts, seen, 9, 1, seq![1usize])
            &&& spec_is_shared(
                0,
                accounts,
                seen,
                3,
                1,
                seq![1usize, 2],
            )
            // Through another account, the same rooms open as that one.
            &&& spec_rooms_seen(2, accounts, seen) == seq![7u64, 9, 3]
            &&& spec_is_shared(2, accounts, seen, 7, 2, seq![0usize, 2])
            &&& spec_is_shared(2, accounts, seen, 9, 1, seq![1usize])
            &&& spec_is_shared(
                2,
                accounts,
                seen,
                3,
                2,
                seq![1usize, 2],
            )
            // The panel's account is gone, is the person, or is no place.
            &&& spec_rooms_seen(3, accounts, seen) == Seq::<u64>::empty()
            &&& spec_rooms_seen(4, accounts, seen) == Seq::<u64>::empty()
            &&& spec_rooms_seen(5, accounts, seen) == Seq::<u64>::empty()
            &&& spec_rooms_seen(0, accounts, Seq::empty()) == Seq::<u64>::empty()
        }),
{
    let accounts = spec_example_accounts();
    let seen = spec_example_seen();
    lemma_example_through(0);
    lemma_example_through(2);
    lemma_nothing_seen(3, accounts, seen);
    lemma_nothing_seen(4, accounts, seen);
    lemma_nothing_seen(5, accounts, seen);
}

/// The profile of [`lemma_pv23_to_pv25_in_values`].
spec fn spec_example_accounts() -> Seq<Local> {
    let plain = spec_plain_local();
    seq![
        plain,
        plain,
        Local { online: false, ..plain },
        Local { gone: true, ..plain },
        Local { itself: true, same_server: true, ..plain },
    ]
}

/// The entries of [`lemma_pv23_to_pv25_in_values`].
spec fn spec_example_seen() -> Seq<In> {
    seq![
        In { room: 3, account: 2, person: false },
        In { room: 7, account: 2, person: true },
        In { room: 5, account: 0, person: false },
        In { room: 8, account: 3, person: true },
        In { room: 7, account: 0, person: false },
        In { room: 7, account: 2, person: true },
        In { room: 9, account: 1, person: true },
        In { room: 6, account: 4, person: true },
        In { room: 3, account: 1, person: true },
        In { room: 3, account: 3, person: true },
        In { room: 3, account: 4, person: true },
        In { room: 7, account: 5, person: true },
    ]
}

/// PV-23. The rooms of the entries up to one, from those of the entries before
/// it.
proof fn lemma_one_entry_read(view: int, accounts: Seq<Local>, seen: Seq<In>, next: int)
    requires
        0 <= next < seen.len(),
    ensures
        ({
            let before = spec_rooms_seen(view, accounts, seen.take(next));
            let entry = seen[next];
            spec_rooms_seen(view, accounts, seen.take(next + 1)) == if spec_counts(
                view,
                accounts,
                entry,
            ) && entry.person && !before.contains(entry.room) {
                before.push(entry.room)
            } else {
                before
            }
        }),
{
    assert(seen.take(next + 1).drop_last() =~= seen.take(next));
}

/// PV-23 to PV-25. The example's answer through one of its accounts that
/// stays, which all have the same rooms.
proof fn lemma_example_through(view: usize)
    requires
        view == 0 || view == 2,
    ensures
        ({
            let accounts = spec_example_accounts();
            let seen = spec_example_seen();
            &&& spec_rooms_seen(view as int, accounts, seen) == seq![7u64, 9, 3]
            &&& spec_is_shared(view, accounts, seen, 7, view, seq![0usize, 2])
            &&& spec_is_shared(view, accounts, seen, 9, 1, seq![1usize])
            &&& spec_is_shared(
                view,
                accounts,
                seen,
                3,
                if view == 2 {
                    2
                } else {
                    1
                },
                seq![1usize, 2],
            )
        }),
{
    let accounts = spec_example_accounts();
    let seen = spec_example_seen();
    assert forall|i: int| 0 <= i < seen.len() implies (spec_counts(
        view as int,
        accounts,
        #[trigger] seen[i],
    ) <==> seen[i].account < 3) by {
        lemma_pv28_counts_in_facts(view, accounts, seen[i]);
    }
    let two = seq![0usize, 2];
    let alone = seq![1usize];
    let both = seq![1usize, 2];
    assert(two[0] == 0 && two[1] == 2 && alone[0] == 1 && both[0] == 1 && both[1] == 2);
    // The rooms, entry by entry.
    let none = Seq::<u64>::empty();
    let one = none.push(7);
    let more = one.push(9);
    let all = more.push(3);
    assert(one[0] == 7 && more[0] == 7 && all[0] == 7 && all[2] == 3);
    lemma_one_entry_read(view as int, accounts, seen, 0);
    lemma_one_entry_read(view as int, accounts, seen, 1);
    lemma_one_entry_read(view as int, accounts, seen, 2);
    lemma_one_entry_read(view as int, accounts, seen, 3);
    lemma_one_entry_read(view as int, accounts, seen, 4);
    lemma_one_entry_read(view as int, accounts, seen, 5);
    lemma_one_entry_read(view as int, accounts, seen, 6);
    lemma_one_entry_read(view as int, accounts, seen, 7);
    lemma_one_entry_read(view as int, accounts, seen, 8);
    lemma_one_entry_read(view as int, accounts, seen, 9);
    lemma_one_entry_read(view as int, accounts, seen, 10);
    lemma_one_entry_read(view as int, accounts, seen, 11);
}

/// PV-26 and PV-29. What a press answers is what the room then opens as: the
/// next account is always one of the room's, so choosing it takes effect,
/// whatever was chosen before.
pub proof fn lemma_pv29_a_press_takes_effect(
    accounts: Seq<usize>,
    opens: usize,
    chosen: Option<usize>,
)
    ensures
        ({
            let now = spec_opens_as(accounts, opens, chosen);
            spec_next_account(accounts, now) matches Some(next) ==> spec_opens_as(
                accounts,
                opens,
                Some(next),
            ) == next
        }),
{
    let now = spec_opens_as(accounts, opens, chosen);
    lemma_place_of(accounts, now);
}

/// PV-25 and PV-29. A room of the answer always opens as one of its accounts,
/// whatever the user chose and whoever left since.
pub proof fn lemma_pv29_a_room_opens_as_one_of_its_own(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    room: u64,
    opens: usize,
    within: Seq<usize>,
    chosen: Option<usize>,
)
    requires
        spec_is_shared(view, accounts, seen, room, opens, within),
    ensures
        within.contains(spec_opens_as(within, opens, chosen)),
        spec_is_in(view as int, accounts, seen, room, spec_opens_as(within, opens, chosen)),
{
}

/// PV-29 in lists written out: none chosen, one in the room, one that is not,
/// and one chosen in a list without any.
pub proof fn lemma_pv29_in_values()
    ensures
        spec_opens_as(seq![0usize, 2, 5], 2, None) == 2,
        spec_opens_as(seq![0usize, 2, 5], 2, Some(5)) == 5,
        spec_opens_as(seq![0usize, 2, 5], 2, Some(0)) == 0,
        spec_opens_as(seq![0usize, 2, 5], 2, Some(2)) == 2,
        // The account chosen is not in the room: not the next one, nor the
        // first.
        spec_opens_as(seq![0usize, 2, 5], 2, Some(4)) == 2,
        spec_opens_as(Seq::empty(), 2, Some(5)) == 2,
{
}

/// PV-26. The account reached from `at` by asking for the next one `times`
/// times.
pub closed spec fn spec_after_presses(accounts: Seq<usize>, at: usize, times: nat) -> Option<usize>
    decreases times,
{
    if times == 0 {
        Some(at)
    } else {
        match spec_after_presses(accounts, at, (times - 1) as nat) {
            Some(before) => spec_next_account(accounts, before),
            None => None,
        }
    }
}

/// PV-26. From the first account of a room, whose accounts stand there once
/// each, every one is reached in its order, and then the first again.
pub proof fn lemma_pv26_every_account_comes_round(accounts: Seq<usize>, times: nat)
    requires
        times < accounts.len(),
        forall|j: int, k: int|
            0 <= j < k < accounts.len() ==> (#[trigger] accounts[j]) != (#[trigger] accounts[k]),
    ensures
        spec_after_presses(accounts, accounts[0], times) == Some(accounts[times as int]),
        spec_after_presses(accounts, accounts[0], accounts.len()) == Some(accounts[0]),
{
    lemma_after_presses(accounts, times);
    lemma_after_presses(accounts, (accounts.len() - 1) as nat);
    lemma_place_of(accounts, accounts.last());
}

/// PV-26. From the first account, so many presses reach the one at that place.
proof fn lemma_after_presses(accounts: Seq<usize>, times: nat)
    requires
        times < accounts.len(),
        forall|j: int, k: int|
            0 <= j < k < accounts.len() ==> (#[trigger] accounts[j]) != (#[trigger] accounts[k]),
    ensures
        spec_after_presses(accounts, accounts[0], times) == Some(accounts[times as int]),
    decreases times,
{
    if times > 0 {
        lemma_after_presses(accounts, (times - 1) as nat);
        lemma_place_of(accounts, accounts[times - 1]);
    }
}

/// PV-26 in lists written out.
pub proof fn lemma_pv26_next_in_values()
    ensures
        spec_next_account(seq![2usize, 5, 7], 2) == Some(5usize),
        spec_next_account(seq![2usize, 5, 7], 5) == Some(7usize),
        spec_next_account(seq![2usize, 5, 7], 7) == Some(2usize),
        // Not among them: the first, not the next greater one.
        spec_next_account(seq![2usize, 5, 7], 4) == Some(2usize),
        spec_next_account(seq![5usize], 5) == Some(5usize),
        spec_next_account(Seq::empty(), 5) == None::<usize>,
{
    reveal_with_fuel(spec_place_of, 4);
}

/// Which way an act on a device goes (D444).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockAct {
    /// The device is to be blocked.
    Set,
    /// Its block is to be lifted.
    Lift,
}

/// Whether an account has asked its homeserver for the person's devices, for
/// the act it is on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DevicesAsked {
    /// It has not.
    Not,
    /// It has, and the answer is in its store.
    Answered,
    /// It has, and got no answer it could use.
    Failed,
}

/// Why an account cannot set a block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockFailure {
    /// It does not know the device, and is not syncing, so it does not ask.
    Offline,
    /// It does not know the device, and its request for the person's devices
    /// failed.
    RequestFailed,
    /// It asked for the person's devices, and this one was not among them.
    NotListed,
    /// Its store cannot be read.
    Store,
}

/// What an account's store holds of a device.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The store cannot be read.
    Unreadable,
    /// It does not have the device.
    Missing,
    /// It has the device, in this local trust state.
    Known(Trust),
}

/// What an account does next to set or lift a block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BlockStep {
    /// Nothing: the device is as the user wants it.
    Done,
    /// Nothing more: the act does not count any longer.
    Dropped,
    /// Set its local trust state to [`Trust::Blocked`].
    SetBlocked,
    /// Set its local trust state to [`Trust::Unset`].
    SetUnset,
    /// Ask the homeserver for the person's devices, and then decide again.
    AskDevices,
    /// Stop, and say why.
    GiveUp(BlockFailure),
}

/// PV-30. Whether the person is the user of an account that stands in the
/// profile, so that the device is one of the user's own.
pub closed spec fn spec_is_us(accounts: Seq<Local>) -> bool {
    exists|i: int| 0 <= i < accounts.len() && !(#[trigger] accounts[i]).gone && accounts[i].itself
}

/// PV-30. What the button of a device does. One of the account's own user has
/// none. On any other it lifts the block the account has set, whoever the
/// person is, and sets one only where the person is no user of the profile's.
pub closed spec fn spec_block_button(accounts: Seq<Local>, device: PersonDevice) -> Option<
    BlockAct,
> {
    if device.this || device.own_user {
        None
    } else if device.trust == Trust::Blocked {
        Some(BlockAct::Lift)
    } else if spec_is_us(accounts) {
        None
    } else {
        Some(BlockAct::Set)
    }
}

/// Decides whether a device of the person has a button that blocks it, and
/// what a press does, from what the panel's account knows of the device.
/// `accounts` is the profile's, as [`looked_through`] takes it.
///
/// - PV-30: a device of the account's own user has none, the one it runs on
///   among them. Any other that this account blocks has one that lifts the
///   block, whoever the person is: an account may say only after the block was
///   set that the person is its user. One that is not blocked has a button that
///   sets a block, unless the person is the user of an account that stands in
///   the profile; then it has none. A dehydrated device is like any other, and
///   nothing else that is true of a device counts.
/// - So asked with the trust [`Trust::Unset`] it says whether a block may be
///   set on the device at all: exactly where the answer is [`BlockAct::Set`].
/// - PV-37: the function has no precondition and never panics.
pub fn block_button(accounts: &[Local], device: PersonDevice) -> (button: Option<BlockAct>)
    ensures
        button == spec_block_button(accounts@, device),
        // PV-30. When it lifts a block: the profile has no say in it.
        button == Some(BlockAct::Lift) <==> device.trust == Trust::Blocked && !device.own_user
            && !device.this,
        // PV-30. When it sets one: on nobody's device who is the user of an
        // account that stands in the profile. In every other case there is none.
        button == Some(BlockAct::Set) <==> device.trust != Trust::Blocked && !device.own_user
            && !device.this && forall|i: int|
            0 <= i < accounts@.len() ==> (#[trigger] accounts@[i]).gone || !accounts@[i].itself,
{
    if device.this || device.own_user {
        return None;
    }
    match device.trust {
        Trust::Blocked => Some(BlockAct::Lift),
        _ if is_us(accounts) => None,
        _ => Some(BlockAct::Set),
    }
}

/// PV-30. Whether the person is the user of an account that stands in the
/// profile.
fn is_us(accounts: &[Local]) -> (us: bool)
    ensures
        us == spec_is_us(accounts@),
{
    let mut next: usize = 0;
    while next < accounts.len()
        invariant
            next <= accounts@.len(),
            forall|i: int| 0 <= i < next ==> (#[trigger] accounts@[i]).gone || !accounts@[i].itself,
        decreases accounts@.len() - next,
    {
        if !accounts[next].gone && accounts[next].itself {
            return true;
        }
        next += 1;
    }
    false
}

/// PV-30 with PV-9. A button does what it says. Once it set a block the device
/// gets no key, whatever `send_to` says, and the button lifts it, whatever the
/// profile has become by then (`later`): so no block it set is without a way
/// back (B388). Once it lifted one the device is not said to be blocked, and the
/// button sets one again, or is gone where the person is the user of an account
/// that stands in the profile. A device it is not offered for has none after a
/// lift either, and has one that lifts, should it be blocked all the same,
/// unless it is the account's own user's.
pub proof fn lemma_pv30_a_button_does_what_it_says(
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    accounts: Seq<Local>,
    later: Seq<Local>,
    device: PersonDevice,
)
    ensures
        ({
            let blocked = PersonDevice { trust: Trust::Blocked, ..device };
            let lifted = PersonDevice { trust: Trust::Unset, ..device };
            match spec_block_button(accounts, device) {
                Some(BlockAct::Set) => {
                    let reads = spec_device_reads(send_to, own, owner, blocked);
                    &&& reads == DeviceReads::Blocked || reads is NothingSent
                    &&& spec_block_button(later, blocked) == Some(BlockAct::Lift)
                    &&& spec_block_button(accounts, lifted) == Some(BlockAct::Set)
                },
                Some(BlockAct::Lift) => {
                    let us = exists|i: int|
                        0 <= i < accounts.len() && !(#[trigger] accounts[i]).gone
                            && accounts[i].itself;
                    &&& spec_device_reads(send_to, own, owner, lifted) != DeviceReads::Blocked
                    &&& us ==> spec_block_button(accounts, lifted) is None
                    &&& !us ==> spec_block_button(accounts, lifted) == Some(BlockAct::Set)
                },
                None => {
                    let own_user = device.this || device.own_user;
                    &&& spec_block_button(accounts, lifted) is None
                    &&& own_user ==> spec_block_button(later, blocked) is None
                    &&& !own_user ==> spec_block_button(later, blocked) == Some(BlockAct::Lift)
                },
            }
        }),
{
}

/// PV-30 in devices written out: another person's, each way it may be, the
/// account's own user's, and that of another account's user.
pub proof fn lemma_pv30_buttons_in_values()
    ensures
        ({
            let device = spec_plain_device();
            let accounts = seq![spec_plain_local()];
            let set = Some(BlockAct::Set);
            &&& spec_block_button(accounts, device) == set
            &&& spec_block_button(accounts, PersonDevice { dehydrated: true, ..device }) == set
            &&& spec_block_button(accounts, PersonDevice { signed: true, verified: true, ..device })
                == set
            &&& spec_block_button(accounts, PersonDevice { trust: Trust::Verified, ..device })
                == set
            &&& spec_block_button(accounts, PersonDevice { trust: Trust::Ignored, ..device }) == set
            &&& spec_block_button(accounts, PersonDevice { trust: Trust::Blocked, ..device })
                == Some(BlockAct::Lift)
        }),
        ({
            let device = PersonDevice { own_user: true, ..spec_plain_device() };
            let accounts = seq![spec_plain_local()];
            &&& spec_block_button(accounts, device) == None::<BlockAct>
            &&& spec_block_button(accounts, PersonDevice { this: true, ..device }) == None::<
                BlockAct,
            >
            &&& spec_block_button(accounts, PersonDevice { dehydrated: true, ..device }) == None::<
                BlockAct,
            >
            &&& spec_block_button(accounts, PersonDevice { trust: Trust::Blocked, ..device })
                == None::<BlockAct>
        }),
        // The person is the user of another account of the profile, and then of
        // one that has left it. A block that was set before that was known can
        // be lifted, and is not set again.
        ({
            let device = spec_plain_device();
            let blocked = PersonDevice { trust: Trust::Blocked, ..device };
            let us = Local { itself: true, ..spec_plain_local() };
            let left = Local { gone: true, ..us };
            &&& spec_block_button(seq![spec_plain_local(), us], device) == None::<BlockAct>
            &&& spec_block_button(
                seq![spec_plain_local(), us],
                PersonDevice { trust: Trust::Verified, ..device },
            ) == None::<BlockAct>
            &&& spec_block_button(seq![spec_plain_local(), us], blocked) == Some(BlockAct::Lift)
            &&& spec_block_button(seq![spec_plain_local(), left], device) == Some(BlockAct::Set)
            &&& spec_block_button(seq![spec_plain_local(), left], blocked) == Some(BlockAct::Lift)
        }),
{
}

/// PV-31 and PV-32. Whether an account blocks the device now. One the list has
/// no word on does not.
pub closed spec fn spec_blocks(blocks: Seq<bool>, account: int) -> bool {
    0 <= account < blocks.len() && blocks[account]
}

/// PV-31. Whether an account shares a room with the person: it has an entry of
/// a room that some account that stays says the person is in, itself or
/// another.
pub closed spec fn spec_shares(accounts: Seq<Local>, seen: Seq<In>, account: int) -> bool {
    exists|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).account == account && spec_is_told(
            accounts,
            seen,
            seen[i].room,
        )
}

/// PV-31 to PV-33. Whether the second answer covers an account: the panel's
/// own, and every one it looks through (PV-18) that has something to do.
pub closed spec fn spec_covered(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
    account: int,
) -> bool {
    &&& spec_looks(view, accounts)
    &&& account == view || (spec_rooms_through(view, accounts).contains(account) && match act {
        BlockAct::Set => spec_shares(accounts, seen, account) && !spec_blocks(blocks, account),
        BlockAct::Lift => spec_blocks(blocks, account),
    })
}

/// PV-33. The places before `end` that are covered, rising.
pub closed spec fn spec_covers_before(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
    end: nat,
) -> Seq<int>
    decreases end,
{
    if end == 0 {
        Seq::empty()
    } else {
        let before = spec_covers_before(act, view, accounts, seen, blocks, (end - 1) as nat);
        if spec_covered(act, view, accounts, seen, blocks, end - 1) {
            before.push(end - 1)
        } else {
            before
        }
    }
}

/// PV-31 to PV-33. The accounts the second answer covers, as places into the
/// profile's.
pub closed spec fn spec_block_covers(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
) -> Seq<int> {
    spec_covers_before(act, view, accounts, seen, blocks, accounts.len())
}

/// Decides which accounts of the profile the second answer to the question
/// covers, as places into `accounts`: those that each set, or lift, a block of
/// their own. `view` is the panel's account, `accounts` the profile's and
/// `seen` the entries of the rooms they are joined to, all three as
/// [`shared_rooms`] takes them, and `blocks` says by place whether an account
/// blocks the device now.
///
/// - PV-31: to set one, every account beside the panel's that stands in the
///   profile, is not the person, is in a room that one of these accounts, or
///   the panel's, knows the person to be in, and does not block the device
///   yet. So those with a badge on a room of [`shared_rooms`].
/// - PV-32: to lift one, every such account that blocks the device, whether it
///   shares a room with the person or not.
/// - PV-33: the panel's own account always, whatever is known of it; nothing
///   where that one is gone, is the person, or is no place of the profile.
///   Rising, so each once. The question has a second answer exactly where this
///   is more than one account. A place `blocks` does not reach does not block,
///   and what it has beyond the profile counts for nothing.
/// - PV-37: the function has no precondition and never panics.
pub fn block_covers(
    act: BlockAct,
    view: usize,
    accounts: &[Local],
    seen: &[In],
    blocks: &[bool],
) -> (covers: Vec<usize>)
    ensures
        covers@.map_values(|place: usize| place as int) == spec_block_covers(
            act,
            view as int,
            accounts@,
            seen@,
            blocks@,
        ),
        // PV-33. Nothing for a panel whose account is gone, is the person, or
        // is no place of the profile, and that account for every other.
        covers@.len() == 0 <==> view >= accounts@.len() || accounts@[view as int].gone
            || accounts@[view as int].itself,
        covers@.len() > 0 ==> covers@.contains(view),
        // PV-33. Rising, so each once.
        forall|j: int, k: int|
            0 <= j < k < covers@.len() ==> (#[trigger] covers@[j]) < (#[trigger] covers@[k]),
        // PV-31 and PV-32. None that is gone or is the person.
        forall|k: int|
            0 <= k < covers@.len() ==> (#[trigger] covers@[k]) < accounts@.len()
                && !accounts@[covers@[k] as int].gone && !accounts@[covers@[k] as int].itself,
        // PV-31. To set a block, none beside the panel's that blocks already,
        // and none that shares no room.
        act == BlockAct::Set ==> forall|k: int|
            0 <= k < covers@.len() && (#[trigger] covers@[k]) != view ==> (exists|i: int, j: int|
                0 <= i < seen@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[i]).account
                    == covers@[k] && seen@[i].room == (#[trigger] seen@[j]).room && seen@[j].person
                    && spec_stays(accounts@, seen@[j].account)) && (covers@[k] < blocks@.len()
                ==> !blocks@[covers@[k] as int]),
        // PV-31. And no other is left out, one that is in a room of the
        // person's without knowing it included.
        act == BlockAct::Set && spec_stays(accounts@, view) ==> forall|i: int, j: int|
            0 <= i < seen@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[i]).room == (
            #[trigger] seen@[j]).room && seen@[j].person && spec_stays(accounts@, seen@[j].account)
                && spec_stays(accounts@, seen@[i].account) && (seen@[i].account >= blocks@.len()
                || !blocks@[seen@[i].account as int]) ==> covers@.contains(seen@[i].account),
        // PV-32. To lift one, none beside the panel's that does not block.
        act == BlockAct::Lift ==> forall|k: int|
            0 <= k < covers@.len() && (#[trigger] covers@[k]) != view ==> covers@[k] < blocks@.len()
                && blocks@[covers@[k] as int],
        // PV-32. And no other is left out, whatever rooms it is in.
        act == BlockAct::Lift && spec_stays(accounts@, view) ==> forall|account: usize|
            account < blocks@.len() && (#[trigger] blocks@[account as int]) && spec_stays(
                accounts@,
                account,
            ) ==> covers@.contains(account),
        // PV-33. When the question has a second answer: another account that
        // shares a room does not block yet, or another one blocks.
        act == BlockAct::Set && spec_stays(accounts@, view) ==> (covers@.len() > 1 <==> exists|
            i: int,
            j: int,
        |
            0 <= i < seen@.len() && 0 <= j < seen@.len() && (#[trigger] seen@[i]).room == (
            #[trigger] seen@[j]).room && seen@[j].person && spec_stays(accounts@, seen@[j].account)
                && seen@[i].account != view && spec_stays(accounts@, seen@[i].account) && (
            seen@[i].account >= blocks@.len() || !blocks@[seen@[i].account as int])),
        act == BlockAct::Lift && spec_stays(accounts@, view) ==> (covers@.len() > 1 <==> exists|
            account: usize,
        |
            account < blocks@.len() && (#[trigger] blocks@[account as int]) && account != view
                && spec_stays(accounts@, account)),
{
    let mut covers: Vec<usize> = Vec::new();
    let ghost places = spec_block_covers(act, view as int, accounts@, seen@, blocks@);
    proof {
        lemma_covers(act, view as int, accounts@, seen@, blocks@, accounts@.len());
        lemma_others(view as int, accounts@);
    }
    if !looks(view, accounts) {
        assert(places.len() > 0 ==> places.contains(places[0]));
        return covers;
    }
    let shares = match act {
        BlockAct::Set => sharing(accounts, seen),
        BlockAct::Lift => Vec::new(),
    };
    let mut next: usize = 0;
    while next < accounts.len()
        invariant
            next <= accounts@.len(),
            spec_looks(view as int, accounts@),
            forall|i: int| #[trigger]
                spec_others(view as int, accounts@).contains(i) <==> 0 <= i < accounts@.len() && i
                    != view && !accounts@[i].gone && !accounts@[i].itself,
            act == BlockAct::Set ==> shares@.len() == accounts@.len() && forall|a: int|
                0 <= a < shares@.len() ==> (#[trigger] shares@[a] <==> spec_shares(
                    accounts@,
                    seen@,
                    a,
                )),
            covers@.map_values(|place: usize| place as int) == spec_covers_before(
                act,
                view as int,
                accounts@,
                seen@,
                blocks@,
                next as nat,
            ),
        decreases accounts@.len() - next,
    {
        let blocked = next < blocks.len() && blocks[next];
        let concerned = match act {
            BlockAct::Set => shares[next] && !blocked,
            BlockAct::Lift => blocked,
        };
        if next == view || (stays(accounts, next) && concerned) {
            covers.push(next);
        }
        next += 1;
    }
    proof {
        assert forall|k: int| 0 <= k < covers@.len() implies (#[trigger] covers@[k]) as int
            == places[k] by {}
        assert forall|account: usize|
            #![trigger covers@.contains(account)]
            #![trigger spec_stays(accounts@, account)]
            places.contains(account as int) implies covers@.contains(account) by {
            let k = choose|k: int| 0 <= k < places.len() && places[k] == account;
        }
        assert(places.contains(view as int));
        // Two places mean one beside the panel's, and the other way round.
        assert forall|account: usize|
            #![trigger spec_stays(accounts@, account)]
            covers@.contains(account) && account != view implies covers@.len() > 1 by {}
        if covers@.len() > 1 {
            assert(covers@[0] < covers@[1]);
        }
    }
    covers
}

/// PV-31. Which accounts of the profile share a room with the person, by
/// place.
fn sharing(accounts: &[Local], seen: &[In]) -> (shares: Vec<bool>)
    ensures
        shares@.len() == accounts@.len(),
        forall|a: int|
            0 <= a < shares@.len() ==> (#[trigger] shares@[a] <==> spec_shares(
                accounts@,
                seen@,
                a,
            )),
{
    let told = told_rooms(accounts, seen);
    let mut shares: Vec<bool> = Vec::new();
    while shares.len() < accounts.len()
        invariant
            shares@.len() <= accounts@.len(),
            forall|a: int| 0 <= a < shares@.len() ==> !(#[trigger] shares@[a]),
        decreases accounts@.len() - shares@.len(),
    {
        shares.push(false);
    }
    let mut next: usize = 0;
    while next < seen.len()
        invariant
            next <= seen@.len(),
            shares@.len() == accounts@.len(),
            forall|room: u64| #[trigger]
                told@.contains(room) <==> spec_is_told(accounts@, seen@, room),
            forall|a: int|
                0 <= a < shares@.len() ==> (#[trigger] shares@[a] <==> exists|i: int|
                    0 <= i < next && (#[trigger] seen@[i]).account == a && spec_is_told(
                        accounts@,
                        seen@,
                        seen@[i].room,
                    )),
        decreases seen@.len() - next,
    {
        let entry = seen[next];
        if entry.account < shares.len() && !shares[entry.account] && among(&told, entry.room) {
            shares.set(entry.account, true);
        }
        next += 1;
    }
    shares
}

/// PV-31. The rooms that some account that stays says the person is in.
fn told_rooms(accounts: &[Local], seen: &[In]) -> (told: Vec<u64>)
    ensures
        forall|room: u64| #[trigger] told@.contains(room) <==> spec_is_told(accounts@, seen@, room),
{
    let mut told: Vec<u64> = Vec::new();
    let mut next: usize = 0;
    while next < seen.len()
        invariant
            next <= seen@.len(),
            forall|k: int|
                0 <= k < told@.len() ==> spec_is_told(accounts@, seen@, #[trigger] told@[k]),
            forall|i: int|
                0 <= i < next && (#[trigger] seen@[i]).person && spec_stays(
                    accounts@,
                    seen@[i].account,
                ) ==> told@.contains(seen@[i].room),
        decreases seen@.len() - next,
    {
        let entry = seen[next];
        if entry.person && stays(accounts, entry.account) && !among(&told, entry.room) {
            proof {
                let more = told@.push(entry.room);
                assert(more[told@.len() as int] == entry.room);
                assert forall|room: u64| #[trigger] told@.contains(room) implies more.contains(
                    room,
                ) by {
                    let k = choose|k: int| 0 <= k < told@.len() && told@[k] == room;
                    assert(more[k] == room);
                }
            }
            told.push(entry.room);
        }
        next += 1;
    }
    told
}

/// PV-31. Whether a room is one of a list.
fn among(rooms: &[u64], room: u64) -> (among: bool)
    ensures
        among == rooms@.contains(room),
{
    let mut next: usize = 0;
    while next < rooms.len()
        invariant
            next <= rooms@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] rooms@[k]) != room,
        decreases rooms@.len() - next,
    {
        if rooms[next] == room {
            return true;
        }
        next += 1;
    }
    false
}

/// PV-31 to PV-33. The places before `end` that are covered are all of those,
/// and they rise.
proof fn lemma_covers(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
    end: nat,
)
    ensures
        ({
            let places = spec_covers_before(act, view, accounts, seen, blocks, end);
            &&& forall|i: int| #[trigger]
                places.contains(i) <==> 0 <= i < end && spec_covered(
                    act,
                    view,
                    accounts,
                    seen,
                    blocks,
                    i,
                )
            &&& forall|k: int|
                0 <= k < places.len() ==> 0 <= (#[trigger] places[k]) < end && spec_covered(
                    act,
                    view,
                    accounts,
                    seen,
                    blocks,
                    places[k],
                )
            &&& forall|j: int, k: int|
                0 <= j < k < places.len() ==> (#[trigger] places[j]) < (#[trigger] places[k])
        }),
    decreases end,
{
    if end > 0 {
        let fewer = (end - 1) as nat;
        let before = spec_covers_before(act, view, accounts, seen, blocks, fewer);
        let places = spec_covers_before(act, view, accounts, seen, blocks, end);
        lemma_covers(act, view, accounts, seen, blocks, fewer);
        assert forall|i: int| #[trigger]
            places.contains(i) <==> 0 <= i < end && spec_covered(
                act,
                view,
                accounts,
                seen,
                blocks,
                i,
            ) by {
            if places.len() > before.len() {
                assert(places[before.len() as int] == end - 1);
            }
            if before.contains(i) {
                let k = choose|k: int| 0 <= k < before.len() && before[k] == i;
                assert(places[k] == i);
            }
        }
    }
}

/// PV-31 to PV-33. Two questions that cover the same places have one answer.
proof fn lemma_covers_agree(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    other_accounts: Seq<Local>,
    other_seen: Seq<In>,
    blocks: Seq<bool>,
    end: nat,
)
    requires
        forall|i: int|
            0 <= i < end ==> (#[trigger] spec_covered(act, view, accounts, seen, blocks, i)
                <==> spec_covered(act, view, other_accounts, other_seen, blocks, i)),
    ensures
        spec_covers_before(act, view, accounts, seen, blocks, end) == spec_covers_before(
            act,
            view,
            other_accounts,
            other_seen,
            blocks,
            end,
        ),
    decreases end,
{
    if end > 0 {
        lemma_covers_agree(
            act,
            view,
            accounts,
            seen,
            other_accounts,
            other_seen,
            blocks,
            (end - 1) as nat,
        );
    }
}

/// PV-32. The second answer that lifts a block does not depend on the rooms:
/// an account that has left every room it shared with the person is reached all
/// the same.
pub proof fn lemma_pv32_a_lift_asks_for_no_shared_room(
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    later: Seq<In>,
    blocks: Seq<bool>,
)
    ensures
        spec_block_covers(BlockAct::Lift, view, accounts, seen, blocks) == spec_block_covers(
            BlockAct::Lift,
            view,
            accounts,
            later,
            blocks,
        ),
{
    lemma_covers_agree(
        BlockAct::Lift,
        view,
        accounts,
        seen,
        accounts,
        later,
        blocks,
        accounts.len(),
    );
}

/// PV-31 to PV-33. Once every account the second answer covered has set its
/// block, a second answer that lifts covers each of them, in whatever rooms
/// they are by then, and none that sets is offered for the rooms of before.
pub proof fn lemma_pv32_a_lift_reaches_what_was_set(
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    later: Seq<In>,
    blocks: Seq<bool>,
    after: Seq<bool>,
)
    requires
        after.len() == accounts.len(),
        forall|i: int|
            0 <= i < after.len() ==> ((#[trigger] after[i]) <==> spec_blocks(blocks, i)
                || spec_block_covers(BlockAct::Set, view, accounts, seen, blocks).contains(i)),
    ensures
        forall|i: int| #[trigger]
            spec_block_covers(BlockAct::Set, view, accounts, seen, blocks).contains(i)
                ==> spec_block_covers(BlockAct::Lift, view, accounts, later, after).contains(i),
        spec_block_covers(BlockAct::Set, view, accounts, seen, after).len() <= 1,
{
    lemma_covers(BlockAct::Set, view, accounts, seen, blocks, accounts.len());
    lemma_covers(BlockAct::Lift, view, accounts, later, after, accounts.len());
    lemma_covers(BlockAct::Set, view, accounts, seen, after, accounts.len());
    let again = spec_block_covers(BlockAct::Set, view, accounts, seen, after);
    assert forall|k: int| 0 <= k < again.len() implies (#[trigger] again[k]) == view by {}
    if again.len() > 1 {
        assert(again[0] < again[1]);
    }
}

/// PV-32. Once every account the second answer covered has lifted its block, no
/// account that stands in the profile and is not the person blocks the device.
pub proof fn lemma_pv32_a_lift_leaves_no_block(
    view: usize,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
    after: Seq<bool>,
)
    requires
        spec_stays(accounts, view),
        after.len() == blocks.len(),
        forall|i: int|
            0 <= i < after.len() ==> ((#[trigger] after[i]) <==> blocks[i] && !spec_block_covers(
                BlockAct::Lift,
                view as int,
                accounts,
                seen,
                blocks,
            ).contains(i)),
    ensures
        forall|account: usize| #[trigger]
            spec_stays(accounts, account) ==> !spec_blocks(after, account as int),
{
    lemma_covers(BlockAct::Lift, view as int, accounts, seen, blocks, accounts.len());
    lemma_others(view as int, accounts);
}

/// PV-31 to PV-33 with PV-28. An account that leaves is covered no more and
/// takes what it told with it: to set a block, the answer is the one for a
/// list without its entries, so an account that shared a room by its word alone
/// is covered no more either; to lift one, it takes nobody with it. Nobody is
/// covered anew, and where it is the panel's own nobody is covered.
pub proof fn lemma_pv33_an_account_that_leaves_takes_what_it_told(
    act: BlockAct,
    view: int,
    accounts: Seq<Local>,
    seen: Seq<In>,
    blocks: Seq<bool>,
    left: usize,
)
    requires
        left < accounts.len(),
    ensures
        ({
            let after = accounts.update(left as int, Local { gone: true, ..accounts[left as int] });
            let kept = seen.filter(|entry: In| entry.account != left);
            let covers = spec_block_covers(act, view, accounts, seen, blocks);
            let covers_after = spec_block_covers(act, view, after, seen, blocks);
            &&& left == view ==> covers_after == Seq::<int>::empty()
            &&& left != view && act == BlockAct::Set ==> covers_after == spec_block_covers(
                act,
                view,
                accounts,
                kept,
                blocks,
            )
            &&& left != view && act == BlockAct::Lift ==> forall|i: int| #[trigger]
                covers_after.contains(i) <==> covers.contains(i) && i != left
            &&& forall|i: int| #[trigger]
                covers_after.contains(i) ==> covers.contains(i) && i != left
        }),
{
    let after = accounts.update(left as int, Local { gone: true, ..accounts[left as int] });
    let stays = |entry: In| entry.account != left;
    let kept = seen.filter(stays);
    let end = accounts.len();
    lemma_covers(act, view, accounts, seen, blocks, end);
    lemma_covers(act, view, after, seen, blocks, end);
    lemma_others(view, accounts);
    lemma_others(view, after);
    if left == view {
        let covers_after = spec_block_covers(act, view, after, seen, blocks);
        assert(covers_after =~= Seq::<int>::empty()) by {
            if covers_after.len() > 0 {
                assert(covers_after.contains(covers_after[0]));
            }
        }
    } else {
        assert forall|i: int| i != left implies (#[trigger] spec_shares(after, seen, i)
            <==> spec_shares(accounts, kept, i)) && (spec_shares(after, seen, i) ==> spec_shares(
            accounts,
            seen,
            i,
        )) by {
            lemma_shares_without(accounts, seen, left, i);
        }
        if act == BlockAct::Set {
            lemma_covers_agree(act, view, after, seen, accounts, kept, blocks, end);
        }
    }
}

/// PV-31 with PV-28. Once an account is gone, another shares a room exactly
/// where a list without the entries of the one that left says so.
proof fn lemma_shares_without(accounts: Seq<Local>, seen: Seq<In>, left: usize, account: int)
    requires
        left < accounts.len(),
        account != left,
    ensures
        ({
            let after = accounts.update(left as int, Local { gone: true, ..accounts[left as int] });
            let kept = seen.filter(|entry: In| entry.account != left);
            &&& spec_shares(after, seen, account) <==> spec_shares(accounts, kept, account)
            &&& spec_shares(after, seen, account) ==> spec_shares(accounts, seen, account)
        }),
{
    let after = accounts.update(left as int, Local { gone: true, ..accounts[left as int] });
    let stays = |entry: In| entry.account != left;
    let kept = seen.filter(stays);
    // Every entry kept is one of the list, and every other of the list is the
    // account's that left.
    assert forall|p: int| 0 <= p < kept.len() implies (#[trigger] kept[p]).account != left
        && seen.contains(kept[p]) by {
        seen.lemma_filter_contains_rev(stays, kept[p]);
    }
    assert forall|i: int|
        0 <= i < seen.len() && (#[trigger] seen[i]).account != left implies kept.contains(
        seen[i],
    ) by {
        seen.lemma_filter_contains(stays, i);
    }
}

/// PV-31 to PV-33 in a profile written out: two ordinary accounts, one that is
/// offline, one that is gone, one that is the person, one that is in a room of
/// the person's without knowing it, one more, and one in a room that only the
/// one that is gone knew the person to be in.
pub proof fn lemma_pv31_to_pv33_in_values()
    ensures
        ({
            let plain = spec_plain_local();
            let accounts = seq![
                plain,
                plain,
                Local { online: false, ..plain },
                Local { gone: true, ..plain },
                Local { itself: true, same_server: true, ..plain },
                plain,
                plain,
                plain,
            ];
            let seen = seq![
                In { room: 3, account: 6, person: true },
                In { room: 3, account: 1, person: true },
                In { room: 3, account: 5, person: false },
                In { room: 7, account: 2, person: true },
                In { room: 7, account: 3, person: true },
                In { room: 7, account: 4, person: true },
                In { room: 8, account: 1, person: true },
                In { room: 8, account: 9, person: true },
                In { room: 9, account: 3, person: true },
                In { room: 9, account: 7, person: false },
            ];
            // None blocks: all that share a room, the offline one and the one
            // that does not know it included, and the panel's own, which has
            // no entry at all.
            &&& spec_block_covers(BlockAct::Set, 0, accounts, seen, Seq::empty()) == seq![
                0int,
                1,
                2,
                5,
                6,
            ]
            &&& spec_block_covers(BlockAct::Lift, 0, accounts, seen, Seq::empty()) == seq![
                0int,
            ]
            // Every account that may block does, but the panel's and the last
            // two, on which the list has no word. Those gone or the person are
            // not reached.
            &&& ({
                let blocks = seq![false, true, true, true, true, true];
                &&& spec_block_covers(BlockAct::Set, 0, accounts, seen, blocks) == seq![0int, 6]
                &&& spec_block_covers(BlockAct::Lift, 0, accounts, seen, blocks) == seq![
                    0int,
                    1,
                    2,
                    5,
                ]
                // Through an account that blocks: still the panel's own first
                // of all, and the one that does not is not lifted.
                &&& spec_block_covers(BlockAct::Set, 2, accounts, seen, blocks) == seq![2int, 6]
                &&& spec_block_covers(BlockAct::Lift, 2, accounts, seen, blocks) == seq![
                    1int,
                    2,
                    5,
                ]
                // The panel's account is gone, is the person, or is no place.
                &&& spec_block_covers(BlockAct::Lift, 3, accounts, seen, blocks) == Seq::<
                    int,
                >::empty()
                &&& spec_block_covers(BlockAct::Set, 4, accounts, seen, blocks) == Seq::<
                    int,
                >::empty()
                &&& spec_block_covers(BlockAct::Lift, 8, accounts, seen, blocks) == Seq::<
                    int,
                >::empty()
            })
            // Everything blocks, and more places are told of than there are. The
            // one without a shared room is reached to lift.
            &&& ({
                let blocks = seq![true, true, true, true, true, true, true, true, true];
                &&& spec_block_covers(BlockAct::Set, 0, accounts, seen, blocks) == seq![0int]
                &&& spec_block_covers(BlockAct::Lift, 0, accounts, seen, blocks) == seq![
                    0int,
                    1,
                    2,
                    5,
                    6,
                    7,
                ]
            })
            // Nobody else in the profile.
            &&& spec_block_covers(BlockAct::Set, 0, seq![plain], seen, Seq::empty()) == seq![0int]
        }),
{
    let accounts = spec_profile_of_blocks();
    let seen = spec_entries_of_blocks();
    lemma_example_covered();
    reveal_with_fuel(spec_covers_before, 9);
}

/// The profile of [`lemma_pv31_to_pv33_in_values`].
spec fn spec_profile_of_blocks() -> Seq<Local> {
    let plain = spec_plain_local();
    seq![
        plain,
        plain,
        Local { online: false, ..plain },
        Local { gone: true, ..plain },
        Local { itself: true, same_server: true, ..plain },
        plain,
        plain,
        plain,
    ]
}

/// The entries of [`lemma_pv31_to_pv33_in_values`].
spec fn spec_entries_of_blocks() -> Seq<In> {
    seq![
        In { room: 3, account: 6, person: true },
        In { room: 3, account: 1, person: true },
        In { room: 3, account: 5, person: false },
        In { room: 7, account: 2, person: true },
        In { room: 7, account: 3, person: true },
        In { room: 7, account: 4, person: true },
        In { room: 8, account: 1, person: true },
        In { room: 8, account: 9, person: true },
        In { room: 9, account: 3, person: true },
        In { room: 9, account: 7, person: false },
    ]
}

/// PV-31 to PV-33. What is covered in the example, in numbers: the accounts 0,
/// 1, 2, 5, 6 and 7 stay, and of these all but the first and the last share a
/// room.
proof fn lemma_example_covered()
    ensures
        forall|act: BlockAct, view: int, blocks: Seq<bool>, i: int|
            0 <= i < 8 ==> (#[trigger] spec_covered(
                act,
                view,
                spec_profile_of_blocks(),
                spec_entries_of_blocks(),
                blocks,
                i,
            ) <==> 0 <= view < 8 && view != 3 && view != 4 && i != 3 && i != 4 && (i == view || (
            match act {
                BlockAct::Set => i != 0 && i != 7 && !spec_blocks(blocks, i),
                BlockAct::Lift => spec_blocks(blocks, i),
            }))),
{
    let accounts = spec_profile_of_blocks();
    let seen = spec_entries_of_blocks();
    // Rooms 3 and 7 are told of by the accounts 6 and 2.
    assert(seen[0].room == 3 && seen[3].room == 7);
    assert(spec_is_told(accounts, seen, 3) && spec_is_told(accounts, seen, 7));
    assert(seen[1].account == 1 && seen[2].account == 5);
    assert forall|act: BlockAct, view: int, blocks: Seq<bool>, i: int| 0 <= i < 8 implies (
    #[trigger] spec_covered(act, view, accounts, seen, blocks, i) <==> 0 <= view < 8 && view != 3
        && view != 4 && i != 3 && i != 4 && (i == view || (match act {
        BlockAct::Set => i != 0 && i != 7 && !spec_blocks(blocks, i),
        BlockAct::Lift => spec_blocks(blocks, i),
    }))) by {
        lemma_others(view, accounts);
    }
}

/// PV-34 to PV-36. What an account does next.
pub closed spec fn spec_block_step(
    act: BlockAct,
    held: Held,
    asked: DevicesAsked,
    online: bool,
    current: bool,
) -> BlockStep {
    if !current {
        BlockStep::Dropped
    } else {
        spec_next_step(act, held, asked, online)
    }
}

/// PV-34 to PV-36. What an account does next for an act that counts.
pub closed spec fn spec_next_step(
    act: BlockAct,
    held: Held,
    asked: DevicesAsked,
    online: bool,
) -> BlockStep {
    match (act, held) {
        (_, Held::Unreadable) => BlockStep::GiveUp(BlockFailure::Store),
        (BlockAct::Lift, Held::Known(Trust::Blocked)) => BlockStep::SetUnset,
        (BlockAct::Lift, _) => BlockStep::Done,
        (BlockAct::Set, Held::Known(Trust::Blocked)) => BlockStep::Done,
        (BlockAct::Set, Held::Known(_)) => BlockStep::SetBlocked,
        (BlockAct::Set, Held::Missing) => match asked {
            DevicesAsked::Not => if online {
                BlockStep::AskDevices
            } else {
                BlockStep::GiveUp(BlockFailure::Offline)
            },
            DevicesAsked::Answered => BlockStep::GiveUp(BlockFailure::NotListed),
            DevicesAsked::Failed => BlockStep::GiveUp(BlockFailure::RequestFailed),
        },
    }
}

/// Decides what one account does next to set or lift its block of a device,
/// from what its store holds of the device now (`held`), whether it has asked
/// for the person's devices for this act and how that went, whether it is
/// syncing, and whether the act still counts (`current`): the account stands in
/// the profile, and the user has not pressed again for this device since.
///
/// - PV-34: to lift a block it sets the trust of a device it blocks to
///   `Unset`, and otherwise does nothing: a device it holds as verified or as
///   ignored stays so, and one it does not know is not asked about.
/// - PV-35: to set one it blocks a device it knows, whatever else its trust
///   was and whether it is online or not, and does nothing where the device is
///   blocked already.
/// - PV-36: it asks its homeserver for the person's devices only to set a
///   block on a device it does not know, only while it is online, and only
///   once for an act. Where it still does not know the device it gives up:
///   the request failed, the answer did not have the device, or it is offline
///   and has not asked. Where its store cannot be read it gives up at once and
///   asks nothing.
/// - PV-38: an act that does not count any longer changes nothing and asks
///   nothing, whatever else is true.
/// - PV-37: the function has no precondition and never panics.
pub fn block_step(
    act: BlockAct,
    held: Held,
    asked: DevicesAsked,
    online: bool,
    current: bool,
) -> (step: BlockStep)
    ensures
        step == spec_block_step(act, held, asked, online, current),
        // PV-38. An act that does not count any longer stops, and no other does
        // so without a word.
        step == BlockStep::Dropped <==> !current,
        // PV-34. The one change a lift makes, and the one device it changes.
        step == BlockStep::SetUnset <==> current && act == BlockAct::Lift && held == Held::Known(
            Trust::Blocked,
        ),
        // PV-35. A device it knows is blocked at once.
        step == BlockStep::SetBlocked <==> current && act == BlockAct::Set && held is Known && held
            != Held::Known(Trust::Blocked),
        // PV-34 and PV-35. When the device is as the user wants it.
        step == BlockStep::Done <==> current && match act {
            BlockAct::Set => held == Held::Known(Trust::Blocked),
            BlockAct::Lift => held != Held::Unreadable && held != Held::Known(Trust::Blocked),
        },
        // PV-36. When it asks: what a server learns.
        step == BlockStep::AskDevices <==> current && act == BlockAct::Set && held == Held::Missing
            && asked == DevicesAsked::Not && online,
        // PV-36. And each reason to give up, exactly when it is true.
        step == BlockStep::GiveUp(BlockFailure::Store) <==> current && held == Held::Unreadable,
        step == BlockStep::GiveUp(BlockFailure::Offline) <==> current && act == BlockAct::Set
            && held == Held::Missing && asked == DevicesAsked::Not && !online,
        step == BlockStep::GiveUp(BlockFailure::RequestFailed) <==> current && act == BlockAct::Set
            && held == Held::Missing && asked == DevicesAsked::Failed,
        step == BlockStep::GiveUp(BlockFailure::NotListed) <==> current && act == BlockAct::Set
            && held == Held::Missing && asked == DevicesAsked::Answered,
{
    if !current {
        return BlockStep::Dropped;
    }
    match held {
        Held::Unreadable => BlockStep::GiveUp(BlockFailure::Store),
        Held::Known(Trust::Blocked) => match act {
            BlockAct::Set => BlockStep::Done,
            BlockAct::Lift => BlockStep::SetUnset,
        },
        Held::Known(_) => match act {
            BlockAct::Set => BlockStep::SetBlocked,
            BlockAct::Lift => BlockStep::Done,
        },
        Held::Missing => match (act, asked) {
            (BlockAct::Lift, _) => BlockStep::Done,
            (BlockAct::Set, DevicesAsked::Not) => if online {
                BlockStep::AskDevices
            } else {
                BlockStep::GiveUp(BlockFailure::Offline)
            },
            (BlockAct::Set, DevicesAsked::Answered) => BlockStep::GiveUp(BlockFailure::NotListed),
            (BlockAct::Set, DevicesAsked::Failed) => BlockStep::GiveUp(BlockFailure::RequestFailed),
        },
    }
}

/// PV-34 to PV-36. What a store holds of the device once a step was carried
/// out. What an answer to [`BlockStep::AskDevices`] brings is not known.
pub closed spec fn spec_held_after(held: Held, step: BlockStep) -> Held {
    match step {
        BlockStep::SetBlocked => Held::Known(Trust::Blocked),
        BlockStep::SetUnset => Held::Known(Trust::Unset),
        _ => held,
    }
}

/// PV-36. An act ends. After a request, answered or failed, no step asks again,
/// whatever the store holds then; after a change of the store the act is done;
/// and what is done stays done. So it takes one request and one change at the
/// most.
pub proof fn lemma_pv36_an_act_ends(
    act: BlockAct,
    held: Held,
    asked: DevicesAsked,
    online: bool,
    later_held: Held,
    later_asked: DevicesAsked,
    later_online: bool,
    later_current: bool,
)
    ensures
        ({
            let step = spec_block_step(act, held, asked, online, true);
            &&& step == BlockStep::AskDevices && later_asked != DevicesAsked::Not
                ==> spec_block_step(act, later_held, later_asked, later_online, later_current)
                != BlockStep::AskDevices
            &&& step == BlockStep::SetBlocked || step == BlockStep::SetUnset || step
                == BlockStep::Done ==> spec_block_step(
                act,
                spec_held_after(held, step),
                later_asked,
                later_online,
                true,
            ) == BlockStep::Done
        }),
{
}

/// PV-34 and PV-35 with PV-9. What a finished act leaves: a device that gets no
/// key of this account, whatever `send_to` says, or one that is not blocked. A
/// lift that changes nothing leaves the trust that was there.
pub proof fn lemma_pv35_a_finished_act_holds(
    act: BlockAct,
    held: Held,
    asked: DevicesAsked,
    online: bool,
    send_to: SendTo,
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
)
    requires
        !device.this,
        held is Known,
    ensures
        ({
            let step = spec_block_step(act, held, asked, online, true);
            let after = spec_held_after(held, step);
            &&& after is Known
            &&& act == BlockAct::Set ==> {
                let reads = spec_device_reads(
                    send_to,
                    own,
                    owner,
                    PersonDevice { trust: after->Known_0, ..device },
                );
                reads == DeviceReads::Blocked || reads is NothingSent
            }
            &&& act == BlockAct::Lift ==> after != Held::Known(Trust::Blocked)
            &&& act == BlockAct::Lift && held != Held::Known(Trust::Blocked) ==> after == held
        }),
{
}

/// PV-34 to PV-36 in values: to lift, to set on a device the store has, and the
/// way of an account that does not know the device; then a store that cannot be
/// read, and an act that does not count any longer (PV-38).
pub proof fn lemma_pv34_to_pv36_in_values()
    ensures
        ({
            let lift = BlockAct::Lift;
            let not = DevicesAsked::Not;
            &&& spec_block_step(lift, Held::Known(Trust::Blocked), not, false, true)
                == BlockStep::SetUnset
            &&& spec_block_step(lift, Held::Known(Trust::Verified), not, true, true)
                == BlockStep::Done
            &&& spec_block_step(lift, Held::Known(Trust::Ignored), not, true, true)
                == BlockStep::Done
            &&& spec_block_step(lift, Held::Known(Trust::Unset), not, true, true) == BlockStep::Done
            &&& spec_block_step(lift, Held::Missing, not, true, true) == BlockStep::Done
            &&& spec_block_step(lift, Held::Missing, not, false, true) == BlockStep::Done
        }),
        ({
            let set = BlockAct::Set;
            let not = DevicesAsked::Not;
            &&& spec_block_step(set, Held::Known(Trust::Unset), not, true, true)
                == BlockStep::SetBlocked
            // Offline: the block is the account's own store's.
            &&& spec_block_step(set, Held::Known(Trust::Unset), not, false, true)
                == BlockStep::SetBlocked
            &&& spec_block_step(set, Held::Known(Trust::Verified), not, true, true)
                == BlockStep::SetBlocked
            &&& spec_block_step(set, Held::Known(Trust::Ignored), not, true, true)
                == BlockStep::SetBlocked
            &&& spec_block_step(set, Held::Known(Trust::Blocked), not, true, true)
                == BlockStep::Done
        }),
        ({
            let set = BlockAct::Set;
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Not, true, true)
                == BlockStep::AskDevices
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Not, false, true)
                == BlockStep::GiveUp(
                BlockFailure::Offline,
            )
            // Asked, and the account went offline since: how the request went
            // is told, and a device that came with the answer is blocked.
            &&& spec_block_step(set, Held::Known(Trust::Unset), DevicesAsked::Answered, false, true)
                == BlockStep::SetBlocked
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Answered, false, true)
                == BlockStep::GiveUp(BlockFailure::NotListed)
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Failed, true, true)
                == BlockStep::GiveUp(BlockFailure::RequestFailed)
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Failed, false, true)
                == BlockStep::GiveUp(
                BlockFailure::RequestFailed,
            )
            // Failed, but the store learnt of the device some other way.
            &&& spec_block_step(set, Held::Known(Trust::Unset), DevicesAsked::Failed, true, true)
                == BlockStep::SetBlocked
        }),
        // PV-36. A store that cannot be read ends either act, and asks nothing.
        ({
            let set = BlockAct::Set;
            let store = BlockStep::GiveUp(BlockFailure::Store);
            &&& spec_block_step(set, Held::Unreadable, DevicesAsked::Not, true, true) == store
            &&& spec_block_step(set, Held::Unreadable, DevicesAsked::Answered, true, true) == store
            &&& spec_block_step(BlockAct::Lift, Held::Unreadable, DevicesAsked::Not, false, true)
                == store
        }),
        // PV-38. The user lifted the block, or the account left the profile,
        // while another account still waited for its turn or for the answer.
        ({
            let set = BlockAct::Set;
            let blocked = Held::Known(Trust::Blocked);
            let dropped = BlockStep::Dropped;
            &&& spec_block_step(set, Held::Missing, DevicesAsked::Not, true, false) == dropped
            &&& spec_block_step(set, Held::Known(Trust::Unset), DevicesAsked::Answered, true, false)
                == dropped
            &&& spec_block_step(BlockAct::Lift, blocked, DevicesAsked::Not, true, false) == dropped
        }),
{
}

} // verus!
