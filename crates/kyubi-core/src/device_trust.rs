// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the mark of a device says: who vouches for it, whatever it is sent
//! (D1300).
//!
//! Component 217 of [verification.md](../../../docs/verification.md),
//! properties DV-1 to DV-8.
//!
//! [`device_trust`] says of a device what the account knows of it,
//! [`vouched_for`] which of these answers has a green mark, and
//! [`this_device`] whether the device the account runs on is verified.
//! Whether a device reads what the account sends is another question, and
//! [`device_reads`](crate::person::device_reads) answers it.
use crate::identity_reset::OwnDevice;
use crate::person::{OwnIdentity, OwnerIdentity, PersonDevice, Trust};
use vstd::prelude::*;

verus! {

/// What the account knows of a device. Of several that hold, the first is
/// said.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceTrust {
    /// This account blocks it.
    Blocked,
    /// Its owner's identity did not sign it, or the account knows of no such
    /// identity.
    NotSigned,
    /// Its owner's identity signed it, but the owner is no longer verified as
    /// they were.
    OwnerChanged,
    /// The account's own identity signed it, and the device the account runs
    /// on has not verified that identity.
    OwnUnverified,
    /// Its owner's identity signed it, and the account has not verified that
    /// identity.
    Signed,
    /// Its owner's identity signed it, and the account has verified that
    /// identity.
    Verified,
}

/// Whether the device the account runs on is verified.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThisDevice {
    /// Nobody knows yet.
    Unknown,
    /// The account's identity signed it, and it has verified that identity.
    Verified,
    /// One of the two is missing.
    NotVerified,
}

/// DV-1 to DV-5. What is said of a device: the first of D1300's list that
/// holds.
pub closed spec fn spec_device_trust(
    own: OwnIdentity,
    owner: OwnerIdentity,
    device: PersonDevice,
) -> DeviceTrust {
    if device.trust == Trust::Blocked {
        DeviceTrust::Blocked
    } else if !device.signed || owner == OwnerIdentity::Missing {
        DeviceTrust::NotSigned
    } else if owner == OwnerIdentity::Changed {
        DeviceTrust::OwnerChanged
    } else if device.own_user && own != OwnIdentity::Verified {
        DeviceTrust::OwnUnverified
    } else if device.verified && own == OwnIdentity::Verified {
        DeviceTrust::Verified
    } else {
        DeviceTrust::Signed
    }
}

/// DV-6. Whether somebody vouches for the device.
pub closed spec fn spec_vouched_for(trust: DeviceTrust) -> bool {
    match trust {
        DeviceTrust::Signed | DeviceTrust::Verified => true,
        DeviceTrust::Blocked
        | DeviceTrust::NotSigned
        | DeviceTrust::OwnerChanged
        | DeviceTrust::OwnUnverified => false,
    }
}

/// DV-8. Whether the device the account runs on is verified.
pub closed spec fn spec_this_device(signed: OwnDevice, own: OwnIdentity) -> ThisDevice {
    match (signed, own) {
        (OwnDevice::Unknown, _) => ThisDevice::Unknown,
        (OwnDevice::Verified, OwnIdentity::Verified) => ThisDevice::Verified,
        _ => ThisDevice::NotVerified,
    }
}

/// Decides what the mark of a device and the words beside it say of it.
///
/// - DV-1: *blocked* exactly when this account blocks it.
/// - DV-2: else *not signed* exactly when its owner's identity did not sign
///   it or is not known.
/// - DV-3: else *owner changed* exactly when its owner is no longer verified
///   as they were.
/// - DV-4: else *own identity not verified* exactly when it is a device of
///   the account's own user and the account's identity is missing or not
///   verified on this device.
/// - DV-5: else *verified* when it is verified by cross-signing and the
///   account's own identity is verified, and *signed* otherwise.
/// - DV-7: no other trust set by hand counts, nor does which device it is.
///
/// The function has no precondition and never panics.
pub fn device_trust(own: OwnIdentity, owner: OwnerIdentity, device: PersonDevice) -> (trust:
    DeviceTrust)
    ensures
        trust == spec_device_trust(own, owner, device),
        // DV-1.
        trust == DeviceTrust::Blocked <==> device.trust == Trust::Blocked,
        // DV-2.
        trust == DeviceTrust::NotSigned <==> device.trust != Trust::Blocked && (!device.signed
            || owner == OwnerIdentity::Missing),
        // DV-3.
        trust == DeviceTrust::OwnerChanged <==> device.trust != Trust::Blocked && device.signed
            && owner == OwnerIdentity::Changed,
        // DV-4.
        trust == DeviceTrust::OwnUnverified <==> device.trust != Trust::Blocked && device.signed
            && owner == OwnerIdentity::Current && device.own_user && (own == OwnIdentity::Missing
            || own == OwnIdentity::Unverified),
        // DV-5.
        trust == DeviceTrust::Signed <==> device.trust != Trust::Blocked && device.signed && owner
            == OwnerIdentity::Current && if own == OwnIdentity::Verified {
            !device.verified
        } else {
            !device.own_user
        },
        trust == DeviceTrust::Verified <==> device.trust != Trust::Blocked && device.signed && owner
            == OwnerIdentity::Current && own == OwnIdentity::Verified && device.verified,
{
    if matches!(device.trust, Trust::Blocked) {
        return DeviceTrust::Blocked;
    }
    if !device.signed {
        return DeviceTrust::NotSigned;
    }
    match owner {
        OwnerIdentity::Missing => DeviceTrust::NotSigned,
        OwnerIdentity::Changed => DeviceTrust::OwnerChanged,
        OwnerIdentity::Current => match own {
            OwnIdentity::Verified => if device.verified {
                DeviceTrust::Verified
            } else {
                DeviceTrust::Signed
            },
            OwnIdentity::Missing | OwnIdentity::Unverified => if device.own_user {
                DeviceTrust::OwnUnverified
            } else {
                DeviceTrust::Signed
            },
        },
    }
}

/// Decides whether the mark of a device is green.
///
/// - DV-6: exactly for *signed* and *verified*.
///
/// The function has no precondition and never panics.
pub fn vouched_for(trust: DeviceTrust) -> (green: bool)
    ensures
        green == spec_vouched_for(trust),
        // DV-6.
        green <==> trust == DeviceTrust::Signed || trust == DeviceTrust::Verified,
{
    match trust {
        DeviceTrust::Signed | DeviceTrust::Verified => true,
        DeviceTrust::Blocked
        | DeviceTrust::NotSigned
        | DeviceTrust::OwnerChanged
        | DeviceTrust::OwnUnverified => false,
    }
}

/// Decides whether the device the account runs on is verified.
///
/// `signed` is matrix-sdk's `verification_state`, whose `Verified` says that
/// the account's identity signed the device and no more.
///
/// - DV-8: unknown exactly while the SDK does not know whether it is signed,
///   and else verified exactly when it is signed and has verified the
///   account's identity.
///
/// The function has no precondition and never panics.
pub fn this_device(signed: OwnDevice, own: OwnIdentity) -> (this: ThisDevice)
    ensures
        this == spec_this_device(signed, own),
        // DV-8.
        this == ThisDevice::Unknown <==> signed == OwnDevice::Unknown,
        this == ThisDevice::Verified <==> signed == OwnDevice::Verified && own
            == OwnIdentity::Verified,
        this == ThisDevice::NotVerified <==> signed == OwnDevice::Unverified || (signed
            == OwnDevice::Verified && own != OwnIdentity::Verified),
{
    match (signed, own) {
        (OwnDevice::Unknown, _) => ThisDevice::Unknown,
        (OwnDevice::Verified, OwnIdentity::Verified) => ThisDevice::Verified,
        (OwnDevice::Verified, OwnIdentity::Missing | OwnIdentity::Unverified)
        | (OwnDevice::Unverified, _) => ThisDevice::NotVerified,
    }
}

/// DV-6. When a mark is green, in the facts and not in the answers: never for
/// a blocked device, one that nobody signed, one whose owner changed, or one
/// of the account's own that only an unverified identity signed; and for every
/// other one.
proof fn lemma_dv6_green_by_the_facts(own: OwnIdentity, owner: OwnerIdentity, device: PersonDevice)
    ensures
        spec_vouched_for(spec_device_trust(own, owner, device)) <==> {
            &&& device.signed
            &&& owner == OwnerIdentity::Current
            &&& device.trust != Trust::Blocked
            &&& device.own_user ==> own == OwnIdentity::Verified
        },
{
}

/// DV-7. Two devices that differ in trust set by hand, short of a block, in
/// whether they are this one or in whether they are dehydrated have the same
/// mark.
proof fn lemma_dv7_trust_by_hand_counts_for_nothing(
    own: OwnIdentity,
    owner: OwnerIdentity,
    one: PersonDevice,
    other: PersonDevice,
)
    requires
        one.trust != Trust::Blocked,
        other.trust != Trust::Blocked,
        one.own_user == other.own_user,
        one.signed == other.signed,
        one.verified == other.verified,
    ensures
        spec_device_trust(own, owner, one) == spec_device_trust(own, owner, other),
{
}

/// DV-8. Where the reads agree, the verification panel calls this device
/// verified exactly when its mark among the account's devices does.
proof fn lemma_dv8_the_panel_agrees_with_the_mark(
    signed: OwnDevice,
    own: OwnIdentity,
    device: PersonDevice,
)
    requires
        device.own_user,
        device.trust != Trust::Blocked,
        device.signed == (signed == OwnDevice::Verified),
        device.verified == (device.signed && own == OwnIdentity::Verified),
    ensures
        spec_this_device(signed, own) == ThisDevice::Verified <==> spec_device_trust(
            own,
            OwnerIdentity::Current,
            device,
        ) == DeviceTrust::Verified,
{
}

/// D1300's cases, each one input and what is said of it. The first is the
/// device that somebody else added to a verified person: it is not signed, and
/// was marked as verified by hand once.
proof fn lemma_dv_by_example()
    ensures
        spec_device_trust(
            OwnIdentity::Verified,
            OwnerIdentity::Current,
            PersonDevice {
                this: false,
                own_user: false,
                signed: false,
                verified: false,
                trust: Trust::Verified,
                dehydrated: false,
            },
        ) == DeviceTrust::NotSigned,
        // A device of somebody the account never verified.
        spec_device_trust(
            OwnIdentity::Verified,
            OwnerIdentity::Current,
            PersonDevice {
                this: false,
                own_user: false,
                signed: true,
                verified: false,
                trust: Trust::Unset,
                dehydrated: false,
            },
        ) == DeviceTrust::Signed,
        // The same, blocked, where its owner changed too.
        spec_device_trust(
            OwnIdentity::Verified,
            OwnerIdentity::Changed,
            PersonDevice {
                this: false,
                own_user: false,
                signed: true,
                verified: false,
                trust: Trust::Blocked,
                dehydrated: false,
            },
        ) == DeviceTrust::Blocked,
        // This device, signed by an identity that it has not verified: the
        // account manager and the verification panel.
        spec_device_trust(
            OwnIdentity::Unverified,
            OwnerIdentity::Current,
            PersonDevice {
                this: true,
                own_user: true,
                signed: true,
                verified: false,
                trust: Trust::Verified,
                dehydrated: false,
            },
        ) == DeviceTrust::OwnUnverified,
        spec_this_device(OwnDevice::Verified, OwnIdentity::Unverified) == ThisDevice::NotVerified,
        // The same after the account's own identity was replaced.
        spec_device_trust(
            OwnIdentity::Unverified,
            OwnerIdentity::Changed,
            PersonDevice {
                this: true,
                own_user: true,
                signed: true,
                verified: false,
                trust: Trust::Verified,
                dehydrated: false,
            },
        ) == DeviceTrust::OwnerChanged,
{
}

} // verus!
