// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the Features view (`features::diagnostics`):
//! `features::Open` opens it, and its snapshot lists each account's
//! modules: unresolved before the account's server facts, then with the
//! account-level resolution's reason and the last status word each service
//! reported.

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_feature_api::registry::Modules;
use kyubi_feature_api::{FeatureModule, ModuleId};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState};
use kyubi_matrix::account::facts::{RoomFactsData, ServerFactsData};
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::{Joined, workspace};
use crate::snapshot::{FeatureRowSnap, ModelSnap};
use crate::views::ViewKind;

/// A module whose hooks note what they hear of rooms.
pub(in crate::workspace) mod listener {
    use std::cell::RefCell;

    use gpui::App;
    use kyubi_core::egress::Transport;
    use kyubi_core::gate::Resolution;
    use kyubi_feature_api::gate::{
        DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
    };
    use kyubi_feature_api::hooks::AccountHooks;
    use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo};
    use kyubi_matrix::account::actor::AccountHandle;
    use kyubi_matrix::account::rows::RoomKey;

    thread_local! {
        /// What the hooks heard of rooms on this test's thread: whether the
        /// module is active there now, or `None` for a dropped room.
        pub(super) static HEARD: RefCell<Vec<(RoomKey, Option<bool>)>> =
            const { RefCell::new(Vec::new()) };
    }

    static INFO: ModuleInfo = ModuleInfo {
        title: "Listener",
        description: "A module that notes what its hooks hear.",
        mscs: &[],
        docs: "adding-a-module",
    };

    static GATE: Gate = Gate {
        maturity: Maturity::Accepted,
        server: ServerRequirement::ClientOnly { stable_since: None },
        capability: None,
        transport: TransportNeeds::HttpOnly,
        egress: &[EgressNeed {
            destination: DestinationClass::Homeserver,
            transport: Transport::Tcp,
            switch: None,
        }],
        room: None,
    };

    struct Hooks;

    static HOOKS: Hooks = Hooks;

    impl AccountHooks for Hooks {
        fn on_gate_changed(
            &self,
            _acct: &dyn AccountHandle,
            room: Option<RoomKey>,
            now: Resolution,
            _cx: &mut App,
        ) {
            if let Some(room) = room {
                HEARD.with(|h| h.borrow_mut().push((room, Some(now.active))));
            }
        }

        fn on_room_dropped(&self, _acct: &dyn AccountHandle, room: RoomKey, _cx: &mut App) {
            HEARD.with(|h| h.borrow_mut().push((room, None)));
        }
    }

    /// The module.
    pub(in crate::workspace) struct Listener;

    impl FeatureModule for Listener {
        fn id(&self) -> ModuleId {
            ModuleId::new("kyubi_listener")
        }

        fn info(&self) -> &ModuleInfo {
            &INFO
        }

        fn gate(&self) -> &Gate {
            &GATE
        }

        fn account_hooks(&self) -> Option<&dyn AccountHooks> {
            Some(&HOOKS)
        }
    }
}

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

/// The view never shows a word of services that do not run: one that
/// arrives before the account is resolved, and one that arrives after the
/// gate closed and the module's words went with its services (GT-15;
/// features-and-mscs.md, Background services: "which the Features view
/// shows until the services stop").
#[gpui::test]
fn the_features_view_drops_the_words_of_stopped_services(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    cx.dispatch_action(crate::features::actions::Open);
    cx.run_until_parked();
    let send = |cx: &mut VisualTestContext, event: AccountEvent| {
        workspace.update_in(cx, |ws, _, cx| {
            let handle = ws
                .accounts
                .first()
                .map(|a| Arc::clone(&a.handle))
                .expect("the account");
            let syncing = AccountState::Syncing;
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
            cx.notify();
        });
        cx.run_until_parked();
    };
    let word = |status| AccountEvent::ServiceStatus {
        module: "kyubi_test",
        service: "idle",
        status,
    };
    // The reason the view gives for the test module, and its words.
    let shown = |cx: &mut VisualTestContext| {
        let rows = rows(&workspace, cx).expect("the Features view's rows");
        let row = test_row(&rows);
        (row.reason, row.services.clone())
    };

    send(cx, word("early"));
    assert_eq!(shown(cx), ("unresolved", Vec::new()));

    workspace.update_in(cx, |ws, _, _| {
        ws.features.set_account_resolutions(
            0,
            ServerFactsData::none(NetworkPolicy::Direct),
            vec![(
                ModuleId::new("kyubi_test"),
                Resolution {
                    active: true,
                    tier: ServerTier::Spec,
                    reason: GateReason::Active(ServerTier::Spec),
                },
            )],
        );
    });
    send(cx, word("waiting"));
    assert_eq!(shown(cx), ("spec", vec![("idle", "waiting")]));

    // This window has no settings, so the next evaluation reads the flag as
    // off: the services stop.
    let facts = ServerFactsData::none(NetworkPolicy::Direct);
    send(cx, AccountEvent::ServerFacts(facts));
    assert_eq!(shown(cx), ("flag", Vec::new()));
    send(cx, word("late"));
    assert_eq!(shown(cx), ("flag", Vec::new()));
}

/// An actor's answers for a room count while a timeline panel shows it, in
/// a whole window (GT-17): with no panel they leave no resolution and no
/// hook hears of them; with one the module becomes active there; after the
/// panel closed, the same answers arriving late do nothing more than the
/// drop did; and a panel that shows the room again starts over.
#[gpui::test]
fn a_room_s_answers_count_while_a_panel_shows_it(cx: &mut TestAppContext) {
    use kyubi_core::layout::OpenKind;

    let room = RoomKey(1);
    cx.update(|cx| {
        crate::features::install(
            Modules::freeze([&listener::Listener as &'static dyn FeatureModule]),
            cx,
        );
    });
    let handle: Arc<dyn AccountHandle> = Arc::new(Joined {
        acct: AcctId::new_random(),
        rooms: Vec::new(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let send = |cx: &mut VisualTestContext, event: AccountEvent| {
        workspace.update_in(cx, |ws, _, cx| {
            let handle = ws
                .accounts
                .first()
                .map(|a| Arc::clone(&a.handle))
                .expect("the account");
            let syncing = AccountState::Syncing;
            ws.features
                .before_event(0, "acct-test", &handle, syncing, &event, cx);
        });
    };
    // The room's facts and settings arrive; gives the number of
    // resolutions the room has then, before the next frame, and what the
    // hooks heard by the end of that frame.
    let answer = |cx: &mut VisualTestContext| {
        send(
            cx,
            AccountEvent::RoomFacts {
                room,
                facts: RoomFactsData::default(),
            },
        );
        let flag = (
            "features.kyubi_listener".to_owned(),
            Some(serde_json::Value::Bool(true)),
        );
        send(
            cx,
            AccountEvent::RoomSettings {
                room,
                values: RoomSettingValues(vec![flag]),
                in_thread: RoomSettingValues(Vec::new()),
            },
        );
        let resolved = cx.update(|_, cx| {
            let ws = workspace.read(cx);
            ws.features.resolutions(0, Some(room)).len()
        });
        workspace.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        (resolved, listener::HEARD.with(RefCell::take))
    };
    let show = |cx: &mut VisualTestContext| {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, room, OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
    };
    let facts = ServerFactsData::none(NetworkPolicy::Direct);
    send(cx, AccountEvent::ServerFacts(facts));

    assert_eq!(answer(cx), (0, Vec::new()), "never shown");
    show(cx);
    assert_eq!(answer(cx), (1, vec![(room, Some(true))]), "shown");
    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert_eq!(listener::HEARD.with(RefCell::take), vec![(room, None)]);
    assert_eq!(answer(cx), (0, Vec::new()), "dropped");
    show(cx);
    assert_eq!(answer(cx), (1, vec![(room, Some(true))]), "shown again");
}
