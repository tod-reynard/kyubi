// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests for the 2D profile network map (`network_map.rs`, D1070):
//! zero-egress collection, canonical vs. non-canonical space edges, room dual
//! encoding, account filtering, multi-account open safety (D11), keyboard
//! navigation, pinning, reduced motion, and snapshot ID hygiene.

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::network_map::{NodeKind, NodeRef};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::network_map::{
    NetworkMapSnapshot, NetworkPersonInfo, NetworkPulse, NetworkRoomInfo,
};
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey};
use kyubi_matrix::storage::AcctId;

use super::super::network_map::NetworkMapSnap;
use super::super::network_map::actions::{
    CancelChooseAccount, ClearSelection, CycleLabels, LabelsArg, NextSizeMode, NodeKindArg, Open,
    OpenSelected, OpenSelectedAs, SelectNode, SetAccountFilter, SetLabels, SetSizeMode, SetWindow,
    SizeModeArg, StepNext, StepPrev, StepSpaceNext, Toggle, ToggleHierarchy, ToggleHulls,
    ToggleInspector, ToggleLegend, TogglePeople, TogglePin, WindowArg,
};
use super::super::{PanelKind, Workspace};
use super::workspace_of;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

#[derive(Default)]
struct Recorded {
    collects: usize,
    watch_calls: Vec<bool>,
    snapshot: Option<NetworkMapSnapshot>,
    gone: bool,
}

type Log = Arc<Mutex<Recorded>>;

struct FakeAccount {
    acct: AcctId,
    log: Log,
}

impl AccountHandle for FakeAccount {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut rec = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        if rec.gone {
            return Err(ActorGone);
        }
        match command {
            Command::CollectNetworkMap { done, .. } => {
                rec.collects += 1;
                if let Some(snap) = rec.snapshot.clone() {
                    let _sent = done.send(snap);
                }
            }
            Command::WatchNetworkPulses { enabled } => {
                rec.watch_calls.push(enabled);
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

fn snap_for_acct_1() -> NetworkMapSnapshot {
    NetworkMapSnapshot {
        own_user_id: 901,
        rooms: vec![
            NetworkRoomInfo {
                room_key: RoomKey(10),
                shared_id: 10,
                name: "Matrix Core".to_owned(),
                colour_seed: 1010,
                is_space: true,
                is_direct: false,
                encrypted: false,
                members: 120,
                msgs_in_window: 0,
                observed_span_days: 7,
                child_level: 50,
                children: vec![101, 102],
                parents: vec![],
            },
            NetworkRoomInfo {
                room_key: RoomKey(11),
                shared_id: 11,
                name: "Security Audits".to_owned(),
                colour_seed: 1011,
                is_space: true,
                is_direct: false,
                encrypted: false,
                members: 30,
                msgs_in_window: 0,
                observed_span_days: 7,
                child_level: 50,
                children: vec![101],
                parents: vec![],
            },
            NetworkRoomInfo {
                room_key: RoomKey(101),
                shared_id: 101,
                name: "Tor Harness".to_owned(),
                colour_seed: 2101,
                is_space: false,
                is_direct: false,
                encrypted: true,
                members: 18,
                msgs_in_window: 140,
                observed_span_days: 7,
                child_level: 50,
                children: vec![],
                // Space 10 is canonical parent; space 11 also lists it.
                parents: vec![(10, true, 50)],
            },
            NetworkRoomInfo {
                room_key: RoomKey(102),
                shared_id: 102,
                name: "Announcements".to_owned(),
                colour_seed: 2102,
                is_space: false,
                is_direct: false,
                encrypted: false,
                members: 420,
                msgs_in_window: 4,
                observed_span_days: 7,
                child_level: 50,
                children: vec![],
                parents: vec![(10, true, 50)],
            },
        ],
        people: vec![
            NetworkPersonInfo {
                shared_id: 501,
                name: "Alice".to_owned(),
                colour_seed: 5501,
                room_shared_id: 101,
                msgs_in_window: 42,
            },
            NetworkPersonInfo {
                shared_id: 502,
                name: "Bob".to_owned(),
                colour_seed: 5502,
                room_shared_id: 102,
                msgs_in_window: 3,
            },
        ],
        activity_partial: false,
    }
}

fn snap_for_acct_2() -> NetworkMapSnapshot {
    NetworkMapSnapshot {
        own_user_id: 902,
        rooms: vec![NetworkRoomInfo {
            room_key: RoomKey(201),
            shared_id: 101, // Same shared Matrix room as acct 1!
            name: "Tor Harness".to_owned(),
            colour_seed: 2101,
            is_space: false,
            is_direct: false,
            encrypted: true,
            members: 22, // Higher count -> merged via max, not sum (NM-4)
            msgs_in_window: 70,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        }],
        people: vec![NetworkPersonInfo {
            shared_id: 501,
            name: "Alice".to_owned(),
            colour_seed: 5501,
            room_shared_id: 101,
            msgs_in_window: 10,
        }],
        activity_partial: true,
    }
}

fn setup_two_accounts(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Vec<Log>, &mut VisualTestContext) {
    let l1 = Arc::new(Mutex::new(Recorded {
        snapshot: Some(snap_for_acct_1()),
        ..Recorded::default()
    }));
    let l2 = Arc::new(Mutex::new(Recorded {
        snapshot: Some(snap_for_acct_2()),
        ..Recorded::default()
    }));
    let handles: Vec<Arc<dyn AccountHandle>> = vec![
        Arc::new(FakeAccount {
            acct: AcctId::new_random(),
            log: Arc::clone(&l1),
        }),
        Arc::new(FakeAccount {
            acct: AcctId::new_random(),
            log: Arc::clone(&l2),
        }),
    ];
    let (ws, vcx) = workspace_of(cx, handles);
    (ws, vec![l1, l2], vcx)
}

fn map_snap(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> NetworkMapSnap {
    fn find(node: &crate::snapshot::NodeSnap) -> Option<NetworkMapSnap> {
        match node {
            crate::snapshot::NodeSnap::Split { children, .. } => children.iter().find_map(find),
            crate::snapshot::NodeSnap::TabGroup { panels, .. } => panels.iter().find_map(|p| {
                if let Some(ModelSnap::NetworkMap(m)) = &p.model {
                    Some(m.clone())
                } else {
                    None
                }
            }),
        }
    }
    cx.update(|_, cx| {
        let snap = ws.read(cx).snapshot(cx);
        snap.regions
            .iter()
            .filter_map(|r| r.tree.as_ref())
            .find_map(find)
            .expect("NetworkMap panel snapshot present")
    })
}

#[gpui::test]
fn open_toggle_collects_and_watches_pulses(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| cx.set_reduce_motion(false));

    cx.dispatch_action(Open);
    cx.run_until_parked();

    assert!(cx.update(|_, cx| ws.read(cx).network_map_is_open()));
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(rec.collects >= 1, "CollectNetworkMap requested");
        assert_eq!(rec.watch_calls.last(), Some(&true));
    }

    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| ws.read(cx).network_map_is_open()));
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(rec.watch_calls.last(), Some(&false));
    }
}

#[gpui::test]
fn graph_edges_dual_modes_and_account_filtering(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();

    let s = map_snap(&ws, cx);
    assert_eq!(s.accounts, 2);
    assert_eq!(s.spaces, 2);
    assert_eq!(s.rooms, 2);
    assert_eq!(s.people, 2);
    assert_eq!(s.canonical_edges, 2); // 10 -> 101, 10 -> 102
    assert_eq!(s.listed_edges, 1); // 11 -> 101
    assert!(s.activity_partial);

    // Filter to account 2: only room 101 and person 501 remain, no spaces.
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.run_until_parked();
    let s2 = map_snap(&ws, cx);
    assert_eq!(s2.account_filter, Some(2));
    assert_eq!(s2.accounts, 1);
    assert_eq!(s2.spaces, 0);
    assert_eq!(s2.rooms, 1);
    assert_eq!(s2.people, 1);

    // Clear account filter and test layer / mode toggles.
    cx.dispatch_action(SetAccountFilter { account: None });
    cx.dispatch_action(SetSizeMode {
        mode: SizeModeArg::Activity,
    });
    cx.dispatch_action(SetWindow {
        window: WindowArg::Days30,
    });
    cx.dispatch_action(ToggleHierarchy);
    cx.dispatch_action(ToggleHulls);
    cx.dispatch_action(TogglePeople);
    cx.dispatch_action(CycleLabels);
    cx.dispatch_action(ToggleLegend);
    cx.dispatch_action(ToggleInspector);
    cx.run_until_parked();

    let s3 = map_snap(&ws, cx);
    assert_eq!(s3.size_mode, "activity");
    assert_eq!(s3.window, "30d");
    assert!(!s3.show_hierarchy);
    assert!(!s3.show_hulls);
    assert!(!s3.show_people);
    assert_eq!(s3.people, 0);
    assert_eq!(s3.canonical_edges, 0);
    assert_eq!(s3.listed_edges, 0);
    assert_eq!(s3.labels, "all");
    assert!(!s3.inspector_open);

    cx.dispatch_action(SetLabels {
        labels: LabelsArg::None,
    });
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).labels, "none");
}

#[gpui::test]
fn shared_room_asks_which_account_to_open_and_opens_explicit_choice(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();

    // Select shared room 101 (seen by both account 1 and account 2).
    cx.dispatch_action(SelectNode {
        kind: NodeKindArg::Room,
        id: 101,
    });
    cx.run_until_parked();
    let sel = map_snap(&ws, cx).selected.expect("room 101 selected");
    assert_eq!(sel.kind, "room");
    assert_eq!(sel.id, 101);
    assert_eq!(sel.members, 22, "shared room merges via max, not sum");
    assert_eq!(sel.seen_by, vec![1, 2]);
    assert_eq!(sel.canonical_parents, 1);
    assert_eq!(sel.listed_parents, 1);

    // OpenSelected must NOT silently pick an account (D11 / NM-10).
    cx.dispatch_action(OpenSelected);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).choosing_account, vec![1, 2]);

    // Cancel clears the chooser.
    cx.dispatch_action(CancelChooseAccount);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).choosing_account, [] as [usize; 0]);

    // Ask again, then explicitly open as account 2 (RoomKey(201)).
    cx.dispatch_action(OpenSelected);
    cx.run_until_parked();
    cx.dispatch_action(OpenSelectedAs { account: 2 });
    cx.run_until_parked();

    let focused = cx.update(|_, cx| {
        let w = ws.read(cx);
        w.panel_kind(w.layout.focused_panel())
    });
    assert_eq!(focused, PanelKind::Timeline(1, RoomKey(201)));
}

#[gpui::test]
fn keyboard_stepping_pinning_and_reduced_motion(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));

    cx.dispatch_action(Open);
    cx.run_until_parked();

    // Reduced motion keeps pulse watching off and settles simulation statically.
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(
            !rec.watch_calls.contains(&true),
            "reduced motion must not watch live pulses"
        );
    }
    assert!(cx.update(|_, cx| !ws.read(cx).network_map.sim_is_active()));

    // Keyboard stepping & pinning.
    cx.dispatch_action(StepNext);
    cx.run_until_parked();
    let first = map_snap(&ws, cx).selected.expect("StepNext selects a node");
    assert_eq!(first.kind, "account");
    cx.dispatch_action(TogglePin);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).selected.expect("selected").pinned);
    assert!(cx.update(|_, cx| !ws.read(cx).network_map.sim_is_active()));

    // Unpinning and changing size modes must also settle synchronously under
    // reduced motion so `sim_is_active()` stays false (B1212).
    cx.dispatch_action(TogglePin);
    cx.dispatch_action(SetSizeMode {
        mode: SizeModeArg::Members,
    });
    cx.dispatch_action(NextSizeMode);
    cx.run_until_parked();
    assert!(cx.update(|_, cx| !ws.read(cx).network_map.sim_is_active()));

    cx.dispatch_action(StepSpaceNext);
    cx.run_until_parked();
    let space = map_snap(&ws, cx)
        .selected
        .expect("StepSpaceNext selects a space");
    assert_eq!(space.kind, "space");

    cx.dispatch_action(StepPrev);
    cx.run_until_parked();

    cx.dispatch_action(ClearSelection);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).selected.is_none());

    // Verify no Matrix identifiers appear anywhere in the semantic snapshot.
    let debug = format!("{:?}", map_snap(&ws, cx));
    assert!(!debug.contains("@alice:"));
    assert!(!debug.contains("!room:"));
    assert_eq!(
        cx.update(|_, cx| ws.read(cx).panel_kind(ws.read(cx).layout.focused_panel())),
        PanelKind::View(ViewKind::NetworkMap)
    );
}

/// Under a single-account filter, `OpenSelectedAs` for another account is
/// refused by verified `open_room_decision` (D11 / B1205).
#[gpui::test]
fn open_selected_as_respects_account_filter_and_d11(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.dispatch_action(SetAccountFilter { account: Some(1) });
    cx.dispatch_action(SelectNode {
        kind: NodeKindArg::Room,
        id: 101,
    });
    cx.run_until_parked();

    // Account 2 also observes shared room 101, but the active filter is
    // account 1: trying to open as account 2 must be refused.
    cx.dispatch_action(OpenSelectedAs { account: 2 });
    cx.run_until_parked();
    let (focused, status) = cx.update(|_, cx| {
        let w = ws.read(cx);
        (
            w.panel_kind(w.layout.focused_panel()),
            w.status.as_ref().map(|s| s.text().clone()),
        )
    });
    assert_eq!(focused, PanelKind::View(ViewKind::NetworkMap));
    assert!(
        status.as_deref().is_some_and(|s| s.starts_with("Refused")),
        "expected refusal status, got {status:?}"
    );

    // Opening as the filtered account 1 succeeds.
    cx.dispatch_action(OpenSelectedAs { account: 1 });
    cx.run_until_parked();
    let focused_after = cx.update(|_, cx| {
        let w = ws.read(cx);
        w.panel_kind(w.layout.focused_panel())
    });
    assert_eq!(focused_after, PanelKind::Timeline(0, RoomKey(101)));
}

/// A live pulse from a hidden or capped third-party sender must never be
/// attributed to the local user's own `Account` node, whereas an own-user
/// pulse animates from that account's chip (B1206).
#[gpui::test]
fn pulses_do_not_misattribute_hidden_third_party_senders(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    cx.dispatch_action(Open);
    cx.dispatch_action(TogglePeople); // hide all Person nodes
    cx.run_until_parked();

    // Sender 501 (Alice) is hidden; pulse must be dropped, not attributed to Account(0).
    ws.update(cx, |w, cx| {
        w.receive_network_pulse(
            0,
            NetworkPulse {
                room_shared_id: 101,
                sender_shared_id: 501,
                sender_colour_seed: 5501,
            },
            cx,
        );
    });
    let senders_after_hidden = cx.update(|_, cx| ws.read(cx).network_map.pulse_senders());
    assert_eq!(senders_after_hidden, Vec::<NodeRef>::new());

    // Sender 901 matches account 0's `own_user_id`; pulse animates from Account(0).
    ws.update(cx, |w, cx| {
        w.receive_network_pulse(
            0,
            NetworkPulse {
                room_shared_id: 101,
                sender_shared_id: 901,
                sender_colour_seed: 901,
            },
            cx,
        );
    });
    let senders_after_own = cx.update(|_, cx| ws.read(cx).network_map.pulse_senders());
    assert_eq!(
        senders_after_own,
        vec![NodeRef {
            kind: NodeKind::Account,
            id: 0,
        }]
    );
}

/// Changing the activity window must never mix a stopped actor's stale counts
/// into the new window, and the pre-snapshot fallback excludes non-joined
/// (`Invited`) rooms (B1209, B1210).
#[gpui::test]
fn window_change_isolates_stale_counts_and_fallback_skips_invited(cx: &mut TestAppContext) {
    let l1 = Arc::new(Mutex::new(Recorded::default()));
    let l2 = Arc::new(Mutex::new(Recorded {
        snapshot: Some(snap_for_acct_2()),
        ..Recorded::default()
    }));
    let handles: Vec<Arc<dyn AccountHandle>> = vec![
        Arc::new(FakeAccount {
            acct: AcctId::new_random(),
            log: Arc::clone(&l1),
        }),
        Arc::new(FakeAccount {
            acct: AcctId::new_random(),
            log: Arc::clone(&l2),
        }),
    ];
    let (ws, cx) = workspace_of(cx, handles);

    // Seed account 0's mirrored rooms with one Joined room and one Invited room;
    // l1 holds no snapshot, so account 0 uses the pre-snapshot fallback path.
    ws.update(cx, |w, _| {
        let mk_entry = |id: u64, name: &str, membership: Membership| RoomEntry {
            room: RoomKey(id),
            name: name.to_owned(),
            direct: false,
            highlights: 0,
            messages: 0,
            notifications: 0,
            membership,
            space: false,
            encrypted: false,
            topic: None,
            face: Face::default(),
            address: String::new(),
            direct_with: Vec::new(),
            latest: None,
        };
        w.accounts[0].rooms = vec![
            mk_entry(301, "JoinedFallback", Membership::Joined),
            mk_entry(302, "InvitedOnly", Membership::Invited),
        ]
        .into_iter()
        .collect();
    });

    cx.dispatch_action(Open);
    cx.run_until_parked();
    // Account 0 contributed 1 Joined room; account 1 contributed room 101 -> 2 rooms total
    // (Invited room 302 must NOT appear).
    assert_eq!(map_snap(&ws, cx).rooms, 2);

    // Now stop account 1's actor after it delivered a Days7 snapshot (70 msgs -> 10.0/day),
    // and switch to Hours24: account 1's stale Days7 count must not be divided by 1 day.
    {
        let mut rec = l2.lock().unwrap_or_else(PoisonError::into_inner);
        rec.gone = true;
    }
    cx.dispatch_action(SetWindow {
        window: WindowArg::Hours24,
    });
    cx.dispatch_action(SelectNode {
        kind: NodeKindArg::Room,
        id: 101,
    });
    cx.run_until_parked();

    let s = map_snap(&ws, cx);
    assert!(s.activity_partial);
    let sel = s.selected.expect("room 101 selected");
    assert_eq!(
        sel.msgs_per_day_tenths, 0,
        "stale Days7 snapshot must not supply counts under Hours24"
    );
}

/// Stepping a profile workspace back stops live pulse watching and coming
/// forward resumes it; removing an account clears its snapshot and filter
/// (B1208, B1209).
#[gpui::test]
fn profile_step_back_and_account_removal_keep_map_clean(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    cx.dispatch_action(Open);
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.run_until_parked();

    assert_eq!(map_snap(&ws, cx).account_filter, Some(2));
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(rec.watch_calls.last(), Some(&true));
    }

    // Step back (another profile takes the window): pulse watching turns off.
    ws.update_in(cx, Workspace::step_back);
    cx.run_until_parked();
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(rec.watch_calls.last(), Some(&false));
    }

    // Come forward again: pulse watching resumes.
    ws.update_in(cx, Workspace::come_forward);
    cx.run_until_parked();
    for log in &logs {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(rec.watch_calls.last(), Some(&true));
    }

    // Removing account 2 clears its filter and drops it from the map.
    ws.update(cx, |w, cx| w.empty_slot(1, cx));
    cx.run_until_parked();
    let after = map_snap(&ws, cx);
    assert_eq!(after.account_filter, None);
    assert_eq!(after.accounts, 1);
}
