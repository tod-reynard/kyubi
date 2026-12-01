// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The credential-to-slot map: which SOCKS username and password belong to
//! which slot, and which host a per-destination slot is pinned to.
//!
//! Component 7 of [verification.md](../../../docs/verification.md#7-kyubi-socks):
//! SX-4 (construction), and the map's part of SX-3 (authorisation). Two
//! properties are proposed here and not yet in verification.md: SX-9, the
//! destination pin of
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#the-socks5-subset),
//! and SX-10, which extends SX-4 to [`CredentialMap::insert`] and
//! [`CredentialMap::remove`].
//!
//! A slot is one isolated client of the helper. The map holds the secrets the
//! helper was given; nothing here prints or returns them.
#![expect(
    clippy::semicolon_if_nothing_returned,
    reason = "a `proof` block that ends a unit function or branch is an expression to clippy, and verusfmt puts the semicolon clippy asks for on a line of its own"
)]

#[cfg(verus_only)]
use crate::host::spec_valid_host;
use crate::host::{Host, HostModel, copy_bytes, copy_host, same_bytes, same_host};
use vstd::prelude::*;

verus! {

/// The map as the specification sees it: the slot of each registered
/// username and password.
pub type Registered = Map<(Seq<u8>, Seq<u8>), Slot>;

/// The pins as the specification sees them: the pinned host of each
/// per-destination slot that has one, by slot ID.
pub type Pins = Map<u64, HostModel>;

/// One registered credential as the specification sees it.
pub ghost struct EntryModel {
    /// The username.
    pub username: Seq<u8>,
    /// The password.
    pub password: Seq<u8>,
    /// The slot the two open.
    pub slot: Slot,
    /// The host the slot is pinned to, if it is.
    pub pin: Option<HostModel>,
}

/// SX-4. A username or a password is 1 to 255 bytes long (RFC 1929).
pub closed spec fn spec_length_ok(len: nat) -> bool {
    1 <= len <= 255
}

/// The username and password of a credential, as the key the map holds it
/// under.
pub closed spec fn spec_key(credential: Credential) -> (Seq<u8>, Seq<u8>) {
    (credential.username@, credential.password@)
}

/// SX-4. Whether a list of credentials may become a map: every username and
/// password is 1 to 255 bytes, usernames are pairwise distinct, and slot IDs
/// are pairwise distinct. [`lemma_sx4_well_formed_means`] writes it out.
pub closed spec fn spec_well_formed(list: Seq<Credential>) -> bool {
    wf(fresh(list))
}

/// SX-4. What a refusal says about the list: the named condition fails
/// somewhere in it.
pub closed spec fn spec_breaks(list: Seq<Credential>, reason: MapError) -> bool {
    match reason {
        MapError::UsernameLength => exists|i: int|
            0 <= i < list.len() && !spec_length_ok((#[trigger] list[i]).username@.len()),
        MapError::PasswordLength => exists|i: int|
            0 <= i < list.len() && !spec_length_ok((#[trigger] list[i]).password@.len()),
        MapError::DuplicateUsername => exists|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).username@ == (
            #[trigger] list[j]).username@,
        MapError::DuplicateSlot => exists|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).slot.id == (#[trigger] list[j]).slot.id,
    }
}

/// SX-10. Whether some registered credential has this username.
pub closed spec fn spec_username_taken(map: Registered, username: Seq<u8>) -> bool {
    exists|k: (Seq<u8>, Seq<u8>)| #[trigger] map.contains_key(k) && k.0 == username
}

/// SX-10. Whether some registered credential belongs to the slot with this
/// ID.
pub closed spec fn spec_slot_taken(map: Registered, id: u64) -> bool {
    exists|k: (Seq<u8>, Seq<u8>)| #[trigger] map.contains_key(k) && map[k].id == id
}

/// SX-9. Whether a request for `host` on `slot` is refused by the pin: the
/// slot is per-destination and already pinned to another host. Two hosts are
/// the same when their address types and their bytes are.
pub open spec fn spec_pinned_elsewhere(pins: Pins, slot: Slot, host: HostModel) -> bool {
    slot.kind is PerDestination && pins.contains_key(slot.id) && pins[slot.id] != host
}

/// SX-9. The pins after a request for `host` on `slot` was granted: a
/// per-destination slot is pinned to `host`, and nothing else changes.
pub open spec fn spec_pins_after(pins: Pins, slot: Slot, host: HostModel) -> Pins {
    if slot.kind is PerDestination {
        pins.insert(slot.id, host)
    } else {
        pins
    }
}

/// SX-9. Every pin of `before` is still there, unchanged, in `after`.
pub open spec fn spec_pins_kept(before: Pins, after: Pins) -> bool {
    forall|id: u64| #[trigger]
        before.contains_key(id) ==> after.contains_key(id) && after[id] == before[id]
}

spec fn entry_wf(e: EntryModel) -> bool {
    &&& spec_length_ok(e.username.len())
    &&& spec_length_ok(e.password.len())
    &&& e.pin matches Some(h) ==> e.slot.kind is PerDestination && spec_valid_host(h)
}

/// The invariant of the entries: SX-4's conditions, and a pin only on a
/// per-destination slot.
spec fn wf(es: Seq<EntryModel>) -> bool {
    &&& forall|i: int| 0 <= i < es.len() ==> entry_wf(#[trigger] es[i])
    &&& forall|i: int, j: int|
        0 <= i < j < es.len() ==> (#[trigger] es[i]).username != (#[trigger] es[j]).username
    &&& forall|i: int, j: int|
        0 <= i < j < es.len() ==> (#[trigger] es[i]).slot.id != (#[trigger] es[j]).slot.id
}

spec fn key_of(e: EntryModel) -> (Seq<u8>, Seq<u8>) {
    (e.username, e.password)
}

spec fn map_of(es: Seq<EntryModel>) -> Registered
    decreases es.len(),
{
    if es.len() == 0 {
        Map::empty()
    } else {
        map_of(es.drop_last()).insert(key_of(es.last()), es.last().slot)
    }
}

spec fn pins_of(es: Seq<EntryModel>) -> Pins
    decreases es.len(),
{
    if es.len() == 0 {
        Map::empty()
    } else {
        match es.last().pin {
            Some(h) => pins_of(es.drop_last()).insert(es.last().slot.id, h),
            None => pins_of(es.drop_last()),
        }
    }
}

/// A credential of an input list as an entry with no pin.
spec fn fresh_one(c: Credential) -> EntryModel {
    EntryModel { username: c.username@, password: c.password@, slot: c.slot, pin: None }
}

spec fn fresh(list: Seq<Credential>) -> Seq<EntryModel> {
    list.map_values(|c: Credential| fresh_one(c))
}

spec fn models(entries: Seq<Entry>) -> Seq<EntryModel> {
    entries.map_values(|e: Entry| e.model())
}

/// What kind of client a slot is.
///
/// Only [`SlotKind::PerDestination`] changes what this crate does (SX-9); an
/// account's slot and a throwaway slot are treated alike.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    /// An account's own isolated client.
    Account,
    /// The client of one onboarding attempt, before an account exists.
    Throwaway,
    /// The isolated client of one destination host. It is pinned to the host
    /// of its first accepted request.
    PerDestination,
}

/// One isolated client of the helper: the ID the supervisor gave it and its
/// kind.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The slot's ID, as the supervisor chose it. It names no account.
    pub id: u64,
    /// What kind of client the slot is.
    pub kind: SlotKind,
}

/// One registration: a username and password, and the slot they open.
pub struct Credential {
    /// The SOCKS username, 1 to 255 bytes.
    pub username: Vec<u8>,
    /// The SOCKS password, 1 to 255 bytes.
    pub password: Vec<u8>,
    /// The slot these credentials open.
    pub slot: Slot,
}

/// Why a credential cannot be in the map (SX-4). The variants are in the
/// order the conditions are checked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    /// A username is empty or longer than 255 bytes.
    UsernameLength,
    /// A password is empty or longer than 255 bytes.
    PasswordLength,
    /// Two credentials have the same username.
    DuplicateUsername,
    /// Two credentials name the same slot ID.
    DuplicateSlot,
}

/// One registered credential, with the host its slot is pinned to.
struct Entry {
    username: Vec<u8>,
    password: Vec<u8>,
    slot: Slot,
    pin: Option<Host>,
}

impl Entry {
    spec fn model(self) -> EntryModel {
        EntryModel {
            username: self.username@,
            password: self.password@,
            slot: self.slot,
            pin: match self.pin {
                Some(h) => Some(h@),
                None => None,
            },
        }
    }
}

/// What the map says to a request for a host under a username and password.
pub(crate) enum Admission {
    /// The credentials are not registered.
    Unknown,
    /// Their slot is pinned to another host.
    Elsewhere,
    /// The request may go ahead on this slot.
    Granted(Slot),
}

/// The helper's credential map: the slot of each registered username and
/// password, and the pinned host of each per-destination slot.
///
/// It views as the map from `(username, password)` to [`Slot`];
/// `CredentialMap::pins` is the pinned host of each slot that has one. Only
/// [`CredentialMap::new`] and [`CredentialMap::insert`] add entries, so every
/// map satisfies SX-4: usernames are pairwise distinct, slot IDs are pairwise
/// distinct, and every username and password is 1 to 255 bytes.
pub struct CredentialMap {
    entries: Vec<Entry>,
}

impl CredentialMap {
    /// The slot of each registered username and password.
    pub closed spec fn registered(self) -> Registered {
        map_of(models(self.entries@))
    }

    /// SX-9. The pinned host of each per-destination slot that has one, by
    /// slot ID.
    pub closed spec fn pins(self) -> Pins {
        pins_of(models(self.entries@))
    }

    /// SX-4. The entries keep SX-4's conditions, and only a per-destination
    /// slot has a pin (SX-9).
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        wf(models(self.entries@))
    }
}

impl View for CredentialMap {
    type V = Registered;

    open spec fn view(&self) -> Registered {
        self.registered()
    }
}

/// Whether `given` is the secret. It reads every byte of `secret` whatever
/// `given` holds, so the work done does not depend on where the two first
/// differ. Verus proves the result and not the timing.
fn ct_same(secret: &[u8], given: &[u8]) -> (same: bool)
    ensures
        same == (secret@ == given@),
{
    let mut diff: u8 = 0;
    let mut i: usize = 0;
    while i < secret.len()
        invariant
            i <= secret@.len(),
            diff == 0 <==> forall|k: int|
                0 <= k < i ==> k < given@.len() && secret@[k] == given@[k],
        decreases secret@.len() - i,
    {
        let s = secret[i];
        // Past the end of `given` the two differ, whatever `s` is.
        let g: u8 = if i < given.len() {
            given[i]
        } else {
            !s
        };
        let x = s ^ g;
        proof {
            assert((s ^ g == 0u8) <==> s == g) by (bit_vector);
            assert(s != !s) by (bit_vector);
            assert(((diff | x) == 0u8) <==> (diff == 0u8 && x == 0u8)) by (bit_vector);
        }
        diff |= x;
        i += 1;
    }
    let same_length = secret.len() == given.len();
    proof {
        if diff == 0 && same_length {
            assert(secret@ =~= given@);
        }
    }
    diff == 0 && same_length
}

/// SX-3. The entry with this username and password, if there is one. It
/// compares against every entry and every byte of each, whether or not an
/// earlier one matched.
fn find(entries: &Vec<Entry>, username: &[u8], password: &[u8]) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => i < entries@.len() && key_of(models(entries@)[i as int]) == (
                username@,
                password@,
            ),
            None => forall|j: int|
                0 <= j < entries@.len() ==> key_of(#[trigger] models(entries@)[j]) != (
                    username@,
                    password@,
                ),
        },
{
    let mut found: Option<usize> = None;
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            match found {
                Some(at) => at < i && key_of(models(entries@)[at as int]) == (username@, password@),
                None => forall|j: int|
                    0 <= j < i ==> key_of(#[trigger] models(entries@)[j]) != (username@, password@),
            },
        decreases entries@.len() - i,
    {
        let entry = &entries.as_slice()[i];
        let same_username = ct_same(entry.username.as_slice(), username);
        let same_password = ct_same(entry.password.as_slice(), password);
        if same_username && same_password {
            found = Some(i);
        }
        i += 1;
    }
    found
}

/// SX-4. Why a credential cannot join `entries`, or `None` when it can.
fn refusal(entries: &Vec<Entry>, username: &[u8], password: &[u8], slot_id: u64) -> (r: Option<
    MapError,
>)
    ensures
        match r {
            None => {
                &&& spec_length_ok(username@.len())
                &&& spec_length_ok(password@.len())
                &&& forall|j: int|
                    0 <= j < entries@.len() ==> (#[trigger] models(entries@)[j]).username
                        != username@
                &&& forall|j: int|
                    0 <= j < entries@.len() ==> (#[trigger] models(entries@)[j]).slot.id != slot_id
            },
            Some(MapError::UsernameLength) => !spec_length_ok(username@.len()),
            Some(MapError::PasswordLength) => !spec_length_ok(password@.len()),
            Some(MapError::DuplicateUsername) => exists|j: int|
                0 <= j < entries@.len() && (#[trigger] models(entries@)[j]).username == username@,
            Some(MapError::DuplicateSlot) => exists|j: int|
                0 <= j < entries@.len() && (#[trigger] models(entries@)[j]).slot.id == slot_id,
        },
{
    if username.is_empty() || username.len() > 255 {
        return Some(MapError::UsernameLength);
    }
    if password.is_empty() || password.len() > 255 {
        return Some(MapError::PasswordLength);
    }
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] models(entries@)[j]).username != username@,
        decreases entries@.len() - i,
    {
        if same_bytes(entries.as_slice()[i].username.as_slice(), username) {
            assert(models(entries@)[i as int].username == username@);
            return Some(MapError::DuplicateUsername);
        }
        i += 1;
    }
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] models(entries@)[j]).slot.id != slot_id,
        decreases entries@.len() - i,
    {
        if entries.as_slice()[i].slot.id == slot_id {
            assert(models(entries@)[i as int].slot.id == slot_id);
            return Some(MapError::DuplicateSlot);
        }
        i += 1;
    }
    None
}

/// The index of the entry of the slot with this ID, if there is one.
fn find_slot(entries: &Vec<Entry>, slot_id: u64) -> (r: Option<usize>)
    ensures
        match r {
            Some(i) => i < entries@.len() && models(entries@)[i as int].slot.id == slot_id,
            None => forall|j: int|
                0 <= j < entries@.len() ==> (#[trigger] models(entries@)[j]).slot.id != slot_id,
        },
{
    let mut i: usize = 0;
    while i < entries.len()
        invariant
            i <= entries@.len(),
            forall|j: int| 0 <= j < i ==> (#[trigger] models(entries@)[j]).slot.id != slot_id,
        decreases entries@.len() - i,
    {
        if entries.as_slice()[i].slot.id == slot_id {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Removes the entry at `i`, keeping the order of the others. `Vec::remove`
/// has a precondition, which the API-safety check refuses; `pop`, `truncate`
/// and `push` have none.
fn remove_at(entries: &mut Vec<Entry>, i: usize)
    requires
        i < old(entries)@.len(),
    ensures
        final(entries)@ == old(entries)@.remove(i as int),
{
    let ghost before = entries@;
    let mut tail: Vec<Entry> = Vec::new();
    while entries.len() > i + 1
        invariant
            i + 1 <= entries@.len() <= before.len(),
            entries@ == before.take(entries@.len() as int),
            tail@.len() == before.len() - entries@.len(),
            forall|k: int|
                0 <= k < tail@.len() ==> #[trigger] tail@[k] == before[before.len() - 1 - k],
        decreases entries@.len(),
    {
        if let Some(entry) = entries.pop() {
            tail.push(entry);
        }
    }
    entries.truncate(i);
    while !tail.is_empty()
        invariant
            i < before.len(),
            i <= entries@.len(),
            entries@.len() + tail@.len() == before.len() - 1,
            forall|k: int| 0 <= k < i ==> #[trigger] entries@[k] == before[k],
            forall|k: int| i <= k < entries@.len() ==> #[trigger] entries@[k] == before[k + 1],
            forall|k: int|
                0 <= k < tail@.len() ==> #[trigger] tail@[k] == before[before.len() - 1 - k],
        decreases tail@.len(),
    {
        if let Some(entry) = tail.pop() {
            entries.push(entry);
        }
    }
    proof {}
}

/// SX-9. Pins the entry at `i` to `host`.
fn set_pin(entries: &mut Vec<Entry>, i: usize, host: Host)
    requires
        i < old(entries)@.len(),
    ensures
        final(entries)@.len() == old(entries)@.len(),
        models(final(entries)@) == models(old(entries)@).update(
            i as int,
            EntryModel { pin: Some(host@), ..models(old(entries)@)[i as int] },
        ),
{
    let ghost before = entries@;
    let mut pin = Some(host);
    core::mem::swap(&mut entries.as_mut_slice()[i].pin, &mut pin);
    proof {}
}

impl CredentialMap {
    /// Builds the map from a list of credentials, with no slot pinned. The
    /// credentials are copied; the caller still owns its list.
    ///
    /// SX-4: the answer is `Ok` exactly when every username and password is 1
    /// to 255 bytes, usernames are pairwise distinct and slot IDs are pairwise
    /// distinct. The map then holds each credential of the list under its
    /// username and password, and nothing else, so each credential maps to at
    /// most one slot. SX-8: no input makes it panic.
    ///
    /// # Errors
    ///
    /// The first condition that fails, taking the credentials in order and
    /// for each the conditions in the order of [`MapError`]'s variants.
    pub fn new(credentials: &[Credential]) -> (r: Result<CredentialMap, MapError>)
        ensures
            r is Ok <==> spec_well_formed(credentials@),
            r matches Ok(map) ==> {
                &&& forall|i: int|
                    0 <= i < credentials@.len() ==> map@.contains_key(
                        spec_key(#[trigger] credentials@[i]),
                    ) && map@[spec_key(credentials@[i])] == credentials@[i].slot
                &&& forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
                    map@.contains_key(k) ==> exists|i: int|
                        0 <= i < credentials@.len() && spec_key(#[trigger] credentials@[i]) == k
                &&& map.pins() == Map::<u64, HostModel>::empty()
            },
            r matches Err(reason) ==> spec_breaks(credentials@, reason),
    {
        let mut entries: Vec<Entry> = Vec::new();
        let mut i: usize = 0;
        proof {}
        while i < credentials.len()
            invariant
                i <= credentials@.len(),
                models(entries@) == fresh(credentials@.take(i as int)),
                wf(models(entries@)),
            decreases credentials@.len() - i,
        {
            let credential = &credentials[i];
            let ghost list = credentials@;
            if let Some(reason) = refusal(
                &entries,
                credential.username.as_slice(),
                credential.password.as_slice(),
                credential.slot.id,
            ) {
                proof {
                    lemma_sx4_refusal_breaks_the_list(list, i as int, models(entries@), reason);
                }
                return Err(reason);
            }
            let entry = Entry {
                username: copy_bytes(credential.username.as_slice()),
                password: copy_bytes(credential.password.as_slice()),
                slot: credential.slot,
                pin: None,
            };
            proof {
                assert forall|k: int| 0 <= k < i implies #[trigger] models(entries@.push(entry))[k]
                    == fresh(list.take(i as int + 1))[k] by {
                    assert(models(entries@)[k] == fresh(list.take(i as int))[k]);
                }
                assert(models(entries@).push(entry.model()) =~= models(entries@.push(entry)));
            }
            entries.push(entry);
            i += 1;
        }
        proof {
            assert(credentials@.take(credentials@.len() as int) =~= credentials@);
            lemma_sx4_fresh_map(credentials@);
        }
        Ok(CredentialMap { entries })
    }

    /// Registers one more credential, with its slot not pinned. It is what
    /// the helper does on `add_client`.
    ///
    /// SX-10 (proposed): the answer is `Ok` exactly when the username and the
    /// password are 1 to 255 bytes, no registered credential has the username
    /// and none belongs to the slot's ID, which are SX-4's conditions on the
    /// map with the credential added. The map then holds the credential as
    /// well; otherwise it is unchanged. No pin changes either way (SX-9).
    ///
    /// # Errors
    ///
    /// The first failing condition, in the order of [`MapError`]'s variants.
    pub fn insert(&mut self, credential: Credential) -> (r: Result<(), MapError>)
        ensures
            r is Ok <==> {
                &&& spec_length_ok(credential.username@.len())
                &&& spec_length_ok(credential.password@.len())
                &&& !spec_username_taken(old(self)@, credential.username@)
                &&& !spec_slot_taken(old(self)@, credential.slot.id)
            },
            r is Ok ==> final(self)@ == old(self)@.insert(spec_key(credential), credential.slot),
            r is Err ==> final(self)@ == old(self)@,
            final(self).pins() == old(self).pins(),
            r is Ok ==> !final(self).pins().contains_key(credential.slot.id),
            r matches Err(reason) ==> match reason {
                MapError::UsernameLength => !spec_length_ok(credential.username@.len()),
                MapError::PasswordLength => !spec_length_ok(credential.password@.len()),
                MapError::DuplicateUsername => spec_username_taken(
                    old(self)@,
                    credential.username@,
                ),
                MapError::DuplicateSlot => spec_slot_taken(old(self)@, credential.slot.id),
            },
    {
        proof {
            use_type_invariant(&*self);
            lemma_sx10_taken_means_an_entry(
                models(self.entries@),
                credential.username@,
                credential.slot.id,
            );
            lemma_sx9_pins_of_keys(models(self.entries@), credential.slot.id);
        }
        if let Some(reason) = refusal(
            &self.entries,
            credential.username.as_slice(),
            credential.password.as_slice(),
            credential.slot.id,
        ) {
            return Err(reason);
        }
        let entry = Entry {
            username: credential.username,
            password: credential.password,
            slot: credential.slot,
            pin: None,
        };
        // A `push` on the field itself is refused: the map has a type
        // invariant, and `push` may unwind. `swap` may not.
        let mut entries: Vec<Entry> = Vec::new();
        core::mem::swap(&mut self.entries, &mut entries);
        proof {
            let es = models(entries@);
            lemma_sx4_push_keeps_well_formed(es, entry.model());
            assert(es.push(entry.model()) =~= models(entries@.push(entry)));
        }
        entries.push(entry);
        core::mem::swap(&mut self.entries, &mut entries);
        Ok(())
    }

    /// Drops the credential of the slot with this ID, and the slot's pin with
    /// it. It is what the helper does on `remove_client`. The answer says
    /// whether there was one.
    ///
    /// SX-10 (proposed): exactly the credentials of that slot leave the map,
    /// and the others keep their slots. SX-9: the slot's pin is cleared and
    /// no other pin changes.
    pub fn remove(&mut self, slot_id: u64) -> (removed: bool)
        ensures
            removed == spec_slot_taken(old(self)@, slot_id),
            forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
                final(self)@.contains_key(k) <==> old(self)@.contains_key(k) && old(self)@[k].id
                    != slot_id,
            forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
                final(self)@.contains_key(k) ==> final(self)@[k] == old(self)@[k],
            final(self).pins() == old(self).pins().remove(slot_id),
    {
        proof {
            use_type_invariant(&*self);
            lemma_sx10_taken_means_an_entry(models(self.entries@), Seq::empty(), slot_id);
        }
        let ghost es = models(self.entries@);
        match find_slot(&self.entries, slot_id) {
            None => {
                proof {
                    lemma_sx10_absent_slot_changes_nothing(es, slot_id);
                }
                false
            },
            Some(i) => {
                let mut entries: Vec<Entry> = Vec::new();
                core::mem::swap(&mut self.entries, &mut entries);
                proof {
                    lemma_sx10_remove_entry(es, i as int);
                    assert(models(entries@.remove(i as int)) =~= es.remove(i as int));
                }
                remove_at(&mut entries, i);
                core::mem::swap(&mut self.entries, &mut entries);
                true
            },
        }
    }

    /// SX-3. Whether this username and password are registered.
    pub(crate) fn knows(&self, username: &[u8], password: &[u8]) -> (r: bool)
        ensures
            r == self@.contains_key((username@, password@)),
    {
        proof {
            use_type_invariant(self);
            lemma_sx4_map_of_keys(models(self.entries@), (username@, password@));
        }
        find(&self.entries, username, password).is_some()
    }

    /// SX-3, SX-9. Decides a request for `host` under this username and
    /// password, and pins a per-destination slot it grants.
    pub(crate) fn permit(&mut self, username: &[u8], password: &[u8], host: &Host) -> (r: Admission)
        requires
            spec_valid_host(host@),
        ensures
            final(self)@ == old(self)@,
            match r {
                Admission::Unknown => !old(self)@.contains_key((username@, password@))
                    && final(self).pins() == old(self).pins(),
                Admission::Elsewhere => old(self)@.contains_key((username@, password@))
                    && spec_pinned_elsewhere(
                    old(self).pins(),
                    old(self)@[(username@, password@)],
                    host@,
                ) && final(self).pins() == old(self).pins(),
                Admission::Granted(slot) => old(self)@.contains_key((username@, password@)) && slot
                    == old(self)@[(username@, password@)] && !spec_pinned_elsewhere(
                    old(self).pins(),
                    slot,
                    host@,
                ) && final(self).pins() == spec_pins_after(old(self).pins(), slot, host@),
            },
    {
        let ghost es = models(self.entries@);
        let ghost key = (username@, password@);
        proof {
            use_type_invariant(&*self);
            lemma_sx4_map_of_keys(es, key);
        }
        match find(&self.entries, username, password) {
            None => Admission::Unknown,
            Some(i) => {
                let entry = &self.entries.as_slice()[i];
                let slot = entry.slot;
                proof {
                    lemma_sx4_map_of_value(es, i as int);
                    lemma_sx9_pins_of_entry(es, i as int);
                }
                match slot.kind {
                    SlotKind::Account | SlotKind::Throwaway => Admission::Granted(slot),
                    SlotKind::PerDestination => {
                        if let Some(pinned) = &entry.pin {
                            if same_host(pinned, host) {
                                proof {}
                                Admission::Granted(slot)
                            } else {
                                Admission::Elsewhere
                            }
                        } else {
                            let pin = copy_host(host);
                            let mut entries: Vec<Entry> = Vec::new();
                            core::mem::swap(&mut self.entries, &mut entries);
                            proof {
                                lemma_sx9_pin_entry(es, i as int, host@);
                            }
                            set_pin(&mut entries, i, pin);
                            core::mem::swap(&mut self.entries, &mut entries);
                            Admission::Granted(slot)
                        }
                    },
                }
            },
        }
    }
}

/// SX-4. A well-formed list, written out: every username and password is 1
/// to 255 bytes, usernames are pairwise distinct, and slot IDs are pairwise
/// distinct.
pub proof fn lemma_sx4_well_formed_means(list: Seq<Credential>)
    ensures
        spec_well_formed(list) <==> {
            &&& forall|i: int|
                0 <= i < list.len() ==> spec_length_ok((#[trigger] list[i]).username@.len())
                    && spec_length_ok(list[i].password@.len())
            &&& forall|i: int, j: int|
                0 <= i < j < list.len() ==> (#[trigger] list[i]).username@ != (
                #[trigger] list[j]).username@
            &&& forall|i: int, j: int|
                0 <= i < j < list.len() ==> (#[trigger] list[i]).slot.id != (
                #[trigger] list[j]).slot.id
        },
{
    let es = fresh(list);
    if spec_well_formed(list) {
        assert forall|i: int| 0 <= i < list.len() implies spec_length_ok(
            (#[trigger] list[i]).username@.len(),
        ) && spec_length_ok(list[i].password@.len()) by {
            assert(entry_wf(es[i]));
        }
        assert forall|i: int, j: int| 0 <= i < j < list.len() implies (#[trigger] list[i]).username@
            != (#[trigger] list[j]).username@ by {
            assert(es[i].username != es[j].username);
        }
        assert forall|i: int, j: int| 0 <= i < j < list.len() implies (#[trigger] list[i]).slot.id
            != (#[trigger] list[j]).slot.id by {
            assert(es[i].slot.id != es[j].slot.id);
        }
    }
    if {
        &&& forall|i: int|
            0 <= i < list.len() ==> spec_length_ok((#[trigger] list[i]).username@.len())
                && spec_length_ok(list[i].password@.len())
        &&& forall|i: int, j: int|
            0 <= i < j < list.len() ==> (#[trigger] list[i]).username@ != (
            #[trigger] list[j]).username@
        &&& forall|i: int, j: int|
            0 <= i < j < list.len() ==> (#[trigger] list[i]).slot.id != (#[trigger] list[j]).slot.id
    } {
        assert forall|i: int| 0 <= i < es.len() implies entry_wf(#[trigger] es[i]) by {}
        assert forall|i: int, j: int| 0 <= i < j < es.len() implies (#[trigger] es[i]).username != (
        #[trigger] es[j]).username by {}
        assert forall|i: int, j: int| 0 <= i < j < es.len() implies (#[trigger] es[i]).slot.id != (
        #[trigger] es[j]).slot.id by {}
    }
}

/// SX-4, SX-10. The terms the map's functions are stated in, written out: a
/// length is in range when it is 1 to 255, a credential's key is its username
/// and password, a username or a slot ID is taken when a registered
/// credential has it, and a refusal names a condition that fails somewhere in
/// the list.
pub proof fn lemma_sx4_terms_mean(
    list: Seq<Credential>,
    credential: Credential,
    map: Registered,
    username: Seq<u8>,
    id: u64,
    len: nat,
)
    ensures
        spec_length_ok(len) <==> 1 <= len <= 255,
        spec_key(credential) == (credential.username@, credential.password@),
        spec_username_taken(map, username) <==> exists|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map.contains_key(k) && k.0 == username,
        spec_slot_taken(map, id) <==> exists|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map.contains_key(k) && map[k].id == id,
        spec_breaks(list, MapError::UsernameLength) <==> exists|i: int|
            0 <= i < list.len() && !(1 <= (#[trigger] list[i]).username@.len() <= 255),
        spec_breaks(list, MapError::PasswordLength) <==> exists|i: int|
            0 <= i < list.len() && !(1 <= (#[trigger] list[i]).password@.len() <= 255),
        spec_breaks(list, MapError::DuplicateUsername) <==> exists|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).username@ == (
            #[trigger] list[j]).username@,
        spec_breaks(list, MapError::DuplicateSlot) <==> exists|i: int, j: int|
            0 <= i < j < list.len() && (#[trigger] list[i]).slot.id == (#[trigger] list[j]).slot.id,
{
}

/// SX-4. Each credential maps to at most one slot: in a map, a username
/// belongs to at most one registered credential, and so does a slot ID.
pub proof fn lemma_sx4_one_slot_per_credential(
    tracked map: &CredentialMap,
    a: (Seq<u8>, Seq<u8>),
    b: (Seq<u8>, Seq<u8>),
)
    requires
        map@.contains_key(a),
        map@.contains_key(b),
    ensures
        a.0 == b.0 ==> a == b,
        map@[a].id == map@[b].id ==> a == b,
        spec_length_ok(a.0.len()),
        spec_length_ok(a.1.len()),
{
    use_type_invariant(map);
    let es = models(map.entries@);
    lemma_sx4_map_of_keys(es, a);
    lemma_sx4_map_of_keys(es, b);
    let i = choose|i: int| 0 <= i < es.len() && key_of(#[trigger] es[i]) == a;
    let j = choose|j: int| 0 <= j < es.len() && key_of(#[trigger] es[j]) == b;
    lemma_sx4_map_of_value(es, i);
    lemma_sx4_map_of_value(es, j);
}

/// SX-9. Only a per-destination slot of the map is ever pinned, and its pin
/// is a host of the accepted subset.
pub proof fn lemma_sx9_only_per_destination_slots_are_pinned(tracked map: &CredentialMap, id: u64)
    requires
        map.pins().contains_key(id),
    ensures
        spec_valid_host(map.pins()[id]),
        exists|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map@.contains_key(k) && map@[k].id == id && map@[k].kind is PerDestination,
{
    use_type_invariant(map);
    let es = models(map.entries@);
    lemma_sx9_pins_of_keys(es, id);
    let i = choose|i: int|
        0 <= i < es.len() && (#[trigger] es[i]).slot.id == id && es[i].pin is Some;
    lemma_sx9_pins_of_entry(es, i);
    lemma_sx4_map_of_value(es, i);
    assert(map@.contains_key(key_of(es[i])));
}

/// SX-9. Keeping pins is reflexive and transitive, and granting a request
/// keeps every pin of a map whose slot was not pinned elsewhere.
pub proof fn lemma_sx9_pins_kept_composes(a: Pins, b: Pins, c: Pins, slot: Slot, host: HostModel)
    ensures
        spec_pins_kept(a, a),
        spec_pins_kept(a, b) && spec_pins_kept(b, c) ==> spec_pins_kept(a, c),
        !spec_pinned_elsewhere(a, slot, host) ==> spec_pins_kept(a, spec_pins_after(a, slot, host)),
{
}

/// SX-4. The keys of the map are the keys of its entries.
proof fn lemma_sx4_map_of_keys(es: Seq<EntryModel>, k: (Seq<u8>, Seq<u8>))
    ensures
        map_of(es).contains_key(k) <==> exists|i: int|
            0 <= i < es.len() && key_of(#[trigger] es[i]) == k,
    decreases es.len(),
{
    if es.len() > 0 {
        let rest = es.drop_last();
        lemma_sx4_map_of_keys(rest, k);
        if exists|i: int| 0 <= i < es.len() && key_of(#[trigger] es[i]) == k {
            let i = choose|i: int| 0 <= i < es.len() && key_of(#[trigger] es[i]) == k;
            if i < rest.len() {
                assert(key_of(rest[i]) == k);
            }
        }
    }
}

/// SX-4. An entry of a well-formed list is in the map under its key, with its
/// slot.
proof fn lemma_sx4_map_of_value(es: Seq<EntryModel>, i: int)
    requires
        wf(es),
        0 <= i < es.len(),
    ensures
        map_of(es).contains_key(key_of(es[i])),
        map_of(es)[key_of(es[i])] == es[i].slot,
    decreases es.len(),
{
    let rest = es.drop_last();
    if i < rest.len() {
        lemma_sx4_map_of_value(rest, i);
    }
}

/// SX-4. A well-formed list without its last entry is well formed.
proof fn lemma_sx4_prefix_is_well_formed(es: Seq<EntryModel>)
    requires
        wf(es),
        es.len() > 0,
    ensures
        wf(es.drop_last()),
{
    let rest = es.drop_last();
    assert forall|i: int| 0 <= i < rest.len() implies entry_wf(#[trigger] rest[i]) by {}
    assert forall|i: int, j: int| 0 <= i < j < rest.len() implies (#[trigger] rest[i]).username != (
    #[trigger] rest[j]).username by {}
    assert forall|i: int, j: int| 0 <= i < j < rest.len() implies (#[trigger] rest[i]).slot.id != (
    #[trigger] rest[j]).slot.id by {}
}

/// SX-9. The pinned slots are the slots of the entries that have a pin.
proof fn lemma_sx9_pins_of_keys(es: Seq<EntryModel>, id: u64)
    ensures
        pins_of(es).contains_key(id) <==> exists|i: int|
            0 <= i < es.len() && (#[trigger] es[i]).slot.id == id && es[i].pin is Some,
    decreases es.len(),
{
    if es.len() > 0 {
        let rest = es.drop_last();
        lemma_sx9_pins_of_keys(rest, id);
        if exists|i: int|
            0 <= i < es.len() && (#[trigger] es[i]).slot.id == id && es[i].pin is Some {
            let i = choose|i: int|
                0 <= i < es.len() && (#[trigger] es[i]).slot.id == id && es[i].pin is Some;
            if i < rest.len() {
                assert(rest[i].slot.id == id && rest[i].pin is Some);
            }
        }
    }
}

/// SX-9. The pin of an entry of a well-formed list is the pin of its slot,
/// and a slot whose entry has no pin is not pinned.
proof fn lemma_sx9_pins_of_entry(es: Seq<EntryModel>, i: int)
    requires
        wf(es),
        0 <= i < es.len(),
    ensures
        es[i].pin matches Some(h) ==> pins_of(es).contains_key(es[i].slot.id) && pins_of(
            es,
        )[es[i].slot.id] == h,
        es[i].pin is None ==> !pins_of(es).contains_key(es[i].slot.id),
    decreases es.len(),
{
    let rest = es.drop_last();
    lemma_sx9_pins_of_keys(es, es[i].slot.id);
    if es[i].pin is Some && i < rest.len() {
        lemma_sx9_pins_of_entry(rest, i);
    }
}

/// SX-4. Adding an entry that meets SX-4's conditions keeps them, adds its
/// key to the map and leaves the pins alone.
proof fn lemma_sx4_push_keeps_well_formed(es: Seq<EntryModel>, e: EntryModel)
    requires
        wf(es),
        spec_length_ok(e.username.len()),
        spec_length_ok(e.password.len()),
        e.pin is None,
        forall|j: int| 0 <= j < es.len() ==> (#[trigger] es[j]).username != e.username,
        forall|j: int| 0 <= j < es.len() ==> (#[trigger] es[j]).slot.id != e.slot.id,
    ensures
        wf(es.push(e)),
        map_of(es.push(e)) == map_of(es).insert(key_of(e), e.slot),
        pins_of(es.push(e)) == pins_of(es),
{
    let next = es.push(e);
    assert(next.drop_last() =~= es);
    assert forall|i: int| 0 <= i < next.len() implies entry_wf(#[trigger] next[i]) by {}
    assert forall|i: int, j: int| 0 <= i < j < next.len() implies (#[trigger] next[i]).username != (
    #[trigger] next[j]).username by {}
    assert forall|i: int, j: int| 0 <= i < j < next.len() implies (#[trigger] next[i]).slot.id != (
    #[trigger] next[j]).slot.id by {}
}

/// SX-4. A refusal while building the map from a list means the list is not
/// well formed, and names a condition that fails in it.
proof fn lemma_sx4_refusal_breaks_the_list(
    list: Seq<Credential>,
    i: int,
    es: Seq<EntryModel>,
    reason: MapError,
)
    requires
        0 <= i < list.len(),
        es == fresh(list.take(i)),
        match reason {
            MapError::UsernameLength => !spec_length_ok(list[i].username@.len()),
            MapError::PasswordLength => !spec_length_ok(list[i].password@.len()),
            MapError::DuplicateUsername => exists|j: int|
                0 <= j < es.len() && (#[trigger] es[j]).username == list[i].username@,
            MapError::DuplicateSlot => exists|j: int|
                0 <= j < es.len() && (#[trigger] es[j]).slot.id == list[i].slot.id,
        },
    ensures
        !spec_well_formed(list),
        spec_breaks(list, reason),
{
    lemma_sx4_well_formed_means(list);
}

/// SX-4. The map of a well-formed list holds each credential under its key
/// and nothing else, and pins no slot.
proof fn lemma_sx4_fresh_map(list: Seq<Credential>)
    requires
        wf(fresh(list)),
    ensures
        forall|i: int|
            0 <= i < list.len() ==> map_of(fresh(list)).contains_key(spec_key(#[trigger] list[i]))
                && map_of(fresh(list))[spec_key(list[i])] == list[i].slot,
        forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map_of(fresh(list)).contains_key(k) ==> exists|i: int|
                0 <= i < list.len() && spec_key(#[trigger] list[i]) == k,
        pins_of(fresh(list)) == Map::<u64, HostModel>::empty(),
{
    let es = fresh(list);
    assert forall|i: int| 0 <= i < list.len() implies map_of(es).contains_key(
        spec_key(#[trigger] list[i]),
    ) && map_of(es)[spec_key(list[i])] == list[i].slot by {
        lemma_sx4_map_of_value(es, i);
    }
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger] map_of(es).contains_key(k) implies exists|
        i: int,
    |
        0 <= i < list.len() && spec_key(#[trigger] list[i]) == k by {
        lemma_sx4_map_of_keys(es, k);
    }
    assert forall|id: u64| !(#[trigger] pins_of(es).contains_key(id)) by {
        lemma_sx9_pins_of_keys(es, id);
    }
}

/// SX-10. A username or a slot ID is taken in the map exactly when an entry
/// has it.
proof fn lemma_sx10_taken_means_an_entry(es: Seq<EntryModel>, username: Seq<u8>, id: u64)
    requires
        wf(es),
    ensures
        spec_username_taken(map_of(es), username) <==> exists|j: int|
            0 <= j < es.len() && (#[trigger] es[j]).username == username,
        spec_slot_taken(map_of(es), id) <==> exists|j: int|
            0 <= j < es.len() && (#[trigger] es[j]).slot.id == id,
{
    let map = map_of(es);
    if spec_username_taken(map, username) {
        let k = choose|k: (Seq<u8>, Seq<u8>)| #[trigger] map.contains_key(k) && k.0 == username;
        lemma_sx4_map_of_keys(es, k);
    }
    if exists|j: int| 0 <= j < es.len() && (#[trigger] es[j]).username == username {
        let j = choose|j: int| 0 <= j < es.len() && (#[trigger] es[j]).username == username;
        lemma_sx4_map_of_value(es, j);
    }
    if spec_slot_taken(map, id) {
        let k = choose|k: (Seq<u8>, Seq<u8>)| #[trigger] map.contains_key(k) && map[k].id == id;
        lemma_sx4_map_of_keys(es, k);
        let j = choose|j: int| 0 <= j < es.len() && key_of(#[trigger] es[j]) == k;
        lemma_sx4_map_of_value(es, j);
    }
    if exists|j: int| 0 <= j < es.len() && (#[trigger] es[j]).slot.id == id {
        let j = choose|j: int| 0 <= j < es.len() && (#[trigger] es[j]).slot.id == id;
        lemma_sx4_map_of_value(es, j);
    }
}

/// SX-10. Removing a slot that has no entry changes neither the map nor the
/// pins.
proof fn lemma_sx10_absent_slot_changes_nothing(es: Seq<EntryModel>, id: u64)
    requires
        wf(es),
        forall|j: int| 0 <= j < es.len() ==> (#[trigger] es[j]).slot.id != id,
    ensures
        !spec_slot_taken(map_of(es), id),
        pins_of(es).remove(id) == pins_of(es),
        forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map_of(es).contains_key(k) ==> map_of(es)[k].id != id,
{
    lemma_sx10_taken_means_an_entry(es, Seq::empty(), id);
    lemma_sx9_pins_of_keys(es, id);
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger] map_of(es).contains_key(k) implies map_of(
        es,
    )[k].id != id by {}
}

/// SX-10. Removing an entry keeps the list well formed, takes exactly its key
/// out of the map and clears exactly its slot's pin.
proof fn lemma_sx10_remove_entry(es: Seq<EntryModel>, i: int)
    requires
        wf(es),
        0 <= i < es.len(),
    ensures
        wf(es.remove(i)),
        forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map_of(es.remove(i)).contains_key(k) <==> map_of(es).contains_key(k) && map_of(es)[k].id
                != es[i].slot.id,
        forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
            map_of(es.remove(i)).contains_key(k) ==> map_of(es.remove(i))[k] == map_of(es)[k],
        pins_of(es.remove(i)) == pins_of(es).remove(es[i].slot.id),
{
    let next = es.remove(i);
    let id = es[i].slot.id;
    // Where an entry of `next` sits in `es`.
    let back = |j: int|
        if j < i {
            j
        } else {
            j + 1
        };
    assert forall|j: int| 0 <= j < next.len() implies #[trigger] next[j] == es[back(j)] by {}
    assert forall|j: int| 0 <= j < next.len() implies entry_wf(#[trigger] next[j]) by {}
    assert forall|a: int, b: int| 0 <= a < b < next.len() implies (#[trigger] next[a]).username != (
    #[trigger] next[b]).username by {}
    assert forall|a: int, b: int| 0 <= a < b < next.len() implies (#[trigger] next[a]).slot.id != (
    #[trigger] next[b]).slot.id by {}
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
        map_of(next).contains_key(k) <==> map_of(es).contains_key(k) && map_of(es)[k].id != id by {
        lemma_sx4_map_of_keys(next, k);
        lemma_sx4_map_of_keys(es, k);
        if map_of(next).contains_key(k) {
            let j = choose|j: int| 0 <= j < next.len() && key_of(#[trigger] next[j]) == k;
            lemma_sx4_map_of_value(es, back(j));
        }
        if map_of(es).contains_key(k) && map_of(es)[k].id != id {
            let j = choose|j: int| 0 <= j < es.len() && key_of(#[trigger] es[j]) == k;
            lemma_sx4_map_of_value(es, j);
            let at = if j < i {
                j
            } else {
                j - 1
            };
            assert(key_of(next[at]) == k);
        }
    }
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger] map_of(next).contains_key(k) implies map_of(
        next,
    )[k] == map_of(es)[k] by {
        lemma_sx4_map_of_keys(next, k);
        let j = choose|j: int| 0 <= j < next.len() && key_of(#[trigger] next[j]) == k;
        lemma_sx4_map_of_value(next, j);
        lemma_sx4_map_of_value(es, back(j));
    }
    assert forall|other: u64| #[trigger]
        pins_of(next).contains_key(other) <==> pins_of(es).remove(id).contains_key(other) by {
        lemma_sx9_pins_of_keys(next, other);
        lemma_sx9_pins_of_keys(es, other);
        if pins_of(es).remove(id).contains_key(other) {
            let j = choose|j: int|
                0 <= j < es.len() && (#[trigger] es[j]).slot.id == other && es[j].pin is Some;
            let at = if j < i {
                j
            } else {
                j - 1
            };
            assert(next[at].slot.id == other && next[at].pin is Some);
        }
    }
    assert forall|other: u64| #[trigger] pins_of(next).contains_key(other) implies pins_of(
        next,
    )[other] == pins_of(es).remove(id)[other] by {
        lemma_sx9_pins_of_keys(next, other);
        let j = choose|j: int|
            0 <= j < next.len() && (#[trigger] next[j]).slot.id == other && next[j].pin is Some;
        lemma_sx9_pins_of_entry(next, j);
        lemma_sx9_pins_of_entry(es, back(j));
    }
    assert(pins_of(next) =~= pins_of(es).remove(id));
}

/// SX-9. Pinning an unpinned per-destination entry keeps the list well
/// formed, leaves the map alone and adds exactly that pin.
proof fn lemma_sx9_pin_entry(es: Seq<EntryModel>, i: int, host: HostModel)
    requires
        wf(es),
        0 <= i < es.len(),
        es[i].slot.kind is PerDestination,
        es[i].pin is None,
        spec_valid_host(host),
    ensures
        wf(es.update(i, EntryModel { pin: Some(host), ..es[i] })),
        map_of(es.update(i, EntryModel { pin: Some(host), ..es[i] })) == map_of(es),
        pins_of(es.update(i, EntryModel { pin: Some(host), ..es[i] })) == pins_of(es).insert(
            es[i].slot.id,
            host,
        ),
{
    let pinned = EntryModel { pin: Some(host), ..es[i] };
    let next = es.update(i, pinned);
    let id = es[i].slot.id;
    assert forall|j: int| 0 <= j < next.len() implies entry_wf(#[trigger] next[j]) by {}
    assert forall|a: int, b: int| 0 <= a < b < next.len() implies (#[trigger] next[a]).username != (
    #[trigger] next[b]).username by {}
    assert forall|a: int, b: int| 0 <= a < b < next.len() implies (#[trigger] next[a]).slot.id != (
    #[trigger] next[b]).slot.id by {}
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger]
        map_of(next).contains_key(k) <==> map_of(es).contains_key(k) by {
        lemma_sx4_map_of_keys(next, k);
        lemma_sx4_map_of_keys(es, k);
        if map_of(es).contains_key(k) {
            let j = choose|j: int| 0 <= j < es.len() && key_of(#[trigger] es[j]) == k;
            assert(key_of(next[j]) == k);
        }
    }
    assert forall|k: (Seq<u8>, Seq<u8>)| #[trigger] map_of(next).contains_key(k) implies map_of(
        next,
    )[k] == map_of(es)[k] by {
        lemma_sx4_map_of_keys(next, k);
        let j = choose|j: int| 0 <= j < next.len() && key_of(#[trigger] next[j]) == k;
        lemma_sx4_map_of_value(next, j);
        lemma_sx4_map_of_value(es, j);
    }
    assert forall|other: u64| #[trigger]
        pins_of(next).contains_key(other) <==> pins_of(es).insert(id, host).contains_key(other) by {
        lemma_sx9_pins_of_keys(next, other);
        lemma_sx9_pins_of_keys(es, other);
        if pins_of(es).insert(id, host).contains_key(other) {
            if other == id {
                assert(next[i].slot.id == other && next[i].pin is Some);
            } else {
                let j = choose|j: int|
                    0 <= j < es.len() && (#[trigger] es[j]).slot.id == other && es[j].pin is Some;
                assert(next[j].slot.id == other && next[j].pin is Some);
            }
        }
    }
    assert forall|other: u64| #[trigger] pins_of(next).contains_key(other) implies pins_of(
        next,
    )[other] == pins_of(es).insert(id, host)[other] by {
        lemma_sx9_pins_of_keys(next, other);
        let j = choose|j: int|
            0 <= j < next.len() && (#[trigger] next[j]).slot.id == other && next[j].pin is Some;
        lemma_sx9_pins_of_entry(next, j);
        if j != i {
            lemma_sx9_pins_of_entry(es, j);
        }
    }
}

} // verus!
