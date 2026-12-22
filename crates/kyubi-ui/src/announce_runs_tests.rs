// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of two decisions of `kyubi_core::announce` (component 34 of
//! verification.md): which rows are newly failed sends (AN-10) and when a
//! Tor connection is lost (AN-11). They are kept in the shell that consumes
//! them because the verified core holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! Every short run is listed and compared with a rule written here from the
//! design's words, never from the specification (D77): "Live regions" of
//! ui-and-keyboard.md, the item in TODO.md, and Q315 and Q317 of
//! open-questions.md. The runs the item names follow one by one.

use std::collections::{HashMap, HashSet};

use kyubi_core::account_state::AccountState;
use kyubi_core::announce::{RowOrigin, SendRow, TorWatch, newly_failed};
use kyubi_core::egress::NetworkPolicy;

const NONE: [usize; 0] = [];

/// Every value of a type, from a function that names the one after each.
/// Such a function matches without a wildcard, so a new variant does not
/// compile until it is given a place.
fn every<T: Copy>(first: T, after: fn(T) -> Option<T>) -> Vec<T> {
    std::iter::successors(Some(first), |&value| after(value)).collect()
}

/// Every run of up to `longest` of the values, the empty one first.
fn runs<T: Copy>(values: &[T], longest: usize) -> Vec<Vec<T>> {
    let mut all = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..longest {
        last = last
            .iter()
            .flat_map(|run| {
                values.iter().map(move |&value| {
                    let mut longer = run.clone();
                    longer.push(value);
                    longer
                })
            })
            .collect();
        all.extend(last.iter().cloned());
    }
    all
}

fn origin_after(origin: RowOrigin) -> Option<RowOrigin> {
    match origin {
        RowOrigin::Remote => Some(RowOrigin::Sending),
        RowOrigin::Sending => Some(RowOrigin::Sent),
        RowOrigin::Sent => Some(RowOrigin::Failed),
        RowOrigin::Failed => None,
    }
}

fn policy_after(policy: NetworkPolicy) -> Option<NetworkPolicy> {
    match policy {
        NetworkPolicy::Tor => Some(NetworkPolicy::TorExternal),
        NetworkPolicy::TorExternal => Some(NetworkPolicy::Proxy),
        NetworkPolicy::Proxy => Some(NetworkPolicy::Direct),
        NetworkPolicy::Direct => None,
    }
}

fn state_after(state: AccountState) -> Option<AccountState> {
    match state {
        AccountState::Locked => Some(AccountState::Starting),
        AccountState::Starting => Some(AccountState::WaitingForTor),
        AccountState::WaitingForTor => Some(AccountState::Syncing),
        AccountState::Syncing => Some(AccountState::Offline),
        AccountState::Offline => Some(AccountState::Error),
        AccountState::Error => Some(AccountState::Paused),
        AccountState::Paused => Some(AccountState::Unsupported),
        AccountState::Unsupported => Some(AccountState::SoftLoggedOut),
        AccountState::SoftLoggedOut => Some(AccountState::SignedOut),
        AccountState::SignedOut => Some(AccountState::Stopped),
        AccountState::Stopped => None,
    }
}

fn row(key: u64, origin: RowOrigin) -> SendRow {
    SendRow { key, origin }
}

/// The rule of AN-10, as a walk. A message is heard when it fails to send
/// and not again while it stays failed: a carried row is heard when it is
/// failed, its key was last seen as something else, and the batch has not
/// heard the key yet. A key never seen before has not failed in this batch.
fn failures(held: &[SendRow], carried: &[SendRow]) -> Vec<usize> {
    let mut last: HashMap<u64, RowOrigin> = held.iter().map(|row| (row.key, row.origin)).collect();
    let mut heard_keys = HashSet::new();
    let mut places = Vec::new();
    for (place, row) in carried.iter().enumerate() {
        let before = last.insert(row.key, row.origin);
        let fails =
            row.origin == RowOrigin::Failed && before.is_some_and(|was| was != RowOrigin::Failed);
        if fails && heard_keys.insert(row.key) {
            places.push(place);
        }
    }
    places
}

/// The rule of AN-11, as a search back from each `WaitingForTor`. Only a
/// `tor` account's loss is heard (Q315, 2). The state is a loss when the
/// account synced before it with nothing but `Offline` or `Error` between
/// (Q315, 1). An earlier `WaitingForTor` is the same outage, or a start
/// that has not synced yet. Any other state is a pause, a stop, a lock, a
/// sign-out, a new start or a refused server, and makes it silent.
fn losses(policy: NetworkPolicy, states: &[AccountState]) -> Vec<usize> {
    if policy != NetworkPolicy::Tor {
        return Vec::new();
    }
    (0..states.len())
        .filter(|&place| {
            states[place] == AccountState::WaitingForTor
                && states[..place]
                    .iter()
                    .rev()
                    .find(|state| !matches!(state, AccountState::Offline | AccountState::Error))
                    .is_some_and(|&state| state == AccountState::Syncing)
        })
        .collect()
}

/// The places of a run at which a new watch says the connection is lost,
/// stepped as the window's announcer steps it.
fn heard_losses(policy: NetworkPolicy, states: &[AccountState]) -> Vec<usize> {
    let mut watch = TorWatch::unconnected();
    let mut places = Vec::new();
    for (place, &state) in states.iter().enumerate() {
        let stepped = watch.step(policy, state);
        watch = stepped.watch;
        if stepped.lost {
            places.push(place);
        }
    }
    places
}

/// Every list of up to two held rows and up to three carried rows, over two
/// keys and the four send states. A held list names a key once: it is a
/// timeline's rows, and a row's key is its identity in it.
#[test]
fn an10_every_short_batch_is_heard_as_the_walk_hears_it() {
    let origins = every(RowOrigin::Remote, origin_after);
    let rows: Vec<SendRow> = [1, 2]
        .into_iter()
        .flat_map(|key| origins.iter().map(move |&origin| row(key, origin)))
        .collect();
    let batches = runs(&rows, 3);
    let mut cases = 0;
    let once = |held: &Vec<SendRow>| held.len() < 2 || held[0].key != held[1].key;
    for held in runs(&rows, 2).into_iter().filter(once) {
        for carried in &batches {
            let show = |rows: &[SendRow]| -> Vec<_> {
                rows.iter().map(|row| (row.key, row.origin)).collect()
            };
            assert_eq!(
                newly_failed(&held, carried),
                failures(&held, carried),
                "held {:?}, carried {:?}",
                show(&held),
                show(carried)
            );
            cases += 1;
        }
    }
    // 1 + 8 + 32 held lists, each with 1 + 8 + 64 + 512 batches.
    assert_eq!(cases, 41 * 585);
}

/// A send that fails is heard, from each state it can be held in.
#[test]
fn an10_a_send_that_fails_is_heard() {
    for before in [RowOrigin::Sending, RowOrigin::Sent, RowOrigin::Remote] {
        assert_eq!(
            newly_failed(&[row(1, before)], &[row(1, RowOrigin::Failed)]),
            [0],
            "{before:?}"
        );
    }
    // Two messages that fail in one batch are two failures.
    assert_eq!(
        newly_failed(
            &[row(1, RowOrigin::Sending), row(2, RowOrigin::Sending)],
            &[row(2, RowOrigin::Failed), row(1, RowOrigin::Failed)]
        ),
        [0, 1]
    );
}

/// A row that was failed already is not heard when it is drawn again.
#[test]
fn an10_a_failed_row_redrawn_is_not_heard() {
    let failed = row(1, RowOrigin::Failed);
    assert_eq!(newly_failed(&[failed], &[failed]), NONE);
    assert_eq!(newly_failed(&[failed], &[failed, failed]), NONE);
}

/// A first load that brings a failed echo from an earlier run is silent.
#[test]
fn an10_a_first_load_with_a_failed_echo_is_not_heard() {
    assert_eq!(
        newly_failed(&[], &[row(1, RowOrigin::Remote), row(2, RowOrigin::Failed)]),
        NONE
    );
}

/// A rebuilt timeline gives its rows new keys, and its failed echo is not
/// heard under the new one.
#[test]
fn an10_a_rebuilt_timelines_new_keys_are_not_heard() {
    assert_eq!(
        newly_failed(
            &[row(1, RowOrigin::Remote), row(2, RowOrigin::Failed)],
            &[row(3, RowOrigin::Remote), row(4, RowOrigin::Failed)]
        ),
        NONE
    );
}

/// An echo that arrives and fails in one batch is heard where it fails.
#[test]
fn an10_an_echo_that_arrives_and_fails_in_one_batch_is_heard() {
    assert_eq!(
        newly_failed(
            &[],
            &[row(1, RowOrigin::Sending), row(1, RowOrigin::Failed)]
        ),
        [1]
    );
}

/// The two corners of Q317 as they are built. A row that fails, is sent
/// again and fails again within one batch is heard once. A row held as
/// failed that a batch carries as sending and then as failed is heard.
#[test]
fn an10_the_two_corners_of_q317() {
    let sending = row(1, RowOrigin::Sending);
    let failed = row(1, RowOrigin::Failed);
    assert_eq!(newly_failed(&[sending], &[failed, sending, failed]), [0]);
    assert_eq!(newly_failed(&[failed], &[sending, failed]), [1]);
}

/// Every network policy with every run of up to four account states.
#[test]
fn an11_every_short_run_is_heard_as_the_search_back_hears_it() {
    let states = every(AccountState::Locked, state_after);
    let all = runs(&states, 4);
    let mut cases = 0;
    for policy in every(NetworkPolicy::Tor, policy_after) {
        for run in &all {
            assert_eq!(
                heard_losses(policy, run),
                losses(policy, run),
                "{policy:?}, {run:?}"
            );
            cases += 1;
        }
    }
    // 4 policies, each with 1 + 11 + 121 + 1331 + 14641 runs.
    assert_eq!(cases, 4 * 16_105);
}

/// A sync that stops for the lost bridge is heard, at once or when it
/// reports its error first.
#[test]
fn an11_a_sync_that_reports_its_error_first_is_heard() {
    use AccountState::{Error, Offline, Syncing, WaitingForTor};
    let tor = NetworkPolicy::Tor;
    assert_eq!(heard_losses(tor, &[Syncing, WaitingForTor]), [1]);
    assert_eq!(heard_losses(tor, &[Syncing, Error, WaitingForTor]), [2]);
    assert_eq!(heard_losses(tor, &[Syncing, Offline, WaitingForTor]), [2]);
}

/// A restored account that starts into waiting has lost nothing, and
/// nothing is said when its bridge is ready.
#[test]
fn an11_a_restore_into_waiting_is_not_heard() {
    use AccountState::{Starting, Syncing, WaitingForTor};
    let tor = NetworkPolicy::Tor;
    assert_eq!(heard_losses(tor, &[WaitingForTor]), NONE);
    assert_eq!(heard_losses(tor, &[Starting, WaitingForTor, Syncing]), NONE);
}

/// An account that synced, was paused and resumes into waiting has lost
/// nothing. Nor has one that was stopped, locked, signed out or started
/// anew.
#[test]
fn an11_a_pause_and_a_resume_are_not_heard() {
    use AccountState::{Locked, Paused, SignedOut, Starting, Stopped, Syncing, WaitingForTor};
    let tor = NetworkPolicy::Tor;
    for between in [Paused, Stopped, Locked, SignedOut, Starting] {
        assert_eq!(
            heard_losses(tor, &[Syncing, between, WaitingForTor]),
            NONE,
            "{between:?}"
        );
        assert_eq!(
            heard_losses(tor, &[Syncing, between, Starting, WaitingForTor]),
            NONE,
            "{between:?}"
        );
    }
}

/// A state told twice changes nothing: the loss is heard once.
#[test]
fn an11_a_state_told_twice_is_heard_once() {
    use AccountState::{Syncing, WaitingForTor};
    assert_eq!(
        heard_losses(
            NetworkPolicy::Tor,
            &[Syncing, Syncing, WaitingForTor, WaitingForTor]
        ),
        [2]
    );
}

/// Two outages with a sync between them are heard one by one. Without a
/// sync between them they are one outage.
#[test]
fn an11_two_outages_with_a_sync_between_are_both_heard() {
    use AccountState::{Offline, Starting, Syncing, WaitingForTor};
    let tor = NetworkPolicy::Tor;
    assert_eq!(
        heard_losses(tor, &[Syncing, WaitingForTor, Syncing, WaitingForTor]),
        [1, 3]
    );
    // A ready bridge leads to a new start before the sync (Q192).
    assert_eq!(
        heard_losses(
            tor,
            &[Syncing, WaitingForTor, Starting, Syncing, WaitingForTor]
        ),
        [1, 4]
    );
    assert_eq!(
        heard_losses(tor, &[Syncing, WaitingForTor, Offline, WaitingForTor]),
        [1]
    );
}

/// Only a `tor` account's loss is heard.
#[test]
fn an11_no_other_policy_is_heard() {
    use AccountState::{Syncing, WaitingForTor};
    for policy in [
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ] {
        assert_eq!(
            heard_losses(policy, &[Syncing, WaitingForTor]),
            NONE,
            "{policy:?}"
        );
    }
}
