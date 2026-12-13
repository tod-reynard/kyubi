// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the Features view (`features::diagnostics`):
//! `features::Open` opens it, and its snapshot lists each account's
//! modules: unresolved before the account's server facts, then with the
//! account-level resolution's reason and the last status word each service
//! reported.

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState};
use kyubi_matrix::account::facts::ServerFactsData;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::{Joined, workspace};
use crate::snapshot::{FeatureRowSnap, ModelSnap};
use crate::views::ViewKind;

/// The focused panel's Features rows, if it is the Features view.
fn rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<Vec<FeatureRowSnap>> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Features { rows }) => Some(rows),
            _ => None,
        }
    })
}

/// The test module's row (`features::tests` links `kyubi_test` into this
/// test binary).
fn test_row(rows: &[FeatureRowSnap]) -> &FeatureRowSnap {
    rows.iter()
        .find(|r| r.module == "kyubi_test")
        .expect("the test module's row")
}

#[gpui::test]
fn the_features_view_shows_each_modules_reason_and_services(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    cx.dispatch_action(crate::features::actions::Open);
    cx.run_until_parked();
    let kind = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_kind(ws.layout.focused_panel())
    });
    assert_eq!(kind, super::super::PanelKind::View(ViewKind::Features));

    let before = rows(&workspace, cx).expect("the Features view's rows");
    let row = test_row(&before);
    assert_eq!(
        (row.account, row.active, row.reason),
        (1, None, "unresolved")
    );
    assert_eq!(row.services, Vec::new());

    workspace.update_in(cx, |ws, _, cx| {
        let handle = ws
            .accounts
            .first()
            .map(|a| Arc::clone(&a.handle))
            .expect("the account");
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(
                ModuleId::new("kyubi_test"),
                Resolution {
                    active: true,
                    tier: ServerTier::Unstable,
                    reason: GateReason::Active(ServerTier::Unstable),
                },
            )],
        );
        ws.features.before_event(
            0,
            "acct-test",
            &handle,
            AccountState::Syncing,
            &AccountEvent::ServiceStatus {
                module: "kyubi_test",
                service: "idle",
                status: "waiting",
            },
            cx,
        );
    });
    cx.run_until_parked();
    let after = rows(&workspace, cx).expect("the Features view's rows");
    let row = test_row(&after);
    assert_eq!(
        (row.account, row.active, row.reason),
        (1, Some(true), "unstable")
    );
    assert_eq!(row.services, vec![("idle", "waiting")]);
}
