// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What hangs from the account's own master key by signatures: who is
//! verified, which device may be given which keys, whether room keys may go
//! into the key backup, and whose message it is (D1414).
//!
//! Component 239 of [verification.md](../../../docs/verification.md),
//! properties GV-1 to GV-11.
//!
//! The shell checks each signature with a library of its own and hands in
//! those that held ([`Checked`]), each with what the signed bytes say.
//! [`person_verified`] looks for the chain to a person, [`give`] decides
//! whether a message may be encrypted to a device, [`back_up`] whether room
//! keys may be uploaded, and [`sender`] what may be said of who sent a
//! message. None of them is told what matrix-sdk thinks;
//! [`verdict`](crate::own_master::verdict) puts the two answers together.
#[cfg(verus_only)]
use crate::own_master::spec_key_for;
use crate::own_master::{Key, OwnMaster};
use crate::person::SendTo;
use crate::registry::same_text;
use vstd::prelude::*;

verus! {

/// What one signature vouches for, read from the bytes that were signed.
#[derive(Clone, Copy)]
pub enum Says<'a> {
    /// This is the user's self-signing key.
    SelfSigning {
        /// The user ID.
        user: &'a str,
        /// The key.
        key: Key,
    },
    /// This is the user's user-signing key.
    UserSigning {
        /// The user ID.
        user: &'a str,
        /// The key.
        key: Key,
    },
    /// This is the person's master key.
    Master {
        /// The user ID.
        user: &'a str,
        /// The key.
        key: Key,
    },
    /// This device is the user's, and these are its keys.
    Device {
        /// The user ID.
        user: &'a str,
        /// The device ID.
        device: &'a str,
        /// Its Ed25519 key.
        signing: Key,
        /// Its Curve25519 key.
        agreement: Key,
    },
    /// This is the public key of the account's key backup. Its signed bytes
    /// name no user.
    Backup {
        /// The key.
        key: Key,
    },
}

/// A signature that Kyubi checked with its own library and that held.
#[derive(Clone, Copy)]
pub struct Checked<'a> {
    /// The key that made it.
    pub by: Key,
    /// What it vouches for.
    pub says: Says<'a>,
}

/// [`Says`] with its texts as the specification reads them.
pub enum SaysModel {
    /// [`Says::SelfSigning`].
    SelfSigning {
        /// The user ID.
        user: Seq<char>,
        /// The key.
        key: Key,
    },
    /// [`Says::UserSigning`].
    UserSigning {
        /// The user ID.
        user: Seq<char>,
        /// The key.
        key: Key,
    },
    /// [`Says::Master`].
    Master {
        /// The user ID.
        user: Seq<char>,
        /// The key.
        key: Key,
    },
    /// [`Says::Device`].
    Device {
        /// The user ID.
        user: Seq<char>,
        /// The device ID.
        device: Seq<char>,
        /// Its Ed25519 key.
        signing: Key,
        /// Its Curve25519 key.
        agreement: Key,
    },
    /// [`Says::Backup`].
    Backup {
        /// The key.
        key: Key,
    },
}

impl<'a> View for Says<'a> {
    type V = SaysModel;

    open spec fn view(&self) -> SaysModel {
        match *self {
            Says::SelfSigning { user, key } => SaysModel::SelfSigning { user: user@, key },
            Says::UserSigning { user, key } => SaysModel::UserSigning { user: user@, key },
            Says::Master { user, key } => SaysModel::Master { user: user@, key },
            Says::Device { user, device, signing, agreement } => SaysModel::Device {
                user: user@,
                device: device@,
                signing,
                agreement,
            },
            Says::Backup { key } => SaysModel::Backup { key },
        }
    }
}

/// Whether one of the signatures is by this key and vouches for this.
pub open spec fn spec_said(checked: Seq<Checked>, by: Key, says: SaysModel) -> bool {
    exists|i: int|
        0 <= i < checked.len() && (#[trigger] checked[i]).by == by && checked[i].says@ == says
}

/// What an encrypted message to one device carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Payload {
    /// The key of messages to come, or a forwarded one from the message on at
    /// which the device was given it before.
    RoomKey,
    /// Where to find the keys of a room's past, and how to open them.
    History,
    /// A forwarded room key from the first message on that the account can
    /// read with it.
    WholeKey,
    /// A private cross-signing key, or the key of the backup.
    Secret,
    /// Nothing.
    Nothing,
    /// Anything else.
    Unknown,
}

/// A device that a message is about to be encrypted to.
#[derive(Clone, Copy)]
pub struct Recipient<'a> {
    /// Whose it is: the user ID.
    pub user: &'a str,
    /// The device ID.
    pub device: &'a str,
    /// Its Ed25519 key, as matrix-sdk is about to use it.
    pub signing: Key,
    /// Its Curve25519 key, likewise.
    pub agreement: Key,
    /// Whether this account blocks it.
    pub blocked: bool,
}

/// What the account knows of the device's owner, where that is somebody else.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    /// The one key of their master key, none when it has another shape
    /// ([`only_key`](crate::own_master::only_key)).
    pub master: Option<Key>,
    /// Kyubi's own record: the user verified them, and has not let that go
    /// (D870).
    pub once_verified: bool,
}

/// Why a device is not given something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GiveRefusal {
    /// Nobody made a rule for such a message.
    NoRule,
    /// The account blocks the device.
    Blocked,
    /// The account has no own master key that Kyubi can vouch for.
    NoOwnMaster,
    /// This goes to the account's own devices alone.
    NotOwn,
    /// The owner was verified, and is not under the identity they have now.
    OwnerChanged,
    /// No chain of signatures leads from the owner's master key to the device.
    NotSigned,
    /// The owner is not verified, and `send_to` asks for that.
    NotVerified,
}

/// GV-1. The user with this master key owns this device with these very keys:
/// the master key signed a self-signing key, and that one the device.
pub open spec fn spec_owns(
    checked: Seq<Checked>,
    master: Key,
    user: Seq<char>,
    device: Seq<char>,
    signing: Key,
    agreement: Key,
) -> bool {
    exists|between: Key|
        {
            &&& #[trigger] spec_said(checked, master, SaysModel::SelfSigning { user, key: between })
            &&& spec_said(checked, between, SaysModel::Device { user, device, signing, agreement })
        }
}

/// GV-2. The account verified the person under this master key: its own master
/// key signed a user-signing key, and that one the person's master key.
pub open spec fn spec_verified(
    checked: Seq<Checked>,
    own: Key,
    me: Seq<char>,
    person: Seq<char>,
    master: Key,
) -> bool {
    exists|between: Key|
        {
            &&& #[trigger] spec_said(
                checked,
                own,
                SaysModel::UserSigning { user: me, key: between },
            )
            &&& spec_said(checked, between, SaysModel::Master { user: person, key: master })
        }
}

/// GV-3 to GV-8. Whether the message may be encrypted to the device, or why
/// not: the first that holds.
pub open spec fn spec_give(
    me: Seq<char>,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
) -> Result<(), GiveRefusal> {
    if payload == Payload::Nothing {
        Ok(())
    } else if payload == Payload::Unknown {
        Err(GiveRefusal::NoRule)
    } else if to.blocked {
        Err(GiveRefusal::Blocked)
    } else if payload == Payload::RoomKey && send_to == SendTo::All {
        Ok(())
    } else if own is None {
        Err(GiveRefusal::NoOwnMaster)
    } else if to.user@ == me {
        if spec_owns(checked, own->0, me, to.device@, to.signing, to.agreement) {
            Ok(())
        } else {
            Err(GiveRefusal::NotSigned)
        }
    } else if payload == Payload::WholeKey || payload == Payload::Secret {
        Err(GiveRefusal::NotOwn)
    } else if owner.master is None {
        Err(GiveRefusal::NotSigned)
    } else if owner.once_verified && !spec_verified(
        checked,
        own->0,
        me,
        to.user@,
        owner.master->0,
    ) {
        Err(GiveRefusal::OwnerChanged)
    } else if !spec_owns(checked, owner.master->0, to.user@, to.device@, to.signing, to.agreement) {
        Err(GiveRefusal::NotSigned)
    } else if send_to == SendTo::Verified && !spec_verified(
        checked,
        own->0,
        me,
        to.user@,
        owner.master->0,
    ) {
        Err(GiveRefusal::NotVerified)
    } else {
        Ok(())
    }
}

/// Where the private key of the backup comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackupSource {
    /// The user's recovery key opened it.
    Recovered,
    /// Anywhere else, or from where is not known.
    Other,
}

/// GV-9. Whether room keys may be uploaded, encrypted to `key`. `gives` is the
/// public key that Kyubi's own library derives from the private one here.
pub open spec fn spec_back_up(
    own: Option<Key>,
    key: Key,
    gives: Key,
    source: BackupSource,
    checked: Seq<Checked>,
) -> bool {
    gives == key && (source == BackupSource::Recovered || (own is Some && spec_said(
        checked,
        own->0,
        SaysModel::Backup { key },
    )))
}

/// The room key that a message was decrypted with, and the name on the
/// message.
#[derive(Clone, Copy)]
pub struct Heard<'a> {
    /// Who the homeserver says sent the message: the user ID.
    pub from: &'a str,
    /// The Ed25519 key of the device that the room key came from.
    pub signing: Key,
    /// Its Curve25519 key.
    pub agreement: Key,
    /// Whether the room key came from that device itself, and not from a
    /// backup, a file, a bundle or another device.
    pub first_hand: bool,
}

/// What may be said of who sent a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    /// It is from a device of the person it names, and the account verified
    /// them.
    Verified,
    /// It is from a device that the identity of the person it names signed.
    Signed,
    /// Nothing ties it to the person it names.
    Unknown,
}

/// GV-10. Whether the user with this master key owns a device with these keys,
/// whatever its ID.
pub open spec fn spec_owns_some(checked: Seq<Checked>, master: Key, heard: Heard) -> bool {
    exists|device: Seq<char>| #[trigger]
        spec_owns(checked, master, heard.from@, device, heard.signing, heard.agreement)
}

/// GV-10 and GV-11. What may be said of who sent a message. `master` is the
/// one key of the master key of the person it names, where that is somebody
/// else.
pub open spec fn spec_sender(
    me: Seq<char>,
    own: Option<Key>,
    master: Option<Key>,
    heard: Heard,
    checked: Seq<Checked>,
) -> Sender {
    let theirs = if heard.from@ == me {
        own
    } else {
        master
    };
    if !heard.first_hand || theirs is None || !spec_owns_some(checked, theirs->0, heard) {
        Sender::Unknown
    } else if heard.from@ == me || (own is Some && spec_verified(
        checked,
        own->0,
        me,
        heard.from@,
        theirs->0,
    )) {
        Sender::Verified
    } else {
        Sender::Signed
    }
}

/// Decides whether the account has verified a person under the master key they
/// have now. A yes is what Kyubi's own record of verified people is written
/// from.
///
/// - GV-2: exactly when the account's own master key signed its user-signing
///   key, and that one this master key for this person.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn person_verified(
    me: &str,
    own: &Option<OwnMaster>,
    person: &str,
    master: Option<Key>,
    checked: &[Checked],
) -> (yes: bool)
    ensures
        yes <==> spec_key_for(*own, me@) is Some && master is Some && spec_verified(
            checked@,
            spec_key_for(*own, me@)->0,
            me@,
            person@,
            master->0,
        ),
        // GV-2, in the list of signatures.
        yes ==> own is Some && own->0.user() == me@ && exists|i: int, j: int|
            0 <= i < checked@.len() && 0 <= j < checked@.len() && (#[trigger] checked@[i]).by
                == own->0.spec_key() && checked@[i].says@ == (SaysModel::UserSigning {
                user: me@,
                key: (#[trigger] checked@[j]).by,
            }) && checked@[j].says@ == (SaysModel::Master { user: person@, key: master->0 }),
{
    // The frozen spec's stub.
    let _ = (me, own, person, master, checked);
    false
}

/// Decides whether a message may be encrypted to a device, and why not.
///
/// - GV-3: what carries nothing may go to any device, and a kind without a
///   rule to none; else a blocked device is given nothing.
/// - GV-4: under `all-devices` the key of messages to come goes to every
///   device that is not blocked.
/// - GV-5: everything else needs the account's own master key, and goes to
///   devices of the account's own user exactly when the chain leads from it
///   to the device.
/// - GV-6: whole room keys and secrets go to nobody else.
/// - GV-7: somebody who was verified gets nothing under a master key the
///   account has not verified.
/// - GV-8: the others' devices need the chain from their owner's one master
///   key, and under `verified-devices` the owner has to be verified too.
///
/// Each refusal is the first that holds. The function has no precondition and
/// never panics.
pub fn give(
    me: &str,
    own: &Option<OwnMaster>,
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    owner: Owner,
    checked: &[Checked],
) -> (answer: Result<(), GiveRefusal>)
    ensures
        answer == spec_give(me@, spec_key_for(*own, me@), payload, send_to, to, owner, checked@),
        // GV-3.
        payload == Payload::Nothing ==> answer is Ok,
        answer == Err::<(), GiveRefusal>(GiveRefusal::NoRule) <==> payload == Payload::Unknown,
        answer == Err::<(), GiveRefusal>(GiveRefusal::Blocked) <==> to.blocked && payload
            != Payload::Nothing && payload != Payload::Unknown,
        // GV-5. Without an own master key, what is left is GV-3 and GV-4.
        spec_key_for(*own, me@) is None ==> (answer is Ok <==> payload == Payload::Nothing || (
        payload == Payload::RoomKey && send_to == SendTo::All && !to.blocked)),
        // GV-6.
        answer is Ok && (payload == Payload::WholeKey || payload == Payload::Secret) ==> to.user@
            == me@,
        answer == Err::<(), GiveRefusal>(GiveRefusal::NotOwn) ==> to.user@ != me@,
{
    // The frozen spec's stub.
    let _ = (me, own, payload, send_to, to, owner, checked);
    Err(GiveRefusal::NoRule)
}

/// Decides whether room keys may be uploaded to the key backup.
///
/// - GV-9: exactly when the private key here gives the public key they would
///   be encrypted to, and either the user's recovery key opened it or the
///   account's own master key signed that public key.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn back_up(
    me: &str,
    own: &Option<OwnMaster>,
    key: Key,
    gives: Key,
    source: BackupSource,
    checked: &[Checked],
) -> (yes: bool)
    ensures
        yes == spec_back_up(spec_key_for(*own, me@), key, gives, source, checked@),
        // GV-9.
        gives != key ==> !yes,
        gives == key && source == BackupSource::Recovered ==> yes,
        yes && source != BackupSource::Recovered ==> own is Some && own->0.user() == me@ && exists|
            i: int,
        |
            0 <= i < checked@.len() && (#[trigger] checked@[i]).by == own->0.spec_key()
                && checked@[i].says@ == (SaysModel::Backup { key }),
{
    // The frozen spec's stub.
    let _ = (me, own, key, gives, source, checked);
    false
}

/// Decides what may be said of who sent a message.
///
/// - GV-10: something is said exactly when the room key came from its device
///   itself, and the chain leads from the master key of the person the
///   message names to a device with these very keys. For the account's own
///   user that is the own master key, whatever `master` says.
/// - GV-11: *verified* then exactly when that person is the account's own user
///   or one it has verified.
///
/// The function has no precondition and never panics.
#[must_use]
pub fn sender(
    me: &str,
    own: &Option<OwnMaster>,
    master: Option<Key>,
    heard: Heard,
    checked: &[Checked],
) -> (said: Sender)
    ensures
        said == spec_sender(me@, spec_key_for(*own, me@), master, heard, checked@),
        // GV-10.
        said != Sender::Unknown ==> heard.first_hand && exists|i: int|
            0 <= i < checked@.len() && match (#[trigger] checked@[i]).says@ {
                SaysModel::Device { user, signing, agreement, .. } => user == heard.from@ && signing
                    == heard.signing && agreement == heard.agreement,
                _ => false,
            },
        // GV-11.
        spec_key_for(*own, me@) is None ==> said != Sender::Verified,
        heard.from@ == me@ ==> said != Sender::Signed,
{
    // The frozen spec's stub.
    let _ = (me, own, master, heard, checked);
    Sender::Unknown
}

/// GV-5 and GV-6. Secrets and whole room keys leave only for a device that
/// the own master key really leads to, whatever `send_to` says and whoever
/// else signed what. `signs` is who really signed what: all that is asked of
/// Ed25519 and of the shell is that each checked signature is one of these.
proof fn lemma_gv6_secrets_stay_with_the_own_devices(
    signs: spec_fn(Key, SaysModel) -> bool,
    me: Seq<char>,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    requires
        payload == Payload::Secret || payload == Payload::WholeKey,
        forall|i: int|
            0 <= i < checked.len() ==> signs((#[trigger] checked[i]).by, checked[i].says@),
        spec_give(me, own, payload, send_to, to, owner, checked) is Ok,
    ensures
        own is Some,
        to.user@ == me,
        !to.blocked,
        exists|k: Key| #[trigger]
            signs(own->0, SaysModel::SelfSigning { user: me, key: k }) && signs(
                k,
                SaysModel::Device {
                    user: me,
                    device: to.device@,
                    signing: to.signing,
                    agreement: to.agreement,
                },
            ),
{
    let k = choose|k: Key|
        {
            &&& #[trigger] spec_said(checked, own->0, SaysModel::SelfSigning { user: me, key: k })
            &&& spec_said(
                checked,
                k,
                SaysModel::Device {
                    user: me,
                    device: to.device@,
                    signing: to.signing,
                    agreement: to.agreement,
                },
            )
        };
    assert(signs(own->0, SaysModel::SelfSigning { user: me, key: k }));
}

/// GV-7. Somebody the user verified is given nothing under a master key that
/// the user has not verified too, but what `all-devices` lets everybody have.
proof fn lemma_gv7_a_changed_person_gets_nothing(
    me: Seq<char>,
    own: Key,
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    master: Key,
    checked: Seq<Checked>,
)
    requires
        to.user@ != me,
        !spec_verified(checked, own, me, to.user@, master),
        payload == Payload::RoomKey || payload == Payload::History,
        !(payload == Payload::RoomKey && send_to == SendTo::All),
    ensures
        spec_give(
            me,
            Some(own),
            payload,
            send_to,
            to,
            Owner { master: Some(master), once_verified: true },
            checked,
        ) is Err,
{
}

/// GV-8. What a yes to somebody else's device means, without naming a step:
/// under the default each such device is one its owner signed, and where the
/// owner was ever verified, they are now.
proof fn lemma_gv8_what_a_yes_means(
    me: Seq<char>,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    requires
        to.user@ != me,
        send_to != SendTo::All,
        payload != Payload::Nothing,
    ensures
        spec_give(me, own, payload, send_to, to, owner, checked) is Ok <==> {
            &&& payload == Payload::RoomKey || payload == Payload::History
            &&& !to.blocked
            &&& own is Some
            &&& owner.master is Some
            &&& spec_owns(checked, owner.master->0, to.user@, to.device@, to.signing, to.agreement)
            &&& owner.once_verified || send_to == SendTo::Verified ==> spec_verified(
                checked,
                own->0,
                me,
                to.user@,
                owner.master->0,
            )
        },
{
}

/// GV-10. A message counts as somebody's only under a room key from a device
/// that their identity signed. A homeserver that puts another name on a
/// message (RUSTSEC-2025-0041), or a device that passes its room key off as
/// another person's (RUSTSEC-2026-0159), has no such device.
proof fn lemma_gv10_no_name_without_a_signature(
    signs: spec_fn(Key, SaysModel) -> bool,
    me: Seq<char>,
    own: Option<Key>,
    master: Option<Key>,
    heard: Heard,
    checked: Seq<Checked>,
)
    requires
        forall|i: int|
            0 <= i < checked.len() ==> signs((#[trigger] checked[i]).by, checked[i].says@),
        forall|by: Key, device: Seq<char>|
            !(#[trigger] signs(
                by,
                SaysModel::Device {
                    user: heard.from@,
                    device,
                    signing: heard.signing,
                    agreement: heard.agreement,
                },
            )),
    ensures
        spec_sender(me, own, master, heard, checked) == Sender::Unknown,
{
    assert forall|by: Key, device: Seq<char>|
        !(#[trigger] spec_said(
            checked,
            by,
            SaysModel::Device {
                user: heard.from@,
                device,
                signing: heard.signing,
                agreement: heard.agreement,
            },
        )) by {
        let says = SaysModel::Device {
            user: heard.from@,
            device,
            signing: heard.signing,
            agreement: heard.agreement,
        };
        if spec_said(checked, by, says) {
            let i = choose|i: int|
                0 <= i < checked.len() && (#[trigger] checked[i]).by == by && checked[i].says@
                    == says;
            assert(signs(checked[i].by, checked[i].says@));
        }
    }
}

/// What the flaws of matrix-sdk-crypto 0.20.0 were for. The homeserver names a
/// master key of its own, signs a device with it and a backup. matrix-sdk,
/// misled, holds them as the account's. With the real master key on record the
/// device is given nothing, short of what `all-devices` lets everybody have,
/// and the backup nothing at all. `mine` is the account's key.
proof fn lemma_gv_a_planted_device_gets_nothing(
    mine: Key,
    planted: [Key; 4],
    payload: Payload,
    send_to: SendTo,
    to: Recipient,
    checked: Seq<Checked>,
)
    requires
        forall|i: int| 0 <= i < 4 ==> #[trigger] planted@[i] != mine,
        to.signing == planted@[2],
        to.agreement == planted@[3],
        checked.len() == 3,
        checked[0].by == planted@[0],
        checked[0].says@ == (SaysModel::SelfSigning { user: to.user@, key: planted@[1] }),
        checked[1].by == planted@[1],
        checked[1].says@ == (SaysModel::Device {
            user: to.user@,
            device: to.device@,
            signing: to.signing,
            agreement: to.agreement,
        }),
        checked[2].by == planted@[0],
        checked[2].says@ == (SaysModel::Backup { key: planted@[3] }),
        payload != Payload::Nothing,
        !(payload == Payload::RoomKey && send_to == SendTo::All),
    ensures
        spec_give(
            to.user@,
            Some(mine),
            payload,
            send_to,
            to,
            Owner { master: None, once_verified: false },
            checked,
        ) is Err,
        !spec_back_up(Some(mine), planted@[3], planted@[3], BackupSource::Other, checked),
{
}

/// GV by example, what has to go through: a secret to an own device, a room
/// key to the device of a person the account verified, and that person's
/// message; and the same message under the account's own name, or under a room
/// key that came by way of somebody else. `k` is the own master, self-signing
/// and user-signing key, the person's master and self-signing key, and the two
/// keys of each device.
proof fn lemma_gv_by_example(
    k: spec_fn(int) -> Key,
    me: Seq<char>,
    checked: Seq<Checked>,
    mine: Recipient,
    theirs: Recipient,
    heard: Heard,
    renamed: Heard,
    send_to: SendTo,
)
    requires
        forall|i: int, j: int| 0 <= i < j < 9 ==> #[trigger] k(i) != #[trigger] k(j),
        mine.user@ == me,
        theirs.user@ != me,
        !mine.blocked,
        !theirs.blocked,
        mine.signing == k(5),
        mine.agreement == k(6),
        theirs.signing == k(7),
        theirs.agreement == k(8),
        heard.from@ == theirs.user@,
        heard.signing == k(7),
        heard.agreement == k(8),
        heard.first_hand,
        renamed.from@ == me,
        renamed.signing == k(7),
        renamed.agreement == k(8),
        checked.len() == 6,
        checked[0].by == k(0) && checked[0].says@ == (SaysModel::SelfSigning {
            user: me,
            key: k(1),
        }),
        checked[1].by == k(0) && checked[1].says@ == (SaysModel::UserSigning {
            user: me,
            key: k(2),
        }),
        checked[2].by == k(1) && checked[2].says@ == (SaysModel::Device {
            user: me,
            device: mine.device@,
            signing: k(5),
            agreement: k(6),
        }),
        checked[3].by == k(2) && checked[3].says@ == (SaysModel::Master {
            user: theirs.user@,
            key: k(3),
        }),
        checked[4].by == k(3) && checked[4].says@ == (SaysModel::SelfSigning {
            user: theirs.user@,
            key: k(4),
        }),
        checked[5].by == k(4) && checked[5].says@ == (SaysModel::Device {
            user: theirs.user@,
            device: theirs.device@,
            signing: k(7),
            agreement: k(8),
        }),
    ensures
        ({
            let own = Some(k(0));
            let nobody = Owner { master: None, once_verified: false };
            let person = Owner { master: Some(k(3)), once_verified: true };
            &&& spec_give(me, own, Payload::Secret, send_to, mine, nobody, checked) is Ok
            &&& spec_give(me, own, Payload::RoomKey, send_to, theirs, person, checked) is Ok
            &&& spec_give(me, own, Payload::Secret, send_to, theirs, person, checked) == Err::<
                (),
                GiveRefusal,
            >(GiveRefusal::NotOwn)
            &&& spec_sender(me, own, Some(k(3)), heard, checked) == Sender::Verified
            &&& spec_sender(me, None, Some(k(3)), heard, checked) == Sender::Signed
            &&& spec_sender(me, own, Some(k(3)), renamed, checked) == Sender::Unknown
            &&& spec_sender(me, own, Some(k(3)), Heard { first_hand: false, ..heard }, checked)
                == Sender::Unknown
        }),
{
    assert(spec_said(checked, k(0), SaysModel::SelfSigning { user: me, key: k(1) })) by {
        assert(checked[0].by == k(0));
    }
    assert(spec_said(checked, k(0), SaysModel::UserSigning { user: me, key: k(2) })) by {
        assert(checked[1].by == k(0));
    }
    assert(spec_said(checked, k(1), checked[2].says@));
    assert(spec_said(checked, k(2), checked[3].says@));
    assert(spec_said(checked, k(3), SaysModel::SelfSigning { user: theirs.user@, key: k(4) })) by {
        assert(checked[4].by == k(3));
    }
    assert(spec_said(checked, k(4), checked[5].says@));
    assert(spec_owns(checked, k(0), me, mine.device@, k(5), k(6)));
    assert(spec_owns(checked, k(3), theirs.user@, theirs.device@, k(7), k(8)));
    assert(spec_verified(checked, k(0), me, theirs.user@, k(3)));
}

} // verus!
