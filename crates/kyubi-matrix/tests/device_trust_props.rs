// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The second check of component 217 (DV-1 to DV-8): every input of
//! `kyubi_core::device_trust`, against D1300's list of what a mark says,
//! read from the record and not from the specification functions (D77).

use kyubi_core::device_trust::{DeviceTrust, ThisDevice, device_trust, this_device, vouched_for};
use kyubi_core::identity_reset::OwnDevice;
use kyubi_core::person::{OwnIdentity, OwnerIdentity, PersonDevice, Trust};

const OWN: [OwnIdentity; 3] = [
    OwnIdentity::Missing,
    OwnIdentity::Unverified,
    OwnIdentity::Verified,
];
const OWNERS: [OwnerIdentity; 3] = [
    OwnerIdentity::Missing,
    OwnerIdentity::Current,
    OwnerIdentity::Changed,
];
const TRUSTS: [Trust; 4] = [
    Trust::Unset,
    Trust::Verified,
    Trust::Ignored,
    Trust::Blocked,
];

/// Every device the facts can describe, those that contradict themselves
/// among them.
fn devices() -> impl Iterator<Item = PersonDevice> {
    (0..32_u8).flat_map(|bits| {
        TRUSTS.map(|trust| PersonDevice {
            this: bits & 1 != 0,
            own_user: bits & 2 != 0,
            signed: bits & 4 != 0,
            verified: bits & 8 != 0,
            dehydrated: bits & 16 != 0,
            trust,
        })
    })
}

/// D1300's list, each line a test of its own in the record's order.
fn listed(own: OwnIdentity, owner: OwnerIdentity, device: PersonDevice) -> DeviceTrust {
    let here = own == OwnIdentity::Verified;
    let lines = [
        (DeviceTrust::Blocked, device.trust == Trust::Blocked),
        (
            DeviceTrust::NotSigned,
            !device.signed || owner == OwnerIdentity::Missing,
        ),
        (DeviceTrust::OwnerChanged, owner == OwnerIdentity::Changed),
        (DeviceTrust::OwnUnverified, device.own_user && !here),
        // The stronger claim needs everything; what is left is signed.
        (DeviceTrust::Verified, device.verified && here),
        (DeviceTrust::Signed, true),
    ];
    let first = lines.iter().find(|(_, holds)| *holds);
    first.expect("the last always holds").0
}

/// DV-1 to DV-5 and DV-7.
#[test]
fn a_mark_says_the_first_line_of_the_record_that_holds() {
    let mut tried = 0;
    for own in OWN {
        for owner in OWNERS {
            for device in devices() {
                let says = device_trust(own, owner, device);
                let case = format!("{own:?}, {owner:?}, {device:?}");
                assert_eq!(says, listed(own, owner, device), "{case}");
                // DV-6, in the facts: nobody vouches for an unsigned one.
                assert!(!vouched_for(says) || device.signed, "{case}");
                tried += 1;
            }
        }
    }
    assert_eq!(tried, 1152);
}

/// DV-6.
#[test]
fn two_answers_are_green() {
    for (trust, green) in [
        (DeviceTrust::Blocked, false),
        (DeviceTrust::NotSigned, false),
        (DeviceTrust::OwnerChanged, false),
        (DeviceTrust::OwnUnverified, false),
        (DeviceTrust::Signed, true),
        (DeviceTrust::Verified, true),
    ] {
        assert_eq!(vouched_for(trust), green, "{trust:?}");
    }
}

/// DV-8, and that the panel agrees with the device's own line.
#[test]
fn this_device_is_verified_by_both_halves() {
    use ThisDevice::{NotVerified, Unknown, Verified};
    let table = [
        (OwnDevice::Unknown, [Unknown; 3]),
        (OwnDevice::Unverified, [NotVerified; 3]),
        (OwnDevice::Verified, [NotVerified, NotVerified, Verified]),
    ];
    for (signed, answers) in table {
        for (own, answer) in OWN.into_iter().zip(answers) {
            assert_eq!(this_device(signed, own), answer, "{signed:?}, {own:?}");
            let signed = signed == OwnDevice::Verified;
            let device = PersonDevice {
                this: true,
                own_user: true,
                signed,
                verified: signed && own == OwnIdentity::Verified,
                trust: Trust::Unset,
                dehydrated: false,
            };
            let owner = match own {
                OwnIdentity::Missing => OwnerIdentity::Missing,
                OwnIdentity::Unverified | OwnIdentity::Verified => OwnerIdentity::Current,
            };
            let line = device_trust(own, owner, device);
            assert_eq!(answer == Verified, line == DeviceTrust::Verified);
        }
    }
}
