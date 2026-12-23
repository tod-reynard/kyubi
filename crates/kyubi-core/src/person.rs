// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The person panel's decisions: what it asks the homeserver, which rooms
//! are mutual, whether a device of the person can read what the account
//! sends, and where a long text is cut (D440, D441).
//!
//! Component 111 of [verification.md](../../../docs/verification.md),
//! properties PV-1 to PV-17.
//!
//! Asking for a profile tells servers whom the user looks at, so
//! [`person_asks`] lets a request out only for something the user did.
//! [`mutual_rooms`] lets the homeserver's answer name no room the account is
//! not in. [`device_reads`] says what matrix-sdk-crypto 0.20.1 does with the
//! account's room keys, when a message is sent and when a device asks for a
//! key, not what kyubi would like it to do.
use vstd::prelude::*;

verus! {

/// Why the panel may ask the homeserver something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The user opened the panel.
    Opened,
    /// The user asked again, by the panel's refresh or its *Load profile*.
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

/// A room, as the account's store and the homeserver's answer have it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomSeen {
    /// The account is joined to the room.
    pub joined: bool,
    /// The room is a space.
    pub space: bool,
    /// The account's store says the person is joined to it.
    pub here: bool,
    /// The homeserver's answer names it.
    pub said: bool,
}

/// `encryption.send_to`: which devices the account shares its room keys with.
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
    /// It is not sent the keys, for one of the four reasons above, but it is
    /// another device of the account's own user that the account holds as
    /// verified, and such a device gets any key it asks for.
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

/// PV-5. Whether a room is mutual: the account is joined to it, it is no
/// space, and the store or the server says that the person is in it.
pub closed spec fn spec_mutual(room: RoomSeen) -> bool {
    room.joined && !room.space && (room.here || room.said)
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
        } else if device.this || (owner == OwnerIdentity::Current && device.signed) {
            DeviceReads::Reads
        } else {
            DeviceReads::NotSigned
        },
    }
}

/// PV-16. Whether the account gives a device any room key it asks for: another
/// device of its own user that it holds as verified, by the local trust state
/// or by cross-signing. A dehydrated device asks for nothing.
pub closed spec fn spec_given_when_asked(device: PersonDevice) -> bool {
    &&& device.own_user
    &&& !device.this
    &&& !device.dehydrated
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
/// - PV-5: exactly the rooms the account is joined to, that are no spaces,
///   and that the store or the server's answer says the person is in.
/// - PV-6: each once, in the order of `rooms`.
/// - PV-7: the server's word adds no room the account is not joined to.
/// - PV-15: the function has no precondition and never panics.
pub fn mutual_rooms(rooms: &[RoomSeen]) -> (places: Vec<usize>)
    ensures
        places@.map_values(|place: usize| place as int) == spec_mutual_places(rooms@),
        // PV-5 and PV-7. Every place is of a room the account is joined to,
        // that is no space, and that one of the two names.
        forall|k: int| 0 <= k < places@.len() ==> (#[trigger] places@[k]) < rooms@.len(),
        forall|k: int|
            0 <= k < places@.len() ==> rooms@[(#[trigger] places@[k]) as int].joined
                && !rooms@[places@[k] as int].space,
        forall|k: int|
            0 <= k < places@.len() ==> rooms@[(#[trigger] places@[k]) as int].here
                || rooms@[places@[k] as int].said,
        // PV-5. No such room is left out, whichever of the two names it.
        forall|i: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).joined && !rooms@[i].space
                && rooms@[i].here ==> exists|k: int|
                0 <= k < places@.len() && (#[trigger] places@[k]) as int == i,
        forall|i: int|
            0 <= i < rooms@.len() && (#[trigger] rooms@[i]).joined && !rooms@[i].space
                && rooms@[i].said ==> exists|k: int|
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
        if room.joined && !room.space && (room.here || room.said) {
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
/// an encrypted room they are both in, as matrix-sdk-crypto 0.20.1 shares the
/// room keys with a message (`share_strategy.rs`) and hands them to a device
/// that asks (`should_share_key`, `gossiping/machine.rs`).
///
/// - PV-8: under `cross-signed-devices` nothing is sent at all while the
///   account has no identity, while its identity is not verified on this
///   device, or while the person is no longer verified as they were, since
///   their identity changed or the account's own did, told in that order.
///   Under the other two values nothing keeps the whole message.
/// - PV-9: under `cross-signed-devices` a device then reads exactly when the
///   person's identity signed it. Its local trust state counts for nothing,
///   a block included (Q740).
/// - PV-10: under `all-devices` a device reads unless it is blocked, or is a
///   dehydrated one that the person's identity did not sign or whose person
///   is no longer verified as they were.
/// - PV-11: under `verified-devices` a blocked device does not read, one
///   marked as verified or as ignored does, and any other exactly when it is
///   verified by cross-signing.
/// - PV-12: the device the account runs on reads whatever is sent.
/// - PV-16: where a message goes out and a device of the account's own user is
///   not given its key, a device other than this one that the account holds as
///   verified gets the key when it asks, a blocked one included. A dehydrated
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
        device.signed && owner != OwnerIdentity::Missing))),
        send_to == SendTo::All ==> (reads == DeviceReads::Reads <==> device.this || (device.trust
            != Trust::Blocked && (device.dehydrated ==> device.signed && owner
            == OwnerIdentity::Current))),
        send_to == SendTo::Verified ==> (reads == DeviceReads::Reads <==> device.this
            || device.trust == Trust::Verified || device.trust == Trust::Ignored || (device.trust
            == Trust::Unset && device.verified)),
        // And why one alone does not, each reason exactly when it is true.
        reads == DeviceReads::Blocked <==> send_to != SendTo::CrossSigned && !device.this
            && device.trust == Trust::Blocked && !(device.own_user && device.verified
            && !device.dehydrated),
        reads == DeviceReads::NotVerified <==> send_to == SendTo::Verified && !device.this
            && device.trust == Trust::Unset && !device.verified,
        reads == DeviceReads::IdentityChanged <==> send_to == SendTo::All && !device.this
            && device.trust != Trust::Blocked && device.dehydrated && device.signed && owner
            == OwnerIdentity::Changed,
        reads == DeviceReads::NotSigned ==> !device.signed || owner == OwnerIdentity::Missing,
        // PV-16. When a device gets the keys only by asking: a blocked one that
        // is verified by cross-signing, and under `cross-signed-devices` one
        // that is not signed.
        reads == DeviceReads::OnRequest <==> device.own_user && !device.this && !device.dehydrated
            && ((send_to != SendTo::CrossSigned && device.trust == Trust::Blocked
            && device.verified) || (send_to == SendTo::CrossSigned && own == OwnIdentity::Verified
            && owner != OwnerIdentity::Changed && (!device.signed || owner
            == OwnerIdentity::Missing) && (device.trust == Trust::Verified || device.verified))),
        // And no device that gets any key it asks for is said to get none.
        device.own_user && !device.dehydrated && (device.trust == Trust::Verified
            || device.verified) ==> reads != DeviceReads::Blocked && reads != DeviceReads::NotSigned
            && reads != DeviceReads::NotVerified && reads != DeviceReads::IdentityChanged,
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
                OwnerIdentity::Missing => if device.this {
                    DeviceReads::Reads
                } else {
                    DeviceReads::NotSigned
                },
                OwnerIdentity::Current => if device.this || device.signed {
                    DeviceReads::Reads
                } else {
                    DeviceReads::NotSigned
                },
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
pub closed spec fn spec_room(joined: bool, space: bool, here: bool, said: bool) -> RoomSeen {
    RoomSeen { joined, space, here, said }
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
                spec_room(true, false, true, false),
                spec_room(true, false, false, true),
                spec_room(true, false, true, true),
                // Neither.
                spec_room(true, false, false, false),
                // A space, and rooms the account is not joined to.
                spec_room(true, true, true, true),
                spec_room(false, false, false, true),
                spec_room(false, false, true, true),
                spec_room(true, false, false, true),
            ],
        ) == seq![0int, 1, 2, 7],
        spec_mutual_places(Seq::empty()) == Seq::<int>::empty(),
{
    let r0 = Seq::<RoomSeen>::empty();
    let r1 = r0.push(spec_room(true, false, true, false));
    let r2 = r1.push(spec_room(true, false, false, true));
    let r3 = r2.push(spec_room(true, false, true, true));
    let r4 = r3.push(spec_room(true, false, false, false));
    let r5 = r4.push(spec_room(true, true, true, true));
    let r6 = r5.push(spec_room(false, false, false, true));
    let r7 = r6.push(spec_room(false, false, true, true));
    let r8 = r7.push(spec_room(true, false, false, true));
    lemma_one_room_more(r0, spec_room(true, false, true, false));
    lemma_one_room_more(r1, spec_room(true, false, false, true));
    lemma_one_room_more(r2, spec_room(true, false, true, true));
    lemma_one_room_more(r3, spec_room(true, false, false, false));
    lemma_one_room_more(r4, spec_room(true, true, true, true));
    lemma_one_room_more(r5, spec_room(false, false, false, true));
    lemma_one_room_more(r6, spec_room(false, false, true, true));
    lemma_one_room_more(r7, spec_room(true, false, false, true));
    assert(r8 =~= seq![
        spec_room(true, false, true, false),
        spec_room(true, false, false, true),
        spec_room(true, false, true, true),
        spec_room(true, false, false, false),
        spec_room(true, true, true, true),
        spec_room(false, false, false, true),
        spec_room(false, false, true, true),
        spec_room(true, false, false, true),
    ]);
}

/// PV-7. Of two lists that differ only in what the server says, the one has
/// no room more than the other but rooms the account is joined to, that are no
/// spaces, and that the server names in it.
pub proof fn lemma_pv7_the_servers_word_adds_only_joined_rooms(
    rooms: Seq<RoomSeen>,
    other: Seq<RoomSeen>,
)
    requires
        rooms.len() == other.len(),
        forall|i: int|
            0 <= i < rooms.len() ==> (#[trigger] rooms[i]).joined == (#[trigger] other[i]).joined
                && rooms[i].space == other[i].space && rooms[i].here == other[i].here,
    ensures
        forall|i: int| #[trigger]
            spec_mutual_places(other).contains(i) && !spec_mutual_places(rooms).contains(i) ==> 0
                <= i < other.len() && other[i].joined && !other[i].space && other[i].said
                && !other[i].here,
{
    lemma_places_are_the_mutual_rooms(rooms);
    lemma_places_are_the_mutual_rooms(other);
    assert forall|i: int| #[trigger]
        spec_mutual_places(other).contains(i) && !spec_mutual_places(rooms).contains(i) implies 0
        <= i < other.len() && other[i].joined && !other[i].space && other[i].said
        && !other[i].here by {
        let places = spec_mutual_places(other);
        let k = choose|k: int| 0 <= k < places.len() && places[k] == i;
        assert(!spec_mutual(rooms[i]));
    }
}

/// PV-9. Under `cross-signed-devices` a block changes no answer (Q740), and no
/// local trust state changes whether a device reads, nor any answer about
/// another person's device. Only an own device marked as verified may be told
/// apart by it, since it gets the key when it asks (PV-16).
pub proof fn lemma_pv9_a_block_is_passed_over(
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
    trust: Trust,
)
    ensures
        spec_device_reads(
            SendTo::CrossSigned,
            own,
            owner,
            PersonDevice { trust: Trust::Blocked, ..device },
        ) == spec_device_reads(
            SendTo::CrossSigned,
            own,
            owner,
            PersonDevice { trust: Trust::Unset, ..device },
        ),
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
/// gets no key with a message that goes out, and then the own one, held as
/// verified, gets it by asking. So another person's device never does.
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
            &&& ours != theirs ==> ours == DeviceReads::OnRequest && (theirs == DeviceReads::Blocked
                || theirs == DeviceReads::NotSigned || theirs == DeviceReads::NotVerified || theirs
                == DeviceReads::IdentityChanged)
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
        // The same one, blocked: it goes on reading under the default.
        ({
            let device = PersonDevice {
                signed: true,
                trust: Trust::Blocked,
                ..spec_plain_device()
            };
            let own = OwnIdentity::Verified;
            let owner = OwnerIdentity::Current;
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::Blocked
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::Reads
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
/// on: first one verified by cross-signing and blocked, and the same device of
/// another person.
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
            &&& spec_device_reads(SendTo::All, own, owner, device) == DeviceReads::OnRequest
            &&& spec_device_reads(SendTo::CrossSigned, own, owner, device) == DeviceReads::Reads
            &&& spec_device_reads(SendTo::Verified, own, owner, device) == DeviceReads::OnRequest
            &&& spec_device_reads(SendTo::All, own, owner, theirs) == DeviceReads::Blocked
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

} // verus!
