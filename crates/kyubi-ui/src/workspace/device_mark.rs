// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How a device's trust is drawn and said, wherever a device is listed
//! ([D1300](../../../../docs/architecture.md#decision-records)): the core
//! says who vouches for it (`kyubi_core::device_trust`), and this is its
//! icon, its colour and its words.

use kyubi_core::device_trust::{DeviceTrust, vouched_for};

use gpui::{AnyElement, Hsla, InteractiveElement as _, IntoElement as _, ParentElement as _};
use gpui::{Styled as _, div};

use crate::assets::Icon;
use crate::theme::{Mark, Tokens, mark_icon};

/// The mark of the device at place `at` of a list, over `grounds`; one whose
/// keys the client doesn't know is not vouched for. Tests find it by its
/// icon and its colour.
pub(super) fn drawn(
    t: &Tokens,
    at: usize,
    trust: Option<DeviceTrust>,
    grounds: &[Hsla],
) -> AnyElement {
    let (icon, ink) = trust.map_or((Icon::ShieldWarning, Mark::Careful), mark);
    div()
        .flex_none()
        .debug_selector(|| format!("device-mark-{at}-{icon:?}-{ink:?}"))
        .child(mark_icon(t, icon, 15., ink, grounds))
        .into_any_element()
}

/// The icon of a device and its colour. The two that are green differ
/// without it.
fn mark(trust: DeviceTrust) -> (Icon, Mark) {
    let icon = match trust {
        DeviceTrust::Verified => Icon::ShieldCheck,
        DeviceTrust::Signed => Icon::Lock,
        DeviceTrust::Blocked
        | DeviceTrust::NotSigned
        | DeviceTrust::OwnerChanged
        | DeviceTrust::OwnUnverified => Icon::ShieldWarning,
    };
    let ink = if vouched_for(trust) {
        Mark::Safe
    } else {
        Mark::Careful
    };
    (icon, ink)
}

/// Who vouches for a device, in words: one of the account's own user's where
/// `own`, and else one of somebody else's.
pub(super) const fn words(trust: DeviceTrust, own: bool) -> &'static str {
    match (trust, own) {
        (DeviceTrust::Blocked, _) => "Blocked",
        (DeviceTrust::NotSigned, true) => "Not verified",
        (DeviceTrust::NotSigned, false) => "Not confirmed by its owner",
        (DeviceTrust::OwnerChanged, true) => {
            "Signed by your account, which has to be verified again"
        }
        (DeviceTrust::OwnerChanged, false) => {
            "Confirmed by its owner, who has to be verified again"
        }
        (DeviceTrust::OwnUnverified, _) => {
            "Signed by your account, which this device has not verified"
        }
        (DeviceTrust::Signed, true) => "Signed by your account",
        (DeviceTrust::Signed, false) => "Confirmed by its owner",
        (DeviceTrust::Verified, _) => "Verified",
    }
}

/// The same for a snapshot.
pub(super) const fn name(trust: DeviceTrust) -> &'static str {
    match trust {
        DeviceTrust::Blocked => "blocked",
        DeviceTrust::NotSigned => "not_signed",
        DeviceTrust::OwnerChanged => "owner_changed",
        DeviceTrust::OwnUnverified => "own_unverified",
        DeviceTrust::Signed => "signed",
        DeviceTrust::Verified => "verified",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Green is only what somebody vouches for, and no two that differ in
    /// that look alike without their colour.
    #[test]
    fn only_a_device_somebody_vouches_for_is_green() {
        let all = [
            (DeviceTrust::Blocked, false),
            (DeviceTrust::NotSigned, false),
            (DeviceTrust::OwnerChanged, false),
            (DeviceTrust::OwnUnverified, false),
            (DeviceTrust::Signed, true),
            (DeviceTrust::Verified, true),
        ];
        for (trust, green) in all {
            let (icon, ink) = mark(trust);
            assert_eq!(ink == Mark::Safe, green, "{trust:?}");
            assert_eq!(icon != Icon::ShieldWarning, green, "{trust:?}");
        }
        assert!(mark(DeviceTrust::Signed).0 != mark(DeviceTrust::Verified).0);
    }
}
