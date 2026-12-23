// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The test of the pooled row's confirmation setting that does not come
//! from the specification (KS-41, [D77](../../../docs/architecture.md#decision-records)),
//! written by neither Verus role: `kyubi_core::key_pool::asks_first` over
//! every action, both provenances and every read of `key_pool.confirm`,
//! against the owner's answer to Q138 written here as code. Each expected
//! value cites the design sentence it comes from: D46, D56, the answer to
//! Q138 in open-questions.md and accounts-and-crypto.md's "Acting on a
//! pooled message". The actor's part (a pin, an unpin, a report and a reply
//! that go out unconfirmed under `allow`) waits until the actor reads the
//! setting, which is held on Q284.

use std::iter::successors;

use kyubi_core::key_pool::{ConfirmRead, PoolConfirm, Provenance, RowAction, asks_first};

/// The action after `action` in the test's list. A match with no
/// wildcard, so that an action added to the core fails to build here until
/// the list takes it.
fn next_action(action: RowAction) -> Option<RowAction> {
    match action {
        RowAction::Reply => Some(RowAction::Quote),
        RowAction::Quote => Some(RowAction::React),
        RowAction::React => Some(RowAction::Forward),
        RowAction::Forward => Some(RowAction::ReadReceipt),
        RowAction::ReadReceipt => Some(RowAction::Pin),
        RowAction::Pin => Some(RowAction::Unpin),
        RowAction::Unpin => Some(RowAction::Report),
        RowAction::Report => Some(RowAction::Delete),
        RowAction::Delete => None,
    }
}

/// The provenance after `row`, the same way.
fn next_row(row: Provenance) -> Option<Provenance> {
    match row {
        Provenance::Own => Some(Provenance::Pooled),
        Provenance::Pooled => None,
    }
}

/// The read after `confirm`, the same way: each value read, a failed read
/// and nothing read.
fn next_read(confirm: ConfirmRead) -> Option<ConfirmRead> {
    match confirm {
        ConfirmRead::Value(PoolConfirm::Ask) => Some(ConfirmRead::Value(PoolConfirm::Allow)),
        ConfirmRead::Value(PoolConfirm::Allow) => Some(ConfirmRead::Failed),
        ConfirmRead::Failed => Some(ConfirmRead::Unresolved),
        ConfirmRead::Unresolved => None,
    }
}

fn actions() -> Vec<RowAction> {
    successors(Some(RowAction::Reply), |a| next_action(*a)).collect()
}

fn rows() -> Vec<Provenance> {
    successors(Some(Provenance::Own), |r| next_row(*r)).collect()
}

fn reads() -> Vec<ConfirmRead> {
    successors(Some(ConfirmRead::Value(PoolConfirm::Ask)), |c| {
        next_read(*c)
    })
    .collect()
}

/// Whether the owner's decisions have this action on a pooled row ask
/// first under `ask`.
#[expect(
    clippy::match_same_arms,
    reason = "each arm cites the design sentence its answer comes from"
)]
fn asks_under_ask(action: RowAction) -> bool {
    match action {
        // D46: "Replying to, quoting or reacting to a message that was
        // decrypted with another account's keys asks for confirmation each
        // time."
        RowAction::Reply | RowAction::Quote | RowAction::React => true,
        // accounts-and-crypto.md, "Acting on a pooled message": "Forwarding
        // a pooled message from R's context is also an action on its
        // content and asks the same confirmation" (proposed beyond D46).
        RowAction::Forward => true,
        // D56: "Pinning or reporting a pooled row asks first."
        RowAction::Pin | RowAction::Report => true,
        // The answer to Q138 (2026-12-12): unpinning a pooled row, and
        // reporting its sender, "both keep asking". A report of the sender
        // from the row is the core's `Report`.
        RowAction::Unpin => true,
        // D250: "For a message read with another account's key the same
        // dialog carries that warning (D46)".
        RowAction::Delete => true,
        // D46: "Read receipts are unaffected, since an account sends them
        // for messages it cannot read anyway."
        RowAction::ReadReceipt => false,
    }
}

/// The answer to Q138 as code: whether an action on a row asks first.
#[expect(
    clippy::match_same_arms,
    reason = "each arm cites the design sentence its answer comes from"
)]
fn owner_asks(action: RowAction, row: Provenance, confirm: ConfirmRead) -> bool {
    let pooled = match row {
        // accounts-and-crypto.md: "An action on a row R decrypted itself
        // never asks."
        Provenance::Own => false,
        Provenance::Pooled => true,
    };
    let setting_asks = match confirm {
        // Q138: `key_pool.confirm` "(`ask` by default, or `allow`) decides
        // whether acting on a pooled row asks first".
        ConfirmRead::Value(PoolConfirm::Ask) => true,
        // Q138: "Under `allow` `needs_confirmation` answers no and the
        // action goes ahead under its permit as after a confirmation."
        ConfirmRead::Value(PoolConfirm::Allow) => false,
        // accounts-and-crypto.md: "a value that cannot be read asks".
        ConfirmRead::Failed => true,
        // TODO.md's item for the answers of D80: "that a failed or absent
        // read asks rests on none" of Q284's readings; nothing read is the
        // safe end, `ask`, the setting's default.
        ConfirmRead::Unresolved => true,
    };
    pooled && asks_under_ask(action) && setting_asks
}

/// KS-41 against Q138's answer: every action, both provenances and every
/// read, 72 cases, of which the 24 on a pooled row, for an action that
/// asks, under a read that is not `allow` ask first.
#[test]
fn ks41_asks_first_over_every_action_row_and_read() {
    let (actions, rows, reads) = (actions(), rows(), reads());
    assert_eq!((actions.len(), rows.len(), reads.len()), (9, 2, 4));
    let mut asked = 0_u32;
    for &action in &actions {
        for &row in &rows {
            for &confirm in &reads {
                let expected = owner_asks(action, row, confirm);
                assert_eq!(
                    asks_first(action, row, confirm),
                    expected,
                    "{action:?} on a row {row:?}, `key_pool.confirm` read as {confirm:?}"
                );
                asked += u32::from(expected);
            }
        }
    }
    assert_eq!(asked, 24);
}

/// Q138: under `allow` the two actions the question was about, an unpin
/// and a report, go ahead on a pooled row without a dialog, as do the
/// actions D46 and D56 name; under `ask`, a failed read and nothing read
/// each of them asks.
#[test]
fn ks41_allow_takes_the_dialog_away_from_every_action_on_a_pooled_row() {
    let allow = ConfirmRead::Value(PoolConfirm::Allow);
    for action in actions() {
        assert!(
            !asks_first(action, Provenance::Pooled, allow),
            "{action:?} under `allow`"
        );
    }
    for confirm in [
        ConfirmRead::Value(PoolConfirm::Ask),
        ConfirmRead::Failed,
        ConfirmRead::Unresolved,
    ] {
        for action in [RowAction::Unpin, RowAction::Report, RowAction::Pin] {
            assert!(
                asks_first(action, Provenance::Pooled, confirm),
                "{action:?} under {confirm:?}"
            );
        }
    }
}
