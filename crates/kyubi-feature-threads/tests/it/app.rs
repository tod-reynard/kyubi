// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The module inside GPUI: every default binding builds against the
//! registered actions and parses, so none is dropped into
//! `BindingFailures` at startup; and the account hook carries the
//! module's account-level resolution to the actor, and nothing for a room.

use std::sync::Mutex;

use gpui::TestAppContext;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::FeatureModule as _;
use kyubi_feature_threads::Threads;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::ThreadCommand;
use kyubi_matrix::storage::AcctId;

#[gpui::test]
fn every_default_binding_loads(cx: &mut TestAppContext) {
    cx.update(|cx| {
        for spec in Threads.keybindings() {
            if let Err(e) = spec.load(cx) {
                unreachable!("{} in {} did not load: {e}", spec.keystrokes, spec.context);
            }
        }
    });
}

/// An account that records the hide values it is sent.
#[derive(Default)]
struct FakeAccount {
    hides: Mutex<Vec<bool>>,
}

impl AccountHandle for FakeAccount {
    fn acct(&self) -> AcctId {
        AcctId::new_random()
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Threads(ThreadCommand::HideThreaded { hide }) = command
            && let Ok(mut hides) = self.hides.lock()
        {
            hides.push(hide);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn resolution(active: bool) -> Resolution {
    Resolution {
        active,
        tier: ServerTier::Spec,
        reason: if active {
            GateReason::Active(ServerTier::Spec)
        } else {
            GateReason::Flag
        },
    }
}

#[gpui::test]
fn the_hook_hides_thread_replies_where_the_account_is_active(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    cx.update(|cx| {
        let hooks = Threads.account_hooks().expect("the module has hooks");
        hooks.on_gate_changed(&account, None, resolution(true), cx);
        hooks.on_gate_changed(&account, Some(RoomKey(7)), resolution(false), cx);
        hooks.on_gate_changed(&account, None, resolution(false), cx);
    });
    let hides = account
        .hides
        .lock()
        .map_or_else(|_| Vec::new(), |h| h.clone());
    assert_eq!(hides, [true, false], "the account level only, in order");
}
