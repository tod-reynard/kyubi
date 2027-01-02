// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kyubi's own answers about who is trusted (D1414): each function gathers
//! the facts and the signatures that held, and asks the core
//! (`kyubi_core::own_master`, OI-1 to OI-8, and `kyubi_core::trust_chain`,
//! GV-1 to GV-11). Nothing here looks at what matrix-sdk thinks.

use kyubi_core::own_master::{
    Comparison, Key, OwnFacts, OwnMaster, OwnRefusal, only_key, own_master,
};
use kyubi_core::person::SendTo;
use kyubi_core::trust_chain::{
    GiveRefusal, Heard, Owner, Payload, Recipient, Sender, back_up, give, person_verified, sender,
};
use matrix_sdk::ruma::UserId;
use matrix_sdk_base::crypto::{DeviceData, UserIdentityData};
use serde::Serialize;

use super::record::Record;
use super::signed::{Held, Signed, key};

/// Whether an identity of the account's user is its own, by `record` and a
/// comparison that has just ended.
pub(super) fn own(
    me: &UserId,
    identity: &UserIdentityData,
    record: &Record,
    compared: Option<Comparison<'_>>,
) -> Result<OwnMaster, OwnRefusal> {
    let master = Signed::read(identity.master_key());
    let keys = master
        .as_ref()
        .map(|master| master.cross_signing_keys("master"))
        .unwrap_or_default();
    own_master(OwnFacts {
        me: me.as_str(),
        of: master.as_ref().and_then(Signed::user).unwrap_or_default(),
        keys: &keys,
        kept: record.own.map(Into::into),
        held: record.held.map(Into::into),
        compared,
    })
}

/// The one master key of an identity.
pub(super) fn master_of(identity: &UserIdentityData) -> Option<Key> {
    only_key(&Signed::read(identity.master_key())?.cross_signing_keys("master"))
}

/// The account's own identity with what hangs from it, by which everybody
/// else is judged.
pub(super) struct Judge<'a> {
    me: &'a UserId,
    own: Option<OwnMaster>,
    /// The account's own master key, if it has one.
    master: Option<Key>,
    /// Its own self-signing and user-signing key, as far as it signed them.
    devices_by: Option<Key>,
    people_by: Option<Key>,
    identity: Option<&'a UserIdentityData>,
    record: &'a Record,
}

impl<'a> Judge<'a> {
    /// For the account of `me`, whose identity matrix-sdk has as `identity`.
    pub(super) fn new(
        me: &'a UserId,
        identity: Option<&'a UserIdentityData>,
        own: Option<OwnMaster>,
        record: &'a Record,
    ) -> Self {
        let master = own.as_ref().and_then(|own| own.key_for(me.as_str()));
        let mut judge = Self {
            me,
            own,
            master,
            devices_by: None,
            people_by: None,
            identity,
            record,
        };
        let mut held = Held::default();
        (judge.devices_by, judge.people_by) = judge.own_keys(&mut held);
        judge
    }

    /// Puts the account's own signatures among those that held.
    fn own_keys(&self, held: &mut Held) -> (Option<Key>, Option<Key>) {
        let (Some(master), Some(identity)) = (self.master, self.identity) else {
            return (None, None);
        };
        let me = self.me.as_str();
        let devices_by = Signed::read(identity.self_signing_key())
            .and_then(|signed| held.self_signing(me, master, &signed));
        let people_by = identity
            .user_signing_key()
            .and_then(Signed::read)
            .and_then(|signed| held.user_signing(me, master, &signed));
        (devices_by, people_by)
    }

    /// What is known of somebody else, with the signatures on their identity
    /// put among those that held, and the key that signs their devices.
    fn owner(
        &self,
        user: &UserId,
        identity: Option<&UserIdentityData>,
        held: &mut Held,
    ) -> (Owner, Option<Key>) {
        let verified_as = self.record.people.get(user).copied().map(Into::into);
        let master = identity.and_then(master_of);
        let (Some(identity), Some(key)) = (identity, master) else {
            return (
                Owner {
                    master: None,
                    verified_as,
                },
                None,
            );
        };
        if let Some(by) = self.people_by
            && let Some(signed) = Signed::read(identity.master_key())
        {
            held.master(self.me.as_str(), by, &signed);
        }
        let devices_by = Signed::read(identity.self_signing_key())
            .and_then(|signed| held.self_signing(user.as_str(), key, &signed));
        (
            Owner {
                master,
                verified_as,
            },
            devices_by,
        )
    }

    /// The master key under which the account has verified this person, if it
    /// has.
    pub(super) fn verified(&self, user: &UserId, identity: &UserIdentityData) -> Option<Key> {
        let mut held = Held::default();
        let _keys = self.own_keys(&mut held);
        let (owner, _) = self.owner(user, Some(identity), &mut held);
        person_verified(
            self.me.as_str(),
            &self.own,
            user.as_str(),
            owner.master,
            &held.checked(),
        )
        .then_some(owner.master)
        .flatten()
    }

    /// Whether the key of messages to come may go to this device, where
    /// matrix-sdk would share it for the signature of its owner.
    pub(super) fn room_key(
        &self,
        device: &DeviceData,
        identity: Option<&UserIdentityData>,
        send_to: SendTo,
    ) -> Result<(), GiveRefusal> {
        let user = device.user_id();
        let mut held = Held::default();
        let _keys = self.own_keys(&mut held);
        let (owner, devices_by) = if user == self.me {
            let nobody = Owner {
                master: None,
                verified_as: None,
            };
            (nobody, self.devices_by)
        } else {
            self.owner(user, identity, &mut held)
        };
        let signing = device.ed25519_key().map(|signing| key(*signing.as_bytes()));
        let agreement = device.curve25519_key().map(|key_| key(key_.to_bytes()));
        let (Some(signing), Some(agreement)) = (signing, agreement) else {
            return Err(GiveRefusal::NotSigned);
        };
        if let Some(by) = devices_by
            && let Some(signed) = Signed::read(device.as_device_keys())
        {
            held.device(user.as_str(), by, &signed);
        }
        give(
            self.me.as_str(),
            &self.own,
            Payload::RoomKey,
            send_to,
            Recipient {
                user: user.as_str(),
                device: device.device_id().as_str(),
                signing,
                agreement,
                blocked: device.is_blacklisted(),
            },
            owner,
            &held.checked(),
        )
    }

    /// What may be said of who sent a room key. `devices` are those of the
    /// person it names.
    pub(super) fn sender<'d>(
        &self,
        user: &UserId,
        heard: (Key, Key, bool),
        identity: Option<&UserIdentityData>,
        devices: impl Iterator<Item = &'d DeviceData>,
    ) -> Sender {
        let mut held = Held::default();
        let _keys = self.own_keys(&mut held);
        let (owner, devices_by) = if user == self.me {
            let nobody = Owner {
                master: None,
                verified_as: None,
            };
            (nobody, self.devices_by)
        } else {
            self.owner(user, identity, &mut held)
        };
        let (signing, agreement, first_hand) = heard;
        if let Some(by) = devices_by {
            // The one it came from; the signature says whether it is.
            let of = |device: &&DeviceData| {
                device.curve25519_key().map(|key_| key(key_.to_bytes())) == Some(agreement)
            };
            for signed in devices
                .filter(of)
                .filter_map(|device| Signed::read(device.as_device_keys()))
            {
                held.device(user.as_str(), by, &signed);
            }
        }
        sender(
            self.me.as_str(),
            &self.own,
            owner,
            Heard {
                from: user.as_str(),
                signing,
                agreement,
                first_hand,
            },
            &held.checked(),
        )
    }

    /// Whether the key backup may be given room keys. `gives` is the public
    /// key that the private one here gives, and `named` what the homeserver
    /// says of the backup, none where that was not asked.
    pub(super) fn backup(&self, gives: Key, named: Option<&impl Serialize>) -> bool {
        let mut held = Held::default();
        let named = match named {
            // What the recovery key opened needs no word of the homeserver's:
            // matrix-sdk encrypts to the public key of the private one.
            None => Some(gives),
            Some(named) => Signed::read(named)
                .and_then(|signed| held.backup(self.me.as_str(), self.master, &signed)),
        };
        named.is_some_and(|named| {
            back_up(
                self.me.as_str(),
                &self.own,
                named,
                gives,
                self.record.backup.map(Into::into),
                &held.checked(),
            )
        })
    }
}
