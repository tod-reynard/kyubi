// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How the homeserver's list of an account's devices follows the account's
//! own store (component 126, PD-15 and PD-16; D590, D591).
//!
//! The homeserver is asked only when the user says so, and its answer is
//! kept. What the account's store hears after that, through its sync, brings
//! the list up to date: a device that was signed out or in, and a name or a
//! signature that changed. A device is a number here, and so is its name.
use vstd::prelude::*;

verus! {

/// PD-15. Whether a list holds a device.
pub open spec fn spec_has(list: Seq<DeviceSeen>, key: u64) -> bool {
    exists|i: int| 0 <= i < list.len() && (#[trigger] list[i]).key == key
}

/// The first place of a list that holds a device, and the list's length when
/// none does.
pub closed spec fn spec_first(list: Seq<DeviceSeen>, key: u64) -> int
    decreases list.len(),
{
    if list.len() == 0 || list.first().key == key {
        0
    } else {
        1 + spec_first(list.drop_first(), key)
    }
}

/// PD-15, PD-16. What becomes of a device of the homeserver's list: gone when
/// the store had it then and has it no more, and else itself, with its
/// signature from the store, if the store has it now, and with its name from
/// there, if that changed there.
pub closed spec fn spec_listed_at(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    at: int,
) -> Option<Renewed> {
    let key = listed[at].key;
    let was = spec_first(then, key);
    let is = spec_first(now, key);
    if spec_has(now, key) {
        Some(
            Renewed::Listed {
                at: at as usize,
                signed: Some(is as usize),
                named: if spec_has(then, key) && then[was].named != now[is].named {
                    Some(is as usize)
                } else {
                    None
                },
            },
        )
    } else if spec_has(then, key) {
        None
    } else {
        Some(Renewed::Listed { at: at as usize, signed: None, named: None })
    }
}

/// PD-15. A device the store has now, when it is new: the store did not have
/// it then, and the homeserver did not list it. One that stands twice is new
/// at its first place.
pub closed spec fn spec_new_at(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    at: int,
) -> Option<Renewed> {
    let key = now[at].key;
    if !spec_has(then, key) && !spec_has(listed, key) && spec_first(now, key) == at {
        Some(Renewed::New { at: at as usize })
    } else {
        None
    }
}

/// PD-15. What the first `upto` devices of the homeserver's list become.
pub closed spec fn spec_of_listed(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    upto: int,
) -> Seq<Renewed>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_of_listed(listed, then, now, upto - 1);
        match spec_listed_at(listed, then, now, upto - 1) {
            Some(device) => before.push(device),
            None => before,
        }
    }
}

/// PD-15. The new devices among the first `upto` of the store's.
pub closed spec fn spec_of_new(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    upto: int,
) -> Seq<Renewed>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else {
        let before = spec_of_new(listed, then, now, upto - 1);
        match spec_new_at(listed, then, now, upto - 1) {
            Some(device) => before.push(device),
            None => before,
        }
    }
}

/// PD-15. The whole list: the homeserver's in its order, and then what is
/// new, in the store's.
pub closed spec fn spec_renewed(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
) -> Seq<Renewed> {
    spec_of_listed(listed, then, now, listed.len() as int) + spec_of_new(
        listed,
        then,
        now,
        now.len() as int,
    )
}

/// The device a line of the answer is about.
pub open spec fn spec_key_of(
    listed: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    device: Renewed,
) -> u64 {
    match device {
        Renewed::Listed { at, .. } => listed[at as int].key,
        Renewed::New { at } => now[at as int].key,
    }
}

/// Whether some line of the answer is about the device `key`.
pub open spec fn spec_tells_of(
    listed: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    devices: Seq<Renewed>,
    key: u64,
) -> bool {
    exists|i: int| 0 <= i < devices.len() && spec_key_of(listed, now, #[trigger] devices[i]) == key
}

/// One device in a list, as [`renewed`] is told of it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceSeen {
    /// The number of its ID: equal exactly for one device.
    pub key: u64,
    /// The number of its ID with its public name: another exactly when the
    /// name is another.
    pub named: u64,
}

/// One device of the list as it is now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Renewed {
    /// One of the homeserver's list.
    Listed {
        /// Its place in that list, whose entry stands but for what follows.
        at: usize,
        /// The place in the store's list of now to take its signature from.
        signed: Option<usize>,
        /// The place in the store's list of now to take its name from.
        named: Option<usize>,
    },
    /// One that was signed in since.
    New {
        /// Its place in the store's list of now.
        at: usize,
    },
}

/// PD-15, PD-16. Decides what the homeserver's list `listed` is now: `then`
/// is what the account's store had when the homeserver was asked, and `now`
/// what it has.
///
/// A device the homeserver listed and the store did not have then keeps the
/// homeserver's name, also where the store has another now: a store that could
/// not be read then is passed as an empty `then`, and its names may be older
/// than the homeserver's.
///
/// The function has no precondition and never panics (PD-14).
pub fn renewed(listed: &[DeviceSeen], then: &[DeviceSeen], now: &[DeviceSeen]) -> (devices: Vec<
    Renewed,
>)
    ensures
        devices@ == spec_renewed(listed@, then@, now@),
        // PD-15. Each line names a place there is.
        forall|i: int|
            0 <= i < devices@.len() ==> match #[trigger] devices@[i] {
                Renewed::Listed { at, signed, named } => {
                    &&& at < listed@.len()
                    &&& signed matches Some(k) ==> k < now@.len() && now@[k as int].key
                        == listed@[at as int].key
                    // PD-16. A name comes from the store only with the
                    // signature, and is another than the store had then.
                    &&& named is Some ==> named == signed && spec_has(
                        then@,
                        listed@[at as int].key,
                    )
                    // The signature is the store's wherever it has the device.
                    &&& signed is Some <==> spec_has(now@, listed@[at as int].key)
                },
                Renewed::New { at } => at < now@.len(),
            },
        // PD-15. Which devices there are: those the homeserver listed but for
        // the ones the store has lost since, and those the store has got since.
        forall|key: u64| #[trigger]
            spec_tells_of(listed@, now@, devices@, key) <==> {
                ||| spec_has(listed@, key) && !(spec_has(then@, key) && !spec_has(now@, key))
                ||| spec_has(now@, key) && !spec_has(then@, key)
            },
{
    let mut devices: Vec<Renewed> = Vec::new();
    let mut i = 0;
    while i < listed.len()
        invariant
            i <= listed@.len(),
            devices@ == spec_of_listed(listed@, then@, now@, i as int),
        decreases listed@.len() - i,
    {
        let key = listed[i].key;
        let was = place_of(then, key);
        if let Some(is) = place_of(now, key) {
            let named = match was {
                Some(was) if then[was].named != now[is].named => Some(is),
                _ => None,
            };
            devices.push(Renewed::Listed { at: i, signed: Some(is), named });
        } else if was.is_none() {
            devices.push(Renewed::Listed { at: i, signed: None, named: None });
        }
        i += 1;
    }
    let mut j = 0;
    while j < now.len()
        invariant
            j <= now@.len(),
            devices@ == spec_of_listed(listed@, then@, now@, listed@.len() as int) + spec_of_new(
                listed@,
                then@,
                now@,
                j as int,
            ),
        decreases now@.len() - j,
    {
        let key = now[j].key;
        let first = matches!(place_of(now, key), Some(at) if at == j);
        if first && place_of(then, key).is_none() && place_of(listed, key).is_none() {
            devices.push(Renewed::New { at: j });
        }
        j += 1;
    }
    proof {
        lemma_every_line(listed@, then@, now@);
        lemma_which_devices(listed@, then@, now@);
    }
    devices
}

/// The first place of `list` that holds a device, if one does.
fn place_of(list: &[DeviceSeen], key: u64) -> (place: Option<usize>)
    ensures
        place is Some <==> spec_has(list@, key),
        place matches Some(at) ==> {
            &&& at < list@.len()
            &&& at == spec_first(list@, key)
            &&& list@[at as int].key == key
        },
{
    let mut i = 0;
    while i < list.len()
        invariant
            i <= list@.len(),
            forall|k: int| 0 <= k < i ==> (#[trigger] list@[k]).key != key,
        decreases list@.len() - i,
    {
        if list[i].key == key {
            proof {
                lemma_first_is(list@, key, i as int);
            }
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The first place of a list that holds a device, in literal terms.
proof fn lemma_first_is(list: Seq<DeviceSeen>, key: u64, at: int)
    requires
        0 <= at <= list.len(),
        forall|k: int| 0 <= k < at ==> (#[trigger] list[k]).key != key,
        at < list.len() ==> list[at].key == key,
    ensures
        spec_first(list, key) == at,
        spec_has(list, key) <==> at < list.len(),
    decreases at,
{
    if at > 0 {
        let rest = list.drop_first();
        assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] rest[k] == list[k + 1]);
        assert(list[0].key != key);
        lemma_first_is(rest, key, at - 1);
    }
}

/// Where the first place of a list is that holds a device.
proof fn lemma_first(list: Seq<DeviceSeen>, key: u64)
    ensures
        0 <= spec_first(list, key) <= list.len(),
        spec_has(list, key) <==> spec_first(list, key) < list.len(),
        spec_has(list, key) ==> list[spec_first(list, key)].key == key,
    decreases list.len(),
{
    if list.len() > 0 && list.first().key != key {
        let rest = list.drop_first();
        lemma_first(rest, key);
        assert(forall|k: int| 0 <= k < rest.len() ==> #[trigger] rest[k] == list[k + 1]);
        assert(forall|k: int| 0 < k < list.len() ==> #[trigger] list[k] == rest[k - 1]);
    } else if list.len() > 0 {
    }
}

/// The place a line names, in the homeserver's list or in the store's.
spec fn spec_place(device: Renewed) -> int {
    match device {
        Renewed::Listed { at, .. } => at as int,
        Renewed::New { at } => at as int,
    }
}

/// What the first devices of the homeserver's list become: each line is what
/// its place gives, every place that gives one has one, and they stand in
/// their order.
proof fn lemma_of_listed(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    upto: int,
)
    requires
        0 <= upto <= listed.len() <= usize::MAX,
    ensures
        ({
            let lines = spec_of_listed(listed, then, now, upto);
            &&& forall|i: int|
                0 <= i < lines.len() ==> {
                    &&& 0 <= spec_place(#[trigger] lines[i]) < upto
                    &&& spec_listed_at(listed, then, now, spec_place(lines[i])) == Some(lines[i])
                }
            &&& forall|i: int, j: int|
                0 <= i < j < lines.len() ==> spec_place(#[trigger] lines[i]) < spec_place(
                    #[trigger] lines[j],
                )
            &&& forall|at: int|
                0 <= at < upto && (#[trigger] spec_listed_at(listed, then, now, at)) is Some
                    ==> lines.contains(spec_listed_at(listed, then, now, at)->0)
        }),
    decreases upto,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if upto > 0 {
        lemma_of_listed(listed, then, now, upto - 1);
    }
}

/// The new devices among the first of the store's, as
/// [`lemma_of_listed`] has the homeserver's.
proof fn lemma_of_new(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    upto: int,
)
    requires
        0 <= upto <= now.len() <= usize::MAX,
    ensures
        ({
            let lines = spec_of_new(listed, then, now, upto);
            &&& forall|i: int|
                0 <= i < lines.len() ==> {
                    &&& 0 <= spec_place(#[trigger] lines[i]) < upto
                    &&& spec_new_at(listed, then, now, spec_place(lines[i])) == Some(lines[i])
                }
            &&& forall|i: int, j: int|
                0 <= i < j < lines.len() ==> spec_place(#[trigger] lines[i]) < spec_place(
                    #[trigger] lines[j],
                )
            &&& forall|at: int|
                0 <= at < upto && (#[trigger] spec_new_at(listed, then, now, at)) is Some
                    ==> lines.contains(spec_new_at(listed, then, now, at)->0)
        }),
    decreases upto,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if upto > 0 {
        lemma_of_new(listed, then, now, upto - 1);
    }
}

/// Each line names a place there is, and takes from the store what PD-16
/// lets it.
proof fn lemma_every_line(listed: Seq<DeviceSeen>, then: Seq<DeviceSeen>, now: Seq<DeviceSeen>)
    requires
        listed.len() <= usize::MAX,
        now.len() <= usize::MAX,
    ensures
        forall|i: int|
            0 <= i < spec_renewed(listed, then, now).len() ==> match #[trigger] spec_renewed(
                listed,
                then,
                now,
            )[i] {
                Renewed::Listed { at, signed, named } => {
                    &&& at < listed.len()
                    &&& signed matches Some(k) ==> k < now.len() && now[k as int].key
                        == listed[at as int].key
                    &&& named is Some ==> named == signed && spec_has(then, listed[at as int].key)
                    &&& signed is Some <==> spec_has(now, listed[at as int].key)
                },
                Renewed::New { at } => at < now.len(),
            },
{
    lemma_of_listed(listed, then, now, listed.len() as int);
    lemma_of_new(listed, then, now, now.len() as int);
    let old = spec_of_listed(listed, then, now, listed.len() as int);
    let new = spec_of_new(listed, then, now, now.len() as int);
    let all = spec_renewed(listed, then, now);
    assert forall|i: int| 0 <= i < all.len() implies match #[trigger] all[i] {
        Renewed::Listed { at, signed, named } => {
            &&& at < listed.len()
            &&& signed matches Some(k) ==> k < now.len() && now[k as int].key
                == listed[at as int].key
            &&& named is Some ==> named == signed && spec_has(then, listed[at as int].key)
            &&& signed is Some <==> spec_has(now, listed[at as int].key)
        },
        Renewed::New { at } => at < now.len(),
    } by {
        if i < old.len() {
            assert(all[i] == old[i]);
            lemma_first(now, listed[spec_place(old[i])].key);
        } else {
            assert(all[i] == new[i - old.len()]);
        }
    }
}

/// Which devices the answer tells of (PD-15).
proof fn lemma_which_devices(listed: Seq<DeviceSeen>, then: Seq<DeviceSeen>, now: Seq<DeviceSeen>)
    requires
        listed.len() <= usize::MAX,
        now.len() <= usize::MAX,
    ensures
        forall|key: u64| #[trigger]
            spec_tells_of(listed, now, spec_renewed(listed, then, now), key) <==> {
                ||| spec_has(listed, key) && !(spec_has(then, key) && !spec_has(now, key))
                ||| spec_has(now, key) && !spec_has(then, key)
            },
{
    lemma_of_listed(listed, then, now, listed.len() as int);
    lemma_of_new(listed, then, now, now.len() as int);
    let old = spec_of_listed(listed, then, now, listed.len() as int);
    let new = spec_of_new(listed, then, now, now.len() as int);
    let all = spec_renewed(listed, then, now);
    assert forall|key: u64| #[trigger]
        spec_tells_of(listed, now, all, key) <==> {
            ||| spec_has(listed, key) && !(spec_has(then, key) && !spec_has(now, key))
            ||| spec_has(now, key) && !spec_has(then, key)
        } by {
        lemma_first(listed, key);
        lemma_first(now, key);
        if spec_has(listed, key) && !(spec_has(then, key) && !spec_has(now, key)) {
            let line = spec_listed_at(listed, then, now, spec_first(listed, key))->0;
            let i = old.index_of(line);
            assert(all[i] == line);
        } else if spec_has(now, key) && !spec_has(then, key) {
            let line = spec_new_at(listed, then, now, spec_first(now, key))->0;
            let i = new.index_of(line);
            assert(all[old.len() + i] == line);
        }
    }
}

/// Where the store heard nothing, every device of the homeserver's list stays,
/// and none is new.
proof fn lemma_nothing_heard(listed: Seq<DeviceSeen>, then: Seq<DeviceSeen>, upto: int, new: int)
    requires
        0 <= upto <= listed.len() <= usize::MAX,
        0 <= new <= then.len(),
    ensures
        spec_of_listed(listed, then, then, upto).len() == upto,
        forall|i: int|
            0 <= i < upto ==> (#[trigger] spec_of_listed(
                listed,
                then,
                then,
                upto,
            )[i] matches Renewed::Listed { at, named, .. } && at == i && named is None),
        spec_of_new(listed, then, then, new).len() == 0,
    decreases upto + new,
{
    if upto > 0 {
        lemma_nothing_heard(listed, then, upto - 1, new);
    } else if new > 0 {
        lemma_nothing_heard(listed, then, upto, new - 1);
    }
}

/// PD-15, PD-16. While the store hears nothing, the list is the homeserver's,
/// in its order, and no name is taken from the store.
pub proof fn lemma_pd15_nothing_heard_nothing_changed(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
)
    requires
        listed.len() <= usize::MAX,
    ensures
        spec_renewed(listed, then, then).len() == listed.len(),
        forall|i: int|
            0 <= i < listed.len() ==> (#[trigger] spec_renewed(
                listed,
                then,
                then,
            )[i] matches Renewed::Listed { at, named, .. } && at == i && named is None),
{
    lemma_nothing_heard(listed, then, listed.len() as int, then.len() as int);
}

/// PD-15. The lines stand in the order of the homeserver's list, and the new
/// ones behind them in the store's, so none stands twice.
pub proof fn lemma_pd15_in_order(
    listed: Seq<DeviceSeen>,
    then: Seq<DeviceSeen>,
    now: Seq<DeviceSeen>,
    i: int,
    j: int,
)
    requires
        listed.len() <= usize::MAX,
        now.len() <= usize::MAX,
        0 <= i < j < spec_renewed(listed, then, now).len(),
    ensures
        match (spec_renewed(listed, then, now)[i], spec_renewed(listed, then, now)[j]) {
            (Renewed::Listed { at: first, .. }, Renewed::Listed { at: second, .. }) => first
                < second,
            (Renewed::New { at: first }, Renewed::New { at: second }) => first < second
                && now[first as int].key != now[second as int].key,
            (Renewed::Listed { .. }, Renewed::New { .. }) => true,
            (Renewed::New { .. }, Renewed::Listed { .. }) => false,
        },
{
    lemma_of_listed(listed, then, now, listed.len() as int);
    lemma_of_new(listed, then, now, now.len() as int);
}

/// PD-15, PD-16. A list in values. The homeserver listed the devices 1 to 5.
/// The store had 1, whose name there is not the homeserver's, 2 and 3, and
/// one, 7, that the homeserver did not list; 4 and 5 have no keys. Since then
/// 2 got another name, 3 was signed out, 4 got its keys, and 6 was signed in.
pub proof fn lemma_pd16_devices_in_values()
    ensures
        ({
            let seen = |key: u64, named: u64| DeviceSeen { key, named };
            let listed = seq![seen(1, 10), seen(2, 20), seen(3, 30), seen(4, 40), seen(5, 50)];
            let then = seq![seen(1, 11), seen(2, 20), seen(3, 30), seen(7, 70)];
            let now = seq![
                seen(6, 60),
                seen(7, 71),
                seen(4, 41),
                seen(2, 22),
                seen(1, 11),
                seen(6, 60),
            ];
            spec_renewed(listed, then, now) == seq![
                Renewed::Listed { at: 0, signed: Some(4), named: None },
                Renewed::Listed { at: 1, signed: Some(3), named: Some(3) },
                Renewed::Listed { at: 3, signed: Some(2), named: None },
                Renewed::Listed { at: 4, signed: None, named: None },
                Renewed::New { at: 0 },
            ]
        }),
{
    let seen = |key: u64, named: u64| DeviceSeen { key, named };
    let listed = seq![seen(1, 10), seen(2, 20), seen(3, 30), seen(4, 40), seen(5, 50)];
    let then = seq![seen(1, 11), seen(2, 20), seen(3, 30), seen(7, 70)];
    let now = seq![seen(6, 60), seen(7, 71), seen(4, 41), seen(2, 22), seen(1, 11), seen(6, 60)];
    // Where each stands in the store's list then, and now.
    lemma_first_is(then, 1, 0);
    lemma_first_is(then, 2, 1);
    lemma_first_is(then, 3, 2);
    lemma_first_is(then, 4, 4);
    lemma_first_is(then, 5, 4);
    lemma_first_is(then, 6, 4);
    lemma_first_is(then, 7, 3);
    lemma_first_is(now, 1, 4);
    lemma_first_is(now, 2, 3);
    lemma_first_is(now, 3, 6);
    lemma_first_is(now, 4, 2);
    lemma_first_is(now, 5, 6);
    lemma_first_is(now, 6, 0);
    lemma_first_is(listed, 6, 5);
    reveal_with_fuel(spec_of_listed, 6);
    reveal_with_fuel(spec_of_new, 7);
}

} // verus!
