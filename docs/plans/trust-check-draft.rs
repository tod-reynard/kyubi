// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! DRAFT. Not built, not proved, and part of no crate.
//!
//! The specification that goes with [trust-check.md](trust-check.md): what
//! Kyubi's own check on encryption trust would have to say (D1414 to D1416,
//! proposed; components 238 and 239, properties OM-1 to OM-7 and GV-1 to GV-10,
//! neither of them in docs/verification.md yet).
//!
//! It holds the rules as spec functions, the contracts of the five functions a
//! core module would have, as a trait without bodies, and lemmas about the
//! rules alone. Verus accepts the lemmas. That says that the rules tell the
//! four flaws fixed in matrix-sdk-crypto 0.20.1 from ordinary use. It says
//! nothing about Kyubi: no code meets these contracts, since there is none.
//!
//! To check it again, from the root of the repository:
//! `verus --crate-type=lib docs/plans/trust-check-draft.rs`.
//!
//! Stand-ins: a user, a device, a public key and the emoji of a comparison are
//! numbers here, so that the examples are short. The module would have the
//! user ID, the device ID and the 32 bytes of the key.
#![allow(dead_code)]

use vstd::prelude::*;

verus! {

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct User(pub u64);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Device(pub u64);

/// A public key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key(pub u64);

/// The emoji of one comparison, which come from its shared secret. Another
/// comparison has the same ones with a chance of 1 in 2^42.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Emoji(pub u64);

/// An entry of the `keys` of a cross-signing key. In `ed25519:ABC: "ABC"` the
/// name and the key are the same; nothing but a check makes them so.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NamedKey {
    pub name: Key,
    pub key: Key,
}

/// What one signature vouches for, read from the bytes that were signed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// A user's master key: this is their self-signing key.
    SelfSigning { user: User, key: Key },
    /// A user's master key: this is their user-signing key.
    UserSigning { user: User, key: Key },
    /// A user-signing key: this is that person's master key.
    Master { user: User, key: Key },
    /// A self-signing key: this device is the user's, with these keys.
    Device { user: User, device: Device, signing: Key, agreement: Key },
    /// Any key of the user: this is the key of their backup.
    Backup { user: User, key: Key },
}

/// A signature that Kyubi checked with its own library. The shell makes one
/// for each that holds, and none for one that does not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    pub by: Key,
    pub says: Says,
}

pub open spec fn said(checked: Seq<Checked>, by: Key, says: Says) -> bool {
    checked.contains(Checked { by, says })
}

// ---------------------------------------------------------------------------
// Component 238. Which master key is the account's own.
// ---------------------------------------------------------------------------
/// OM-1. The one key of a cross-signing key, if it has exactly one and that is
/// under its own name. All else Kyubi reads of the key goes by this one.
pub open spec fn only_key(keys: Seq<NamedKey>) -> Option<Key> {
    if keys.len() == 1 && keys[0].name == keys[0].key {
        Some(keys[0].key)
    } else {
        None
    }
}

/// A QR code that one of the account's own devices showed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// Mode 0x01, by a device that trusts the master key: that key, and the
    /// key it has for the device that scans.
    Trusts { master: Key, scanner: Key },
    /// Mode 0x02, by a device that does not trust it yet: its own key, and the
    /// master key the homeserver named to it.
    Asks { device: Key, master: Key },
}

/// Why the account may hold a master key for its own.
pub enum Evidence {
    /// This device holds the private master key. `gives` is the public key
    /// that Kyubi's own library derives from it. Covers an identity made here,
    /// one recovered, and one whose private keys another device sent.
    Private { gives: Key },
    /// The user compared emoji with another of their own devices.
    Compared {
        /// Whose device it was.
        with: User,
        /// What the user saw and said yes to.
        shown: Emoji,
        /// What the comparison has that is being confirmed.
        confirmed: Emoji,
        /// The keys whose MACs held, each under the name it had in the message.
        covered: Vec<NamedKey>,
    },
    /// This device scanned a code. `this` is its own signing key.
    Scanned { code: Code, this: Key },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OwnRefusal {
    /// The identity is somebody else's.
    OtherUser,
    /// It has no key, several, or one under another's name.
    NotOneKey,
    /// Nothing was shown for it.
    NoEvidence,
    /// The evidence is for another key.
    OtherKey,
    /// The user said yes to another comparison than the one confirmed.
    OtherComparison,
    /// The comparison was with somebody else's device.
    OtherPerson,
    /// The code comes from a device that vouches for nothing, or was made for
    /// another device than this one.
    CodeProvesNothing,
}

/// OM-2 to OM-6. The own master key, or why it is not.
pub open spec fn spec_own_master(
    me: User,
    of: User,
    keys: Seq<NamedKey>,
    evidence: Option<Evidence>,
) -> Result<Key, OwnRefusal> {
    if of != me {
        Err(OwnRefusal::OtherUser)
    } else if only_key(keys) is None {
        Err(OwnRefusal::NotOneKey)
    } else {
        let key = only_key(keys)->0;
        match evidence {
            None => Err(OwnRefusal::NoEvidence),
            Some(Evidence::Private { gives }) => if gives == key {
                Ok(key)
            } else {
                Err(OwnRefusal::OtherKey)
            },
            Some(Evidence::Compared { with, shown, confirmed, covered }) => if with != me {
                Err(OwnRefusal::OtherPerson)
            } else if shown != confirmed {
                Err(OwnRefusal::OtherComparison)
            } else if covered@.contains(NamedKey { name: key, key }) {
                Ok(key)
            } else {
                Err(OwnRefusal::OtherKey)
            },
            Some(Evidence::Scanned { code, this }) => match code {
                Code::Trusts { master, scanner } => if scanner != this {
                    Err(OwnRefusal::CodeProvesNothing)
                } else if master == key {
                    Ok(key)
                } else {
                    Err(OwnRefusal::OtherKey)
                },
                Code::Asks { .. } => Err(OwnRefusal::CodeProvesNothing),
            },
        }
    }
}

/// The account's own master key. Only `own_master` would make one; its fields
/// are private, so that nothing else can.
pub struct OwnMaster {
    user: User,
    key: Key,
}

impl OwnMaster {
    pub closed spec fn user(self) -> User {
        self.user
    }

    pub closed spec fn key(self) -> Key {
        self.key
    }
}

/// OM-7. What comes of two answers about one thing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Both say yes.
    Trusted,
    /// The SDK says no. Kyubi's own yes adds nothing.
    NotTrusted,
    /// The SDK says yes and Kyubi no: nothing is trusted, and it is told.
    Disagree,
}

pub open spec fn spec_verdict(sdk: bool, ours: bool) -> Verdict {
    if !sdk {
        Verdict::NotTrusted
    } else if ours {
        Verdict::Trusted
    } else {
        Verdict::Disagree
    }
}

// ---------------------------------------------------------------------------
// Component 239. What may be given to a device and to the backup, and who sent
// a message.
// ---------------------------------------------------------------------------
/// What an encrypted message to one device carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Payload {
    /// The key of messages to come (`m.room_key`), or a forwarded one from the
    /// message on at which the device was given it before.
    RoomKey,
    /// The keys of a room's past (`m.room_key_bundle`).
    History,
    /// A forwarded room key from its first known message on.
    WholeKey,
    /// `m.secret.send`: private cross-signing keys, the backup's key.
    Secret,
    /// `m.dummy`, which carries nothing.
    Nothing,
    /// Any other type.
    Unknown,
}

/// `security.encryption.send_to`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SendTo {
    All,
    CrossSigned,
    Verified,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Recipient {
    pub user: User,
    pub device: Device,
    /// The keys the message would be encrypted to, as the SDK is about to use
    /// them.
    pub signing: Key,
    pub agreement: Key,
    /// The user blocked it (D444).
    pub blocked: bool,
}

/// What the account knows of a device's owner who is somebody else.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    /// Their one master key (`only_key`), none when it has another shape.
    pub master: Option<Key>,
    /// Kyubi's own record: the user verified them, and neither took that back
    /// nor let it go (D870, D873).
    pub once_verified: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GiveRefusal {
    Blocked,
    /// This account has no own master key it can vouch for.
    NoOwnMaster,
    /// The owner was verified and is no longer.
    OwnerChanged,
    /// No chain of signatures leads to the device.
    NotSigned,
    /// The owner was never verified, and `send_to` asks for that.
    NotVerified,
    /// A message type nobody gave a rule to.
    NoRule,
}

/// GV-1. The user with this master key owns this device, with these very keys:
/// two signatures, one below the other.
pub open spec fn owns(checked: Seq<Checked>, master: Key, device: Recipient) -> bool {
    exists|own: Key|
        {
            &&& #[trigger] said(checked, master, Says::SelfSigning { user: device.user, key: own })
            &&& said(
                checked,
                own,
                Says::Device {
                    user: device.user,
                    device: device.device,
                    signing: device.signing,
                    agreement: device.agreement,
                },
            )
        }
}

/// GV-2. The account verified the person with this master key.
pub open spec fn verified(
    checked: Seq<Checked>,
    me: User,
    own: Key,
    person: User,
    master: Key,
) -> bool {
    exists|signing: Key|
        {
            &&& #[trigger] said(checked, own, Says::UserSigning { user: me, key: signing })
            &&& said(checked, signing, Says::Master { user: person, key: master })
        }
}

/// GV-3 to GV-8. Whether the message may be encrypted to the device.
pub open spec fn spec_give(
    me: User,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    device: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
) -> Result<(), GiveRefusal> {
    if payload == Payload::Nothing {
        Ok(())
    } else if payload == Payload::Unknown {
        Err(GiveRefusal::NoRule)
    } else if device.blocked {
        Err(GiveRefusal::Blocked)
    } else if payload == Payload::RoomKey && send_to == SendTo::All {
        Ok(())
    } else if own is None {
        Err(GiveRefusal::NoOwnMaster)
    } else if device.user == me {
        if owns(checked, own->0, device) {
            Ok(())
        } else {
            Err(GiveRefusal::NotSigned)
        }
    } else if payload == Payload::WholeKey || payload == Payload::Secret {
        // Never to anybody else.
        Err(GiveRefusal::NotSigned)
    } else if owner.master is None {
        Err(GiveRefusal::NotSigned)
    } else if owner.once_verified && !verified(checked, me, own->0, device.user, owner.master->0) {
        Err(GiveRefusal::OwnerChanged)
    } else if !owns(checked, owner.master->0, device) {
        Err(GiveRefusal::NotSigned)
    } else if send_to == SendTo::Verified && !verified(
        checked,
        me,
        own->0,
        device.user,
        owner.master->0,
    ) {
        Err(GiveRefusal::NotVerified)
    } else {
        Ok(())
    }
}

/// Where the private key of a backup came from. `gives` is the public key that
/// Kyubi's own library derives from it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BackupKey {
    /// Made on this device.
    Made { gives: Key },
    /// Opened with the recovery key the user typed.
    Recovered { gives: Key },
    /// Sent by another device.
    Sent { gives: Key },
}

pub open spec fn gives(from: BackupKey) -> Key {
    match from {
        BackupKey::Made { gives } => gives,
        BackupKey::Recovered { gives } => gives,
        BackupKey::Sent { gives } => gives,
    }
}

/// GV-9. Whether room keys may be uploaded, encrypted to `key`.
pub open spec fn spec_back_up(
    me: User,
    own: Option<Key>,
    key: Key,
    from: BackupKey,
    checked: Seq<Checked>,
) -> bool {
    &&& gives(from) == key
    &&& from is Sent ==> own is Some && said(checked, own->0, Says::Backup { user: me, key })
}

/// The room key a message was decrypted with, as the store has it, and who the
/// homeserver says sent the message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    pub sender: User,
    /// The device keys that the room key came with.
    pub signing: Key,
    pub agreement: Key,
    /// It came from that device itself: not from a backup, a file, a bundle or
    /// another device.
    pub first_hand: bool,
}

/// What may be said of who sent a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// A device of the sender, and the account verified them.
    Verified,
    /// A device that the sender's identity signed.
    Signed,
    /// Nothing leads from the sender to the room key.
    Unknown,
}

/// The sender's own device with these keys, whatever its ID.
pub open spec fn sent_by(checked: Seq<Checked>, master: Key, heard: Heard) -> bool {
    exists|device: Device| #[trigger]
        owns(
            checked,
            master,
            Recipient {
                user: heard.sender,
                device,
                signing: heard.signing,
                agreement: heard.agreement,
                blocked: false,
            },
        )
}

/// GV-10. What may be said of who sent a message. `master` is the sender's one
/// master key, which for the account's own user is the own master key.
pub open spec fn spec_from(
    me: User,
    own: Option<Key>,
    master: Option<Key>,
    heard: Heard,
    checked: Seq<Checked>,
) -> From {
    let theirs = if heard.sender == me {
        own
    } else {
        master
    };
    if !heard.first_hand || theirs is None || !sent_by(checked, theirs->0, heard) {
        From::Unknown
    } else if heard.sender == me || (own is Some && verified(
        checked,
        me,
        own->0,
        heard.sender,
        theirs->0,
    )) {
        From::Verified
    } else {
        From::Signed
    }
}

/// A permit for one message of one kind to one device with these keys.
pub struct GivePermit {
    payload: Payload,
    device: Recipient,
}

impl GivePermit {
    pub closed spec fn payload(self) -> Payload {
        self.payload
    }

    pub closed spec fn device(self) -> Recipient {
        self.device
    }
}

// ---------------------------------------------------------------------------
// The contracts. A trait, so that Verus reads them and no body is claimed.
// ---------------------------------------------------------------------------
pub trait TrustCheck {
    /// Decides whether a master key is the account's own.
    fn own_master(me: User, of: User, keys: &Vec<NamedKey>, evidence: &Option<Evidence>) -> (r:
        Result<OwnMaster, OwnRefusal>)
        ensures
            r is Ok <==> spec_own_master(me, of, keys@, *evidence) is Ok,
            r is Err ==> r->Err_0 == spec_own_master(me, of, keys@, *evidence)->Err_0,
            r is Ok ==> r->Ok_0.user() == me && keys@ =~= seq![
                NamedKey { name: r->Ok_0.key(), key: r->Ok_0.key() },
            ],
    ;

    /// Puts the two answers together.
    fn verdict(sdk: bool, ours: bool) -> (r: Verdict)
        ensures
            r == spec_verdict(sdk, ours),
            r == Verdict::Trusted <==> sdk && ours,
            r == Verdict::Disagree <==> sdk && !ours,
    ;

    /// Decides whether a message may be encrypted to a device.
    fn give(
        me: User,
        own: &Option<OwnMaster>,
        payload: Payload,
        send_to: SendTo,
        device: Recipient,
        owner: Owner,
        checked: &Vec<Checked>,
    ) -> (r: Result<GivePermit, GiveRefusal>)
        ensures
            ({
                let key = if own is Some && own->0.user() == me {
                    Some(own->0.key())
                } else {
                    None
                };
                let rule = spec_give(me, key, payload, send_to, device, owner, checked@);
                &&& r is Ok <==> rule is Ok
                &&& r is Err ==> r->Err_0 == rule->Err_0
            }),
            r is Ok ==> r->Ok_0.payload() == payload && r->Ok_0.device() == device,
    ;

    /// Decides what may be said of who sent a message.
    fn from(
        me: User,
        own: &Option<OwnMaster>,
        master: Option<Key>,
        heard: Heard,
        checked: &Vec<Checked>,
    ) -> (r: From)
        ensures
            r == spec_from(
                me,
                if own is Some && own->0.user() == me {
                    Some(own->0.key())
                } else {
                    None
                },
                master,
                heard,
                checked@,
            ),
    ;

    /// Decides whether room keys may be uploaded to a backup.
    fn back_up(
        me: User,
        own: &Option<OwnMaster>,
        key: Key,
        from: BackupKey,
        checked: &Vec<Checked>,
    ) -> (r: bool)
        ensures
            r == spec_back_up(
                me,
                if own is Some && own->0.user() == me {
                    Some(own->0.key())
                } else {
                    None
                },
                key,
                from,
                checked@,
            ),
    ;
}

// ---------------------------------------------------------------------------
// The rules a second time, in the facts.
// ---------------------------------------------------------------------------
/// OM-2. No master key is the account's own without evidence for that very
/// key.
proof fn lemma_no_own_master_without_evidence(
    me: User,
    of: User,
    keys: Seq<NamedKey>,
    evidence: Option<Evidence>,
)
    requires
        spec_own_master(me, of, keys, evidence) is Ok,
    ensures
        ({
            let key = spec_own_master(me, of, keys, evidence)->Ok_0;
            &&& of == me
            &&& keys =~= seq![NamedKey { name: key, key }]
            &&& match evidence {
                None => false,
                Some(Evidence::Private { gives }) => gives == key,
                Some(Evidence::Compared { with, shown, confirmed, covered }) => with == me && shown
                    == confirmed && covered@.contains(NamedKey { name: key, key }),
                Some(Evidence::Scanned { code, this }) => code == Code::Trusts {
                    master: key,
                    scanner: this,
                },
            }
        }),
{
}

/// GV-4 and GV-5. Secrets and whole room keys leave only for a device that the
/// own master key leads to, whatever `send_to` says and whoever else signed
/// what. `signs` is who really signed what: the only thing asked of Ed25519 is
/// that a checked signature is one of these.
proof fn lemma_secrets_stay_with_the_own_devices(
    signs: spec_fn(Key, Says) -> bool,
    me: User,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    device: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    requires
        payload == Payload::Secret || payload == Payload::WholeKey,
        forall|c: Checked| #[trigger] checked.contains(c) ==> signs(c.by, c.says),
        spec_give(me, own, payload, send_to, device, owner, checked) is Ok,
    ensures
        own is Some,
        device.user == me,
        !device.blocked,
        exists|k: Key| #[trigger]
            signs(own->0, Says::SelfSigning { user: me, key: k }) && signs(
                k,
                Says::Device {
                    user: me,
                    device: device.device,
                    signing: device.signing,
                    agreement: device.agreement,
                },
            ),
{
    let k = choose|k: Key|
        {
            &&& #[trigger] said(checked, own->0, Says::SelfSigning { user: device.user, key: k })
            &&& said(
                checked,
                k,
                Says::Device {
                    user: device.user,
                    device: device.device,
                    signing: device.signing,
                    agreement: device.agreement,
                },
            )
        };
    assert(signs(own->0, Says::SelfSigning { user: me, key: k }));
}

/// GV-3. A blocked device is given nothing that carries anything.
proof fn lemma_a_block_holds(
    me: User,
    own: Option<Key>,
    payload: Payload,
    send_to: SendTo,
    device: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    requires
        device.blocked,
        payload != Payload::Nothing,
    ensures
        spec_give(me, own, payload, send_to, device, owner, checked) is Err,
{
}

/// GV-7. Somebody the user verified is given nothing under a master key that
/// the user has not verified too, unless the user said `all-devices`. The SDK
/// keeps to that by a mark in its own store; this goes by Kyubi's record.
proof fn lemma_a_changed_person_gets_nothing(
    me: User,
    own: Key,
    payload: Payload,
    send_to: SendTo,
    device: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    requires
        device.user != me,
        owner.once_verified,
        owner.master is Some,
        !verified(checked, me, own, device.user, owner.master->0),
        payload != Payload::Nothing,
        !(payload == Payload::RoomKey && send_to == SendTo::All),
    ensures
        spec_give(me, Some(own), payload, send_to, device, owner, checked) is Err,
{
}

/// GV-10. A message counts as its sender's only under a room key from a device
/// that the sender's own master key leads to. A homeserver that puts another
/// name on a message, or a device that passes its key off as another person's,
/// has no such device unless that person signed it.
proof fn lemma_no_name_without_a_signature(
    signs: spec_fn(Key, Says) -> bool,
    me: User,
    own: Option<Key>,
    master: Key,
    heard: Heard,
    checked: Seq<Checked>,
)
    requires
        heard.sender != me,
        forall|c: Checked| #[trigger] checked.contains(c) ==> signs(c.by, c.says),
        forall|own: Key, device: Device|
            !(#[trigger] signs(
                own,
                Says::Device {
                    user: heard.sender,
                    device,
                    signing: heard.signing,
                    agreement: heard.agreement,
                },
            )),
    ensures
        spec_from(me, own, Some(master), heard, checked) == From::Unknown,
{
    if sent_by(checked, master, heard) {
        let device = choose|device: Device| #[trigger]
            owns(
                checked,
                master,
                Recipient {
                    user: heard.sender,
                    device,
                    signing: heard.signing,
                    agreement: heard.agreement,
                    blocked: false,
                },
            );
        let k = choose|k: Key|
            {
                &&& #[trigger] said(
                    checked,
                    master,
                    Says::SelfSigning { user: heard.sender, key: k },
                )
                &&& said(
                    checked,
                    k,
                    Says::Device {
                        user: heard.sender,
                        device,
                        signing: heard.signing,
                        agreement: heard.agreement,
                    },
                )
            };
        assert(signs(
            k,
            Says::Device {
                user: heard.sender,
                device,
                signing: heard.signing,
                agreement: heard.agreement,
            },
        ));
    }
}

/// GV-6. Without an own master key only what `all-devices` allows goes out.
/// Under the default nothing does, which is what a wrong refusal would cost.
proof fn lemma_without_an_own_master_nothing_goes(
    me: User,
    payload: Payload,
    send_to: SendTo,
    device: Recipient,
    owner: Owner,
    checked: Seq<Checked>,
)
    ensures
        spec_give(me, None, payload, send_to, device, owner, checked) is Ok <==> payload
            == Payload::Nothing || (payload == Payload::RoomKey && send_to == SendTo::All
            && !device.blocked),
{
}

// ---------------------------------------------------------------------------
// Ordinary use, which the rules must allow.
// ---------------------------------------------------------------------------
proof fn lemma_ordinary_use()
    ensures
// Recovery with the key of the identity that the homeserver names.

        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: Key(10), key: Key(10) }],
            Some(Evidence::Private { gives: Key(10) }),
        ) == Ok::<Key, OwnRefusal>(Key(10)),
        // A code shown by a device that trusts the identity, made for this one.
        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: Key(10), key: Key(10) }],
            Some(
                Evidence::Scanned {
                    code: Code::Trusts { master: Key(10), scanner: Key(5) },
                    this: Key(5),
                },
            ),
        ) == Ok::<Key, OwnRefusal>(Key(10)),
{
}

/// Emoji compared with an own device.
proof fn lemma_ordinary_comparison(covered: Vec<NamedKey>)
    requires
        covered@ == seq![
            NamedKey { name: Key(5), key: Key(5) },
            NamedKey { name: Key(10), key: Key(10) },
        ],
    ensures
        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: Key(10), key: Key(10) }],
            Some(
                Evidence::Compared { with: User(1), shown: Emoji(7), confirmed: Emoji(7), covered },
            ),
        ) == Ok::<Key, OwnRefusal>(Key(10)),
{
    assert(covered@[1] == NamedKey { name: Key(10), key: Key(10) });
}

/// The signatures of an account (user 1, master 10, self-signing 11,
/// user-signing 12) with a device 5, and of a person it verified (user 2,
/// master 20, self-signing 21) with a device 6.
pub open spec fn two_people() -> Seq<Checked> {
    seq![
        Checked { by: Key(10), says: Says::SelfSigning { user: User(1), key: Key(11) } },
        Checked { by: Key(10), says: Says::UserSigning { user: User(1), key: Key(12) } },
        Checked {
            by: Key(11),
            says: Says::Device {
                user: User(1),
                device: Device(5),
                signing: Key(50),
                agreement: Key(51),
            },
        },
        Checked { by: Key(12), says: Says::Master { user: User(2), key: Key(20) } },
        Checked { by: Key(20), says: Says::SelfSigning { user: User(2), key: Key(21) } },
        Checked {
            by: Key(21),
            says: Says::Device {
                user: User(2),
                device: Device(6),
                signing: Key(60),
                agreement: Key(61),
            },
        },
    ]
}

pub open spec fn own_device() -> Recipient {
    Recipient {
        user: User(1),
        device: Device(5),
        signing: Key(50),
        agreement: Key(51),
        blocked: false,
    }
}

pub open spec fn their_device() -> Recipient {
    Recipient {
        user: User(2),
        device: Device(6),
        signing: Key(60),
        agreement: Key(61),
        blocked: false,
    }
}

proof fn lemma_ordinary_sending(send_to: SendTo)
    ensures
        spec_give(
            User(1),
            Some(Key(10)),
            Payload::Secret,
            send_to,
            own_device(),
            Owner { master: None, once_verified: false },
            two_people(),
        ) is Ok,
        spec_give(
            User(1),
            Some(Key(10)),
            Payload::RoomKey,
            send_to,
            their_device(),
            Owner { master: Some(Key(20)), once_verified: true },
            two_people(),
        ) is Ok,
{
    let c = two_people();
    assert(c[0].by == Key(10));
    assert(said(c, Key(10), Says::SelfSigning { user: User(1), key: Key(11) }));
    assert(c[1].by == Key(10));
    assert(said(c, Key(10), Says::UserSigning { user: User(1), key: Key(12) }));
    assert(c[2].by == Key(11));
    assert(c[3].by == Key(12));
    assert(c[4].by == Key(20));
    assert(said(c, Key(20), Says::SelfSigning { user: User(2), key: Key(21) }));
    assert(c[5].by == Key(21));
}

/// The verified person's message is theirs, and the same message under the
/// account's own name is nobody's (RUSTSEC-2025-0041).
proof fn lemma_ordinary_reading()
    ensures
        spec_from(
            User(1),
            Some(Key(10)),
            Some(Key(20)),
            Heard { sender: User(2), signing: Key(60), agreement: Key(61), first_hand: true },
            two_people(),
        ) == From::Verified,
        spec_from(
            User(1),
            Some(Key(10)),
            None,
            Heard { sender: User(1), signing: Key(60), agreement: Key(61), first_hand: true },
            two_people(),
        ) == From::Unknown,
        // Nor is it vouched for when the room key came by way of somebody else.
        spec_from(
            User(1),
            Some(Key(10)),
            Some(Key(20)),
            Heard { sender: User(2), signing: Key(60), agreement: Key(61), first_hand: false },
            two_people(),
        ) == From::Unknown,
{
    let c = two_people();
    lemma_ordinary_sending(SendTo::Verified);
    assert(c[1].by == Key(10));
    assert(said(c, Key(10), Says::UserSigning { user: User(1), key: Key(12) }));
    assert(c[3].by == Key(12));
    assert(c[4].by == Key(20));
    assert(said(c, Key(20), Says::SelfSigning { user: User(2), key: Key(21) }));
    assert(c[5].by == Key(21));
    assert(owns(c, Key(20), their_device()));
}

// ---------------------------------------------------------------------------
// The four flaws fixed in matrix-sdk-crypto 0.20.1 (2026-12-17). Each `old_`
// function is how 0.20.0 decided, as read in its source. Each lemma says that
// 0.20.0 trusted something the rules refuse, and that the fix is no stricter
// than the rules.
// ---------------------------------------------------------------------------
/// Flaw 1, GHSA-f7mj-mq4w-h54w: `Store::import_cross_signing_keys` marked the
/// identity as verified unless an imported key differed from it, and a key
/// that was not in secret storage never differed.
pub open spec fn old_recovery(opened: Option<Key>, named: Key) -> bool {
    !(opened is Some && opened->0 != named)
}

pub open spec fn fixed_recovery(opened: Option<Key>, named: Key) -> bool {
    opened == Some(named)
}

pub open spec fn recovered(opened: Option<Key>) -> Option<Evidence> {
    match opened {
        None => None,
        Some(gives) => Some(Evidence::Private { gives }),
    }
}

proof fn lemma_flaw_1_recovery_without_a_key(opened: Option<Key>, named: Key)
    ensures
        old_recovery(None, named),
        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: named, key: named }],
            recovered(None),
        ) == Err::<Key, OwnRefusal>(OwnRefusal::NoEvidence),
        fixed_recovery(opened, named) <==> spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: named, key: named }],
            recovered(opened),
        ) is Ok,
{
}

/// Flaw 2, GHSA-45gv-27rj-p9hg: a second `start` put another comparison in the
/// place of the one on the screen. The user's yes then went to the one that
/// was there, whatever they had seen.
pub open spec fn old_confirm(shown: Emoji, there: Emoji) -> bool {
    true
}

proof fn lemma_flaw_2_another_comparison(
    shown: Emoji,
    there: Emoji,
    named: Key,
    covered: Vec<NamedKey>,
)
    requires
        shown != there,
    ensures
        old_confirm(shown, there),
        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: named, key: named }],
            Some(Evidence::Compared { with: User(1), shown, confirmed: there, covered }),
        ) == Err::<Key, OwnRefusal>(OwnRefusal::OtherComparison),
{
}

/// Flaw 3, GHSA-847h-2gmw-xp5h: scanning the code of a device that does not
/// trust the identity either marked it as verified, since both had been told
/// the same master key by the homeserver.
pub open spec fn old_scan(code: Code, this: Key, named: Key) -> bool {
    match code {
        Code::Trusts { master, scanner } => master == named && scanner == this,
        Code::Asks { master, .. } => master == named,
    }
}

proof fn lemma_flaw_3_two_devices_told_the_same(device: Key, this: Key, named: Key)
    ensures
        old_scan(Code::Asks { device, master: named }, this, named),
        spec_own_master(
            User(1),
            User(1),
            seq![NamedKey { name: named, key: named }],
            Some(Evidence::Scanned { code: Code::Asks { device, master: named }, this }),
        ) == Err::<Key, OwnRefusal>(OwnRefusal::CodeProvesNothing),
{
}

/// Flaw 4, GHSA-88h7-52fr-r3r8: the MAC was checked for the key under the name
/// in the message, and the first key of the map was the one trusted after.
pub open spec fn old_mac(keys: Seq<NamedKey>, covered: Seq<NamedKey>) -> Option<Key> {
    if exists|i: int| 0 <= i < keys.len() && covered.contains(#[trigger] keys[i]) {
        Some(keys[0].key)
    } else {
        None
    }
}

proof fn lemma_flaw_4_a_second_key(honest: Key, theirs: Key, covered: Vec<NamedKey>)
    requires
        honest != theirs,
        covered@ == seq![NamedKey { name: honest, key: honest }],
    ensures
        ({
            let keys = seq![
                NamedKey { name: theirs, key: theirs },
                NamedKey { name: honest, key: honest },
            ];
            let yes = Some(
                Evidence::Compared { with: User(1), shown: Emoji(7), confirmed: Emoji(7), covered },
            );
            &&& old_mac(keys, covered@) == Some(theirs)
            &&& spec_own_master(User(1), User(1), keys, yes) == Err::<Key, OwnRefusal>(
                OwnRefusal::NotOneKey,
            )
            // Were the shape let through, the MAC would still be for another
            // key than the one that is used.
            &&& spec_own_master(User(1), User(1), seq![NamedKey { name: theirs, key: theirs }], yes)
                == Err::<Key, OwnRefusal>(OwnRefusal::OtherKey)
        }),
{
    let keys = seq![NamedKey { name: theirs, key: theirs }, NamedKey { name: honest, key: honest }];
    assert(covered@[0] == keys[1]);
    assert(covered@.contains(keys[1]));
}

/// What the flaws were for. The homeserver names its own master key (90) and
/// signs a device of its own (9) with it. The SDK, misled, holds that device
/// as verified. With the real master key on record it gets no secret, no whole
/// room key, no history and, short of `all-devices`, no room key, and its
/// backup gets no upload.
proof fn lemma_a_planted_device_gets_nothing(payload: Payload, send_to: SendTo)
    requires
        payload != Payload::Nothing,
        !(payload == Payload::RoomKey && send_to == SendTo::All),
    ensures
        ({
            let planted = seq![
                Checked { by: Key(90), says: Says::SelfSigning { user: User(1), key: Key(91) } },
                Checked {
                    by: Key(91),
                    says: Says::Device {
                        user: User(1),
                        device: Device(9),
                        signing: Key(92),
                        agreement: Key(93),
                    },
                },
                Checked { by: Key(90), says: Says::Backup { user: User(1), key: Key(94) } },
            ];
            let device = Recipient {
                user: User(1),
                device: Device(9),
                signing: Key(92),
                agreement: Key(93),
                blocked: false,
            };
            let owner = Owner { master: None, once_verified: false };
            let own = Some(Key(10));
            &&& spec_give(User(1), own, payload, send_to, device, owner, planted) is Err
            &&& !spec_back_up(User(1), own, Key(94), BackupKey::Sent { gives: Key(94) }, planted)
        }),
{
}

} // verus!
