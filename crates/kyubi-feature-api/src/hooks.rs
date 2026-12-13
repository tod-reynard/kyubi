// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Account lifecycle hooks and background services
//! ([features-and-mscs.md, Account lifecycle hooks](../../../docs/features-and-mscs.md#account-lifecycle-hooks);
//! [Background services](../../../docs/features-and-mscs.md#background-services)).
//!
//! Hooks run on the main thread and never block: async work goes through
//! `AccountHandle` commands or a service. Services run on tokio, owned by
//! the account actor, while the module's account-level resolution is
//! active; the actor's [`ServiceCtx`] carries the account's client, the
//! stop signal and the status sender.

use kyubi_core::gate::Resolution;
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

pub use kyubi_matrix::account::services::{ServiceCtx, ServiceFn, ServiceFuture};

/// Per-account callbacks. Every method has an empty default.
pub trait AccountHooks: Send + Sync {
    /// After session restore, the first gate resolution and the first
    /// sync response.
    fn on_ready(&self, _acct: &dyn AccountHandle, _cx: &mut gpui::App) {}

    /// The module's resolution changed for the account (`room` is `None`)
    /// or for one of its rooms seen by a panel.
    fn on_gate_changed(
        &self,
        _acct: &dyn AccountHandle,
        _room: Option<RoomKey>,
        _now: Resolution,
        _cx: &mut gpui::App,
    ) {
    }

    /// The gate dropped the module's resolution for `room`, which no panel
    /// shows any more: until a panel shows it again the module has no
    /// answer for the room, only the account's.
    fn on_room_dropped(&self, _acct: &dyn AccountHandle, _room: RoomKey, _cx: &mut gpui::App) {}

    /// After logout or removal. A module deletes its own files under
    /// `accounts/<acct-id>/` here.
    fn on_removed(&self, _acct: AcctId, _cx: &mut gpui::App) {}
}

/// One long-running per-account task of a module.
#[derive(Clone, Copy, Debug)]
pub struct ServiceSpec {
    /// Its name, unique within the module; it appears in status events.
    pub name: &'static str,
    /// Its entry point.
    pub run: ServiceFn,
}
