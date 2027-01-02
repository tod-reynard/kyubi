// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What may be said of a message's post-quantum protection (D1420, D720).
//!
//! Component 241 of [verification.md](../../../docs/verification.md),
//! properties PQ-10 to PQ-13.
//!
//! A message is protected where every copy of its room key that Kyubi can know
//! of went through an upgraded session. [`claim`] says so, or gives the first
//! reason why not. Which session a key takes is
//! [`route`](crate::pq_session::route)'s.
use vstd::prelude::*;

verus! {

/// Whether a device handed this room key to a key backup on a server, or may
/// have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BacksUp {
    /// It said in the upgraded session, before it got the key, that it backs
    /// nothing up, and has not said otherwise since.
    No,
    /// It said otherwise before it got the key or after.
    Yes,
    /// It had not said by then.
    Unknown,
}

/// One device that got the message's room key, this one left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipient {
    /// The key went to it through an upgraded session, every time it went.
    pub upgraded: bool,
    /// It is a dehydrated device.
    pub dehydrated: bool,
    /// What may have become of the key there.
    pub backs_up: BacksUp,
}

/// Why a message is not called protected, the first that holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exposed {
    /// A dehydrated device has the key. It can't have the upgrade.
    Dehydrated,
    /// It went to a device outside an upgraded session.
    Device,
    /// This device's own key backup has it.
    OwnBackup,
    /// Another device may have put it in a backup.
    OtherBackup,
    /// This device doesn't know of everybody who has it.
    Unknown,
}

/// What may be said of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// Its key was sent with post-quantum protection, to everybody.
    Protected,
    /// It was not, or it can't be known.
    Not(Exposed),
}

/// Whether the key is safe with this device: it came through an upgraded
/// session, the device isn't a dehydrated one, and it said that it backs
/// nothing up.
pub open spec fn spec_safe(r: Recipient) -> bool {
    r.upgraded && !r.dehydrated && r.backs_up is No
}

/// PQ-10 to PQ-12. What may be said of a message.
pub closed spec fn spec_claim(
    recipients: Seq<Recipient>,
    own_backup: bool,
    complete: bool,
) -> Claim {
    if exists|i: int| 0 <= i < recipients.len() && (#[trigger] recipients[i]).dehydrated {
        Claim::Not(Exposed::Dehydrated)
    } else if exists|i: int| 0 <= i < recipients.len() && !(#[trigger] recipients[i]).upgraded {
        Claim::Not(Exposed::Device)
    } else if own_backup {
        Claim::Not(Exposed::OwnBackup)
    } else if exists|i: int|
        0 <= i < recipients.len() && !((#[trigger] recipients[i]).backs_up is No) {
        Claim::Not(Exposed::OtherBackup)
    } else if !complete {
        Claim::Not(Exposed::Unknown)
    } else {
        Claim::Protected
    }
}

/// Decides what may be said of a message. `recipients` is every device that
/// this one knows was given its room key, by itself or by another, at any
/// time. `own_backup` says that the key is in this account's backup, was there,
/// or may still be put there by this device. `complete` says that this device
/// made the key, so that it gave the key to everybody who was meant to have it.
///
/// - PQ-10: a message is called protected exactly where this device made the
///   key, the key is safe with every recipient, and it is in no backup of this
///   device. So no received message is: its sender alone knows who else got the
///   key.
/// - PQ-11: where it is not, the reason is the first of these that holds: a
///   dehydrated device, one that got the key outside an upgraded session, the
///   own backup, another's, and that not everybody is known.
/// - PQ-13: the function has no precondition and never panics.
pub fn claim(recipients: &[Recipient], own_backup: bool, complete: bool) -> (says: Claim)
    ensures
        says == spec_claim(recipients@, own_backup, complete),
        // PQ-10.
        says is Protected <==> complete && !own_backup && forall|i: int|
            0 <= i < recipients@.len() ==> spec_safe(#[trigger] recipients@[i]),
        // PQ-11.
        says == Claim::Not(Exposed::Dehydrated) <==> exists|i: int|
            0 <= i < recipients@.len() && (#[trigger] recipients@[i]).dehydrated,
        says == Claim::Not(Exposed::OwnBackup) <==> own_backup && forall|i: int|
            0 <= i < recipients@.len() ==> (#[trigger] recipients@[i]).upgraded
                && !recipients@[i].dehydrated,
        says == Claim::Not(Exposed::Unknown) <==> !complete && !own_backup && forall|i: int|
            0 <= i < recipients@.len() ==> spec_safe(#[trigger] recipients@[i]),
{
    let mut asleep = false;
    let mut outside = false;
    let mut backup = false;
    let mut i = 0;
    while i < recipients.len()
        invariant
            0 <= i <= recipients@.len(),
            asleep <==> exists|j: int| 0 <= j < i && (#[trigger] recipients@[j]).dehydrated,
            outside <==> exists|j: int| 0 <= j < i && !(#[trigger] recipients@[j]).upgraded,
            backup <==> exists|j: int| 0 <= j < i && !((#[trigger] recipients@[j]).backs_up is No),
        decreases recipients@.len() - i,
    {
        let recipient = recipients[i];
        assert(recipients@[i as int] == recipient);
        asleep = asleep || recipient.dehydrated;
        outside = outside || !recipient.upgraded;
        backup = backup || !matches!(recipient.backs_up, BacksUp::No);
        i += 1;
    }
    if asleep {
        Claim::Not(Exposed::Dehydrated)
    } else if outside {
        Claim::Not(Exposed::Device)
    } else if own_backup {
        Claim::Not(Exposed::OwnBackup)
    } else if backup {
        Claim::Not(Exposed::OtherBackup)
    } else if !complete {
        Claim::Not(Exposed::Unknown)
    } else {
        Claim::Protected
    }
}

/// PQ-12. Another copy of the key never makes a message protected, and neither
/// does a backup, or a recipient that turns out to be less safe.
pub proof fn lemma_pq12_a_copy_never_helps(
    recipients: Seq<Recipient>,
    more: Recipient,
    at: int,
    own_backup: bool,
    complete: bool,
)
    requires
        0 <= at < recipients.len(),
    ensures
        spec_claim(recipients.push(more), own_backup, complete) is Protected ==> spec_claim(
            recipients,
            own_backup,
            complete,
        ) is Protected && spec_safe(more),
        !(spec_claim(recipients, true, complete) is Protected),
        !(spec_claim(recipients, own_backup, false) is Protected),
        !spec_safe(more) ==> !(spec_claim(
            recipients.update(at, more),
            own_backup,
            complete,
        ) is Protected),
{
    let all = recipients.push(more);
    if spec_claim(all, own_backup, complete) is Protected {
        assert(all[recipients.len() as int] == more);
        assert forall|i: int| 0 <= i < recipients.len() implies spec_safe(
            #[trigger] recipients[i],
        ) by {
            assert(all[i] == recipients[i]);
        }
    }
    assert(recipients.update(at, more)[at] == more);
}

/// PQ-10 and PQ-11 in values: a chat of two people with Kyubi, then with an
/// Element beside it, a dehydrated device, a backup of each side, and a device
/// that had not said anything yet. A message that nobody else got is as safe
/// as this device, and one that somebody else sent is never called protected.
pub proof fn lemma_pq10_chats_in_values()
    ensures
        ({
            let kyubi = Recipient { upgraded: true, dehydrated: false, backs_up: BacksUp::No };
            let element = Recipient {
                upgraded: false,
                dehydrated: false,
                backs_up: BacksUp::Unknown,
            };
            let asleep = Recipient { dehydrated: true, ..kyubi };
            let keeps = Recipient { backs_up: BacksUp::Yes, ..kyubi };
            let silent = Recipient { backs_up: BacksUp::Unknown, ..kyubi };
            &&& spec_claim(seq![kyubi, kyubi], false, true) is Protected
            &&& spec_claim(Seq::empty(), false, true) is Protected
            &&& spec_claim(seq![kyubi, element], false, true) == Claim::Not(Exposed::Device)
            &&& spec_claim(seq![kyubi, element], true, true) == Claim::Not(Exposed::Device)
            &&& spec_claim(seq![element, asleep], true, true) == Claim::Not(Exposed::Dehydrated)
            &&& spec_claim(seq![kyubi, keeps], true, true) == Claim::Not(Exposed::OwnBackup)
            &&& spec_claim(seq![kyubi, keeps], false, true) == Claim::Not(Exposed::OtherBackup)
            &&& spec_claim(seq![kyubi], false, false) == Claim::Not(Exposed::Unknown)
            &&& spec_claim(Seq::empty(), false, false) == Claim::Not(Exposed::Unknown)
            &&& spec_claim(seq![silent], false, true) == Claim::Not(Exposed::OtherBackup)
        }),
{
    let kyubi = Recipient { upgraded: true, dehydrated: false, backs_up: BacksUp::No };
    let element = Recipient { upgraded: false, dehydrated: false, backs_up: BacksUp::Unknown };
    let asleep = Recipient { dehydrated: true, ..kyubi };
    let keeps = Recipient { backs_up: BacksUp::Yes, ..kyubi };
    let silent = Recipient { backs_up: BacksUp::Unknown, ..kyubi };
    assert(!seq![kyubi, element][1].upgraded);
    assert(seq![element, asleep][1].dehydrated);
    assert(!(seq![kyubi, keeps][1].backs_up is No));
    assert(!(seq![silent][0].backs_up is No));
}

} // verus!
