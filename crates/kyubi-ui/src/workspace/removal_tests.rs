// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the account manager's removal dialog and of what the
//! window does for a removal's `ClosePanels` step and at its end
//! (`removal.rs`), against fake actors. The run between them, through
//! `kyubi-matrix`'s effects and the core's `Removals`, is tested in
//! `kyubi-matrix`'s `tests/removal_effects.rs`; these tests install no
//! account manager, so a confirmed dialog is refused at the core's door.

use std::sync::{Arc, Mutex};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::layout::{Axis, OpenKind, Side};
use kyubi_core::storage::{RemovalFacts, RemovalKind, RemovalStep, Removals};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::removal::KeyLossFacts;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;

use super::account_manager::manager_actions as manager;
use super::removal::{RemovalSnap, removal_actions as removal};
use super::view_tests::{click, workspace_of};
use super::{PanelKind, Workspace};
use crate::snapshot::ModelSnap;

/// An actor that answers the key-loss read with `facts` and counts the
/// reads.
struct Reading {
    acct: AcctId,
    facts: KeyLossFacts,
    reads: Arc<Mutex<usize>>,
}

impl AccountHandle for Reading {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::ReadKeyLoss { done } = command {
            if let Ok(mut reads) = self.reads.lock() {
                *reads += 1;
            }
            let _answered = done.send(self.facts);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn reading(facts: KeyLossFacts) -> (Arc<dyn AccountHandle>, Arc<Mutex<usize>>) {
    let reads = Arc::new(Mutex::new(0));
    let handle: Arc<dyn AccountHandle> = Arc::new(Reading {
        acct: AcctId::new_random(),
        facts,
        reads: Arc::clone(&reads),
    });
    (handle, reads)
}

/// The focused account manager's removal dialog in the snapshot.
fn removal_snap(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<RemovalSnap> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.removal,
            _ => None,
        }
    })
}

fn open_manager(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
    });
    cx.run_until_parked();
}

/// `account_manager::RemoveAccount` opens the dialog for the selected
/// account only; `Confirm` has the account's own actor, and no other,
/// read the key-loss facts, and with no account manager in the build the
/// core is never asked and the dialog waits again; the rename dialog does
/// not open over it; `Cancel` closes it; `ForgetAccount` opens it for
/// "Forget locally", which reads nothing.
#[gpui::test]
fn the_removal_dialog_asks_through_the_selected_account_alone(cx: &mut TestAppContext) {
    let last = KeyLossFacts {
        last_device: Some(true),
        recovery_set_up: Some(false),
        only_here: false,
    };
    let (a, a_reads) = reading(last);
    let (b, b_reads) = reading(last);
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    open_manager(&workspace, cx);

    cx.dispatch_action(manager::RemoveAccount);
    cx.run_until_parked();
    assert_eq!(removal_snap(&workspace, cx), None, "no account is selected");

    cx.dispatch_action(manager::Select { account: 2 });
    cx.dispatch_action(manager::RemoveAccount);
    cx.run_until_parked();
    let opened = removal_snap(&workspace, cx).expect("the dialog is open");
    assert_eq!(
        (opened.account, opened.kind, opened.stage),
        (2, "remove", "confirm")
    );

    // The key-loss answer is taken only where it was asked.
    cx.dispatch_action(removal::ConfirmKeyLoss);
    cx.run_until_parked();
    assert_eq!(*b_reads.lock().unwrap(), 0, "nothing was read");

    cx.dispatch_action(removal::Confirm);
    cx.run_until_parked();
    assert_eq!(*b_reads.lock().unwrap(), 1, "the selected account read");
    assert_eq!(
        *a_reads.lock().unwrap(),
        0,
        "the other account read nothing"
    );
    let refused = removal_snap(&workspace, cx).expect("the dialog stays");
    assert_eq!(refused.stage, "confirm");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(
        status.as_deref(),
        Some("Refused: no account manager in this build")
    );

    cx.dispatch_action(manager::RenameDevice);
    cx.run_until_parked();
    let renaming = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.renaming(ws.layout.focused_panel().raw())
    });
    assert!(!renaming, "the rename dialog does not open over it");

    cx.dispatch_action(removal::Cancel);
    cx.run_until_parked();
    assert_eq!(removal_snap(&workspace, cx), None, "cancel closes it");

    cx.dispatch_action(manager::ForgetAccount);
    cx.run_until_parked();
    assert_eq!(
        removal_snap(&workspace, cx).map(|s| s.kind),
        Some("forget_locally")
    );
    cx.dispatch_action(removal::Confirm);
    cx.run_until_parked();
    assert_eq!(*b_reads.lock().unwrap(), 1, "forgetting reads nothing");
}

/// Every account removed through a module's hook, in order.
static REMOVED: Mutex<Vec<AcctId>> = Mutex::new(Vec::new());

/// A feature module that records `on_removed`.
mod hooked {
    use kyubi_core::egress::Transport;
    use kyubi_feature_api::gate::{
        DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
    };
    use kyubi_feature_api::hooks::AccountHooks;
    use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo};
    use kyubi_matrix::storage::AcctId;

    static INFO: ModuleInfo = ModuleInfo {
        title: "Hooked",
        description: "A module the removal test registers.",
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

    pub(super) struct Hooked(pub(super) &'static str);

    impl FeatureModule for Hooked {
        fn id(&self) -> ModuleId {
            ModuleId::new(self.0)
        }

        fn info(&self) -> &ModuleInfo {
            &INFO
        }

        fn gate(&self) -> &Gate {
            &GATE
        }

        fn account_hooks(&self) -> Option<&dyn AccountHooks> {
            Some(self)
        }
    }

    impl AccountHooks for Hooked {
        fn on_removed(&self, acct: AcctId, _cx: &mut gpui::App) {
            if let Ok(mut removed) = super::REMOVED.lock() {
                removed.push(acct);
            }
        }
    }

    pub(super) static FIRST: Hooked = Hooked("kyubi_hooked_one");
    pub(super) static SECOND: Hooked = Hooked("kyubi_hooked_two");
}

/// `ClosePanels` closes the panels of the ticket's account alone (LT-32)
/// and refuses a ticket for another step. The end of the run marks the
/// account removed: its `acct:<n>` stays its own with the state
/// `removed`, the other account keeps its index, the rail, the
/// navigator and the account manager pass over it, and every module's
/// `on_removed` runs once for it.
#[gpui::test]
fn a_removed_account_leaves_its_slot_and_every_module_hears_once(cx: &mut TestAppContext) {
    use kyubi_feature_api::FeatureModule;
    use kyubi_feature_api::registry::Modules;

    // A run of this test that went before (`ITERATIONS`) heard its own.
    REMOVED.lock().unwrap().clear();
    cx.update(|cx| {
        crate::features::install(
            Modules::freeze([
                &hooked::FIRST as &'static dyn FeatureModule,
                &hooked::SECOND as &'static dyn FeatureModule,
            ]),
            cx,
        );
    });
    let (a, _) = reading(KeyLossFacts::default());
    let (b, _) = reading(KeyLossFacts::default());
    let a_acct = a.acct();
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        ws.open_room(
            1,
            RoomKey(1),
            OpenKind::Beside(Axis::Horizontal, Side::After),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let timelines = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let mut accounts: Vec<usize> = ws
                .layout
                .panels()
                .iter()
                .filter_map(|p| match ws.panel_kind(*p) {
                    PanelKind::Timeline(account, _) => Some(account),
                    _ => None,
                })
                .collect();
            accounts.sort_unstable();
            accounts
        })
    };
    assert_eq!(timelines(cx), vec![0, 1]);

    let core = kyubi_core::key_pool::AcctId::new(a_acct.as_u128());
    let mut removals = Removals::idle();
    let sign_out = removals
        .begin(
            core,
            RemovalFacts {
                kind: RemovalKind::Remove,
                last_device: Some(false),
                recovery_set_up: Some(true),
                only_here: false,
                key_loss_confirmed: false,
                keep_settings: false,
            },
        )
        .expect("remove begins");
    assert_eq!(sign_out.step(), RemovalStep::SignOut);
    let refused = workspace.update_in(cx, |ws, window, cx| {
        ws.close_panels_of(&sign_out, window, cx)
    });
    assert!(!refused, "a ticket for another step closes nothing");
    assert_eq!(timelines(cx), vec![0, 1]);
    let kyubi_core::storage::RemovalNext::Do(close) = removals.done(sign_out, true) else {
        panic!("the panels come next")
    };
    let closed = workspace.update_in(cx, |ws, window, cx| ws.close_panels_of(&close, window, cx));
    assert!(closed, "the edit was made");
    let leaving = workspace.update(cx, |ws, _| ws.removal.leaving.clone());
    assert_eq!(leaving, [0], "its settings have no tab from here on");
    assert_eq!(
        timelines(cx),
        vec![1],
        "only the account's own panel closed"
    );
    let _ended = removals.done(close, false);

    workspace.update_in(cx, |ws, window, cx| {
        ws.open_view(crate::views::ViewKind::AccountManager, window, cx);
        ws.account_removed(0, cx);
    });
    cx.run_until_parked();
    let (accounts, nav) = cx.update(|_, cx| {
        let snap = workspace.read(cx).snapshot(cx);
        let accounts: Vec<(usize, &'static str)> =
            snap.accounts.iter().map(|a| (a.index, a.state)).collect();
        (accounts, workspace.read(cx).nav.account)
    });
    assert_eq!(accounts, vec![(1, "removed"), (2, "syncing")]);
    assert_eq!(nav, 1, "the navigator browses the account that is left");
    assert_eq!(
        REMOVED.lock().unwrap().clone(),
        vec![a_acct, a_acct],
        "each module heard once, for the removed account"
    );

    cx.dispatch_action(manager::Select { account: 1 });
    cx.dispatch_action(manager::SelectNext);
    cx.run_until_parked();
    let selected = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::AccountManager(manager)) => manager.selected,
            _ => None,
        }
    });
    assert_eq!(selected, Some(2), "the manager passes over the removed one");
}

/// The end of a removal: the settings store forgets the removed account
/// (`forget_account`), so its context resolves nothing, and the other
/// account's context stays.
#[gpui::test]
fn a_removed_account_leaves_the_settings_store(cx: &mut TestAppContext) {
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{AccountInfo, Context, Options, Place, Settings, SettingsError};

    let (a, _) = reading(KeyLossFacts::default());
    let (b, _) = reading(KeyLossFacts::default());
    let (a_name, b_name) = (a.acct().to_string(), b.acct().to_string());
    let dir = std::env::temp_dir().join(format!("kyubi-removal-settings-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    let mut settings = Settings::load(Options {
        config: dir.clone(),
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    for name in [&a_name, &b_name] {
        settings.set_account(
            name,
            AccountInfo {
                profile: "default".to_owned(),
                network: kyubi_core::egress::NetworkPolicy::Direct,
            },
        );
    }
    cx.update(|cx| cx.set_global(crate::settings::SettingsGlobal(settings)));
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    workspace.update_in(cx, |ws, _window, cx| ws.account_removed(0, cx));
    cx.run_until_parked();
    let (gone, kept) = cx.update(|_, cx| {
        let settings = &cx.global::<crate::settings::SettingsGlobal>().0;
        let removed = Context::Account {
            account: &a_name,
            place: Place::Account,
        };
        let other = Context::Account {
            account: &b_name,
            place: Place::Account,
        };
        (
            matches!(settings.stack(&removed), Err(SettingsError::UnknownAccount)),
            settings.stack(&other).is_ok(),
        )
    });
    let _clean = std::fs::remove_dir_all(&dir);
    assert!(gone, "the removed account's context resolves nothing");
    assert!(kept, "the other account's context stays");
    let status = cx.update(|_, cx| workspace.read(cx).status.clone());
    assert_eq!(
        status, None,
        "the markers are read again for the live accounts alone, without a failed read"
    );
}

/// An actor that counts the recovery setups it is asked for.
struct Recovering {
    acct: AcctId,
    setups: Arc<Mutex<usize>>,
}

impl AccountHandle for Recovering {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::EnableRecovery { .. } = command
            && let Ok(mut setups) = self.setups.lock()
        {
            *setups += 1;
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn recovering() -> (Arc<dyn AccountHandle>, Arc<Mutex<usize>>) {
    let setups = Arc::new(Mutex::new(0));
    let handle: Arc<dyn AccountHandle> = Arc::new(Recovering {
        acct: AcctId::new_random(),
        setups: Arc::clone(&setups),
    });
    (handle, setups)
}

/// `account_removal::SetUpRecoveryFirst` (accounts-and-crypto.md,
/// Removing an account, step 1) is taken only at the key-loss warning;
/// there it closes the dialog with nothing removed, opens the selected
/// account's verification panel and has that account, and no other, set
/// up recovery.
#[gpui::test]
fn set_up_recovery_first_closes_the_dialog_and_sets_up_that_account(cx: &mut TestAppContext) {
    let (a, a_setups) = recovering();
    let (b, b_setups) = recovering();
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    open_manager(&workspace, cx);
    cx.dispatch_action(manager::Select { account: 2 });
    cx.dispatch_action(manager::RemoveAccount);
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());

    cx.dispatch_action(removal::SetUpRecoveryFirst);
    cx.run_until_parked();
    assert_eq!(
        removal_snap(&workspace, cx).map(|s| s.stage),
        Some("confirm"),
        "the offer is taken only at the key-loss warning"
    );

    workspace.update(cx, |ws, _| {
        ws.removal_at_key_loss(panel, KeyLossFacts::default());
    });
    cx.dispatch_action(removal::SetUpRecoveryFirst);
    cx.run_until_parked();
    let (removing, focused) = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (ws.removing(panel), ws.panel_kind(ws.layout.focused_panel()))
    });
    assert!(!removing, "the dialog closed");
    assert_eq!(
        focused,
        PanelKind::Verification(1),
        "the selected account's verification panel is focused"
    );
    assert_eq!(
        *b_setups.lock().unwrap(),
        1,
        "that account sets up recovery"
    );
    assert_eq!(*a_setups.lock().unwrap(), 0, "the other account does not");
}

/// The removal dialog is opened, set and answered by clicks alone, and
/// cancels without reading anything (D261).
#[gpui::test]
fn an_account_is_removed_by_clicks_alone(cx: &mut TestAppContext) {
    let (handle, reads) = reading(KeyLossFacts {
        last_device: Some(true),
        recovery_set_up: Some(false),
        only_here: false,
    });
    let (workspace, cx) = workspace_of(cx, vec![handle]);
    open_manager(&workspace, cx);
    click(cx, ".account.forget");
    let kind = removal_snap(&workspace, cx).map(|s| s.kind);
    assert_eq!(kind, Some("forget_locally"));
    click(cx, ".removal.cancel");
    assert_eq!(removal_snap(&workspace, cx), None);
    assert_eq!(*reads.lock().unwrap(), 0);

    click(cx, ".account.remove");
    click(cx, ".removal.confirm");
    assert_eq!(*reads.lock().unwrap(), 1, "the account was asked");
}

/// Where recovery is set up and keys are on this device only, the warning says
/// so, and its other answer is to save them to a file, which the account's own
/// verification panel asks the passphrase for (D1421).
#[gpui::test]
fn keys_that_are_only_here_can_be_saved_first(cx: &mut TestAppContext) {
    let (a, _) = reading(KeyLossFacts::default());
    let (b, _) = reading(KeyLossFacts::default());
    let (workspace, cx) = workspace_of(cx, vec![a, b]);
    open_manager(&workspace, cx);
    cx.dispatch_action(manager::Select { account: 2 });
    cx.dispatch_action(manager::RemoveAccount);
    cx.run_until_parked();
    let only_here = KeyLossFacts {
        // Another device is no help: it had no way to get these.
        last_device: Some(false),
        recovery_set_up: Some(true),
        only_here: true,
    };
    workspace.update(cx, |ws, cx| {
        let panel = ws.layout.focused_panel().raw();
        ws.removal_at_key_loss(panel, only_here);
        cx.notify();
    });
    cx.run_until_parked();
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().expect("a tree"));
    assert!(
        tree.contains("keys that are not in the key backup"),
        "{tree}"
    );
    assert!(!tree.contains("Set up recovery first"));
    // Nor does its key do anything.
    cx.dispatch_action(removal::SetUpRecoveryFirst);
    cx.run_until_parked();
    assert_eq!(
        removal_snap(&workspace, cx).map(|s| s.stage),
        Some("key_loss")
    );

    click(cx, ".removal.export_keys");
    let model = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.panel_model(ws.layout.focused_panel(), cx)
    });
    let Some(ModelSnap::Verification(panel)) = model else {
        panic!("{model:?}");
    };
    assert_eq!((panel.account, panel.key_file), (2, Some("export")));
}
