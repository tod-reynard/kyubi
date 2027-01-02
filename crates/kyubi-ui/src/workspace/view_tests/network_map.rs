// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests for the 2D profile network map (`network_map.rs`, D1070):
//! zero-egress collection, canonical vs. non-canonical space edges, room dual
//! encoding, account filtering, multi-account open safety (D11), keyboard
//! navigation, pinning, reduced motion, and snapshot ID hygiene.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    point, px,
};
use kyubi_core::network_map::{NodeKind, NodeRef};
use kyubi_matrix::account::actor::{AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::avatars::{AvatarAsk, AvatarKey, Face};
use kyubi_matrix::account::network_map::{
    NetworkMapSnapshot, NetworkMembersSyncProgress, NetworkMembership, NetworkPersonInfo,
    NetworkPulse, NetworkRoomInfo, NetworkTalk,
};
use kyubi_matrix::account::rows::{Membership, RoomEntry, RoomKey, UserKey};
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_matrix::storage::AcctId;
use tokio::sync::{mpsc, oneshot, watch};

use super::super::network_map::NetworkMapSnap;
use super::super::network_map::actions::{
    CancelChooseAccount, CancelSyncMembers, ClearSelection, CycleLabels, LabelsArg, NextSizeMode,
    NodeKindArg, NumberArg, Open, OpenSelected, OpenSelectedAs, ResetForces, ResetLayout,
    ResetLimits, SelectNode, SetAccountFilter, SetLabels, SetNumber, SetSizeMode, SetWindow,
    SizeModeArg, StepNext, StepNumber, StepPrev, StepSpaceNext, SyncMembers, Toggle,
    ToggleControls, ToggleHierarchy, ToggleHulls, ToggleInspector, ToggleLegend, TogglePeople,
    TogglePin, WindowArg, ZoomIn,
};
use super::super::stage_tests::Config;
use super::super::{PanelKind, Workspace};
use super::workspace_of;
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;
use crate::views::ViewKind;

/// The map drawn to picture files.
#[cfg(target_os = "linux")]
mod pictures;
/// Time and memory on a large made-up profile.
mod scale;

pub(super) struct SyncCall {
    had_turn: bool,
    turn: Option<oneshot::Receiver<()>>,
    cancel: watch::Receiver<bool>,
    progress: mpsc::UnboundedSender<NetworkMembersSyncProgress>,
}

#[derive(Default)]
pub(super) struct Recorded {
    collects: usize,
    watch_calls: Vec<bool>,
    sync_calls: Vec<SyncCall>,
    snapshot: Option<NetworkMapSnapshot>,
    /// Whether the readings that are asked for wait in `held`.
    slow: bool,
    held: Vec<oneshot::Sender<NetworkMapSnapshot>>,
    /// How often the account was told to forget what it read for the map.
    left: usize,
    gone: bool,
    /// The pictures that were asked for.
    pictures: Vec<AvatarAsk>,
}

pub(super) type Log = Arc<Mutex<Recorded>>;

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
                if rec.slow {
                    rec.held.push(done);
                } else if let Some(snap) = rec.snapshot.clone() {
                    let _sent = done.send(snap);
                }
            }
            Command::LeaveNetworkMap => rec.left += 1,
            Command::LoadAvatars { asks } => rec.pictures.extend(asks),
            Command::WatchNetworkPulses { enabled } => {
                rec.watch_calls.push(enabled);
            }
            Command::SyncNetworkMembers {
                turn,
                cancel,
                progress,
            } => {
                rec.sync_calls.push(SyncCall {
                    had_turn: turn.is_some(),
                    turn,
                    cancel,
                    progress,
                });
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }

    fn shared_room(&self, room: RoomKey) -> Option<u64> {
        // As the snapshots here number them.
        Some(room.0)
    }

    fn shared_user(&self, user: UserKey) -> Option<u64> {
        Some(user.0)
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
                avatar: None,
                is_space: true,
                is_direct: false,
                encrypted: false,
                members_synced: true,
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
                avatar: None,
                is_space: true,
                is_direct: false,
                encrypted: false,
                members_synced: false,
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
                avatar: None,
                is_space: false,
                is_direct: false,
                encrypted: true,
                members_synced: false,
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
                avatar: None,
                is_space: false,
                is_direct: false,
                encrypted: false,
                members_synced: false,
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
                name: "Alice".into(),
                colour_seed: 5501,
                avatar: None,
            },
            NetworkPersonInfo {
                shared_id: 502,
                name: "Bob".into(),
                colour_seed: 5502,
                avatar: None,
            },
        ],
        memberships: vec![
            NetworkMembership {
                person: 501,
                room: 101,
                msgs_in_window: 42,
            },
            NetworkMembership {
                person: 502,
                room: 102,
                msgs_in_window: 3,
            },
        ],
        talk: vec![],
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
            avatar: None,
            is_space: false,
            is_direct: false,
            encrypted: true,
            members_synced: false,
            members: 22, // Higher count -> merged via max, not sum (NM-4)
            msgs_in_window: 70,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        }],
        people: vec![NetworkPersonInfo {
            shared_id: 501,
            name: "Alice".into(),
            colour_seed: 5501,
            avatar: None,
        }],
        memberships: vec![NetworkMembership {
            person: 501,
            room: 101,
            msgs_in_window: 10,
        }],
        talk: vec![],
        activity_partial: true,
    }
}

/// Gives both accounts a direct chat with person 501, rooms 130 and 230.
pub(super) fn add_direct_chats(logs: &[Log]) {
    for (log, (room, sent)) in logs.iter().zip([(130, 9), (230, 2)]) {
        let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
        let snap = log.snapshot.as_mut().expect("a snapshot");
        snap.rooms.push(NetworkRoomInfo {
            room_key: RoomKey(room),
            shared_id: room,
            name: "Alice".to_owned(),
            colour_seed: 5501,
            avatar: None,
            is_space: false,
            is_direct: true,
            encrypted: true,
            members_synced: true,
            members: 2,
            msgs_in_window: sent,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        });
        for (person, msgs_in_window) in [(501, sent), (snap.own_user_id, 0)] {
            snap.memberships.push(NetworkMembership {
                person,
                room,
                msgs_in_window,
            });
        }
    }
}

pub(super) fn setup_two_accounts(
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

pub(super) fn map_snap(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> NetworkMapSnap {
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

/// The pictures of nodes come from what is stored: an open map would else have
/// several accounts ask for hundreds at once (D11, D1294).
#[gpui::test]
fn the_map_asks_no_server_for_pictures(cx: &mut TestAppContext) {
    let (_ws, logs, cx) = setup_two_accounts(cx);
    for log in &logs {
        let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
        let snap = log.snapshot.as_mut().expect("a snapshot");
        for room in &mut snap.rooms {
            room.avatar = Some(AvatarKey(room.shared_id));
        }
        for person in &mut snap.people {
            person.avatar = Some(AvatarKey(person.shared_id));
        }
    }
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let mut wanted = HashSet::new();
    for log in &logs {
        let log = log.lock().unwrap_or_else(PoisonError::into_inner);
        for ask in &log.pictures {
            assert!(
                !ask.want.asks,
                "a server is asked for {:?}",
                ask.want.avatar
            );
            assert!(ask.want.room.is_some());
            wanted.insert(ask.want.avatar);
        }
    }
    for of in [101, 501] {
        assert!(wanted.contains(&AvatarKey(of)), "{of}");
    }
}

#[gpui::test]
fn open_toggle_collects_and_watches_pulses(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| crate::os_window::pretend_less_motion(false, cx));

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
    cx.update(|_, cx| crate::os_window::pretend_less_motion(true, cx));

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
    cx.update(|_, cx| crate::os_window::pretend_less_motion(false, cx));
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
            everyone: 0,
            silent: 0,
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
    cx.update(|_, cx| crate::os_window::pretend_less_motion(false, cx));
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

/// D1280: a closed map, or one whose profile stepped back, holds nothing of
/// what it showed, and opens as it was left.
#[gpui::test]
fn a_closed_map_holds_nothing_and_opens_as_it_was_left(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(StepSpaceNext);
    cx.dispatch_action(TogglePin);
    cx.dispatch_action(ZoomIn);
    cx.run_until_parked();
    let before = map_snap(&ws, cx);
    assert!(before.people > 0);
    assert!(before.selected.as_ref().is_some_and(|node| node.pinned));
    assert!(cx.update(|_, cx| ws.read(cx).network_map.holds_data()));

    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| ws.read(cx).network_map.holds_data()));
    let left = || -> Vec<usize> {
        let locked = logs.iter().map(|log| log.lock());
        locked
            .map(|log| log.unwrap_or_else(PoisonError::into_inner).left)
            .collect()
    };
    assert_eq!(left(), [1, 1], "each account forgets what it read");

    // The accounts answer again, and the map is as it was.
    for (log, snapshot) in logs.iter().zip([snap_for_acct_1(), snap_for_acct_2()]) {
        let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
        log.snapshot = Some(snapshot);
    }
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx), before);

    ws.update_in(cx, Workspace::step_back);
    assert!(!cx.update(|_, cx| ws.read(cx).network_map.holds_data()));
    assert_eq!(left(), [2, 2]);
}

/// D1282: an account that tells what is known has nothing built again, and
/// each person is one node however many rooms they are in.
#[gpui::test]
fn a_reading_without_news_builds_nothing(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    // Where the graph lies in memory, which another one doesn't share.
    let built = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| ws.read(cx).network_map.graph.nodes.as_ptr().addr())
    };
    let before = built(cx);
    ws.update(cx, Workspace::collect_network_map_now);
    cx.run_until_parked();
    assert_eq!(built(cx), before);

    let mut told = snap_for_acct_1();
    told.memberships.push(NetworkMembership {
        person: 502,
        room: 101,
        msgs_in_window: 1,
    });
    logs[0]
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .snapshot = Some(told);
    let people = map_snap(&ws, cx).people;
    ws.update(cx, Workspace::collect_network_map_now);
    cx.run_until_parked();
    assert_ne!(built(cx), before);
    assert_eq!(map_snap(&ws, cx).people, people);
}

/// D1071: HUD/snapshot counts reflect partial member-list coverage, `SyncMembers`
/// scopes to the active account filter, skips paused accounts, paces multiple
/// accounts via `fan_out_schedule` turn tokens (D11), and `CancelSyncMembers`
/// signals cancellation immediately.
#[gpui::test]
fn sync_members_tracks_coverage_uses_turns_for_multi_account_and_cancels(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();

    // 4 total visible rooms/spaces (spaces 10, 11; rooms 101, 102); only space 10 is synced.
    let s = map_snap(&ws, cx);
    assert_eq!(s.members_total_rooms, 4);
    assert_eq!(s.members_synced_rooms, 1);
    assert!(!s.syncing_members);

    // Filter to account 2: only room 101 (unsynced). Single-account SyncMembers
    // must touch ONLY account 2 and send `turn: None`.
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.run_until_parked();
    let sf = map_snap(&ws, cx);
    assert_eq!(sf.members_total_rooms, 1);
    assert_eq!(sf.members_synced_rooms, 0);

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members);
    {
        let r1 = logs[0].lock().unwrap_or_else(PoisonError::into_inner);
        assert!(
            r1.sync_calls.is_empty(),
            "filtered SyncMembers must not touch account 1"
        );
        let r2 = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(r2.sync_calls.len(), 1);
        assert!(
            !r2.sync_calls[0].had_turn,
            "single-account sync needs no multi-account turn"
        );
    }

    // Complete account 2's fetch and update its snapshot so room 101 is synced.
    {
        let mut r2 = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(snap) = r2.snapshot.as_mut() {
            for r in &mut snap.rooms {
                r.members_synced = true;
            }
        }
        let call = r2.sync_calls.pop().expect("sync call");
        let _closed = call.progress.send(NetworkMembersSyncProgress {
            synced: 1,
            failed: 0,
            total: 1,
            done: true,
        });
    }
    cx.run_until_parked();
    let done_s = map_snap(&ws, cx);
    assert!(!done_s.syncing_members);
    assert_eq!(done_s.members_synced_rooms, 1);

    // Reset account 2 to unsynced, re-collect so the workspace snapshot reflects
    // it, switch to All accounts, and verify BOTH accounts receive `turn: Some(...)`
    // from `fan_out_schedule` (D11), then cancel.
    {
        let mut r2 = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(snap) = r2.snapshot.as_mut() {
            for r in &mut snap.rooms {
                r.members_synced = false;
            }
        }
    }
    ws.update(cx, Workspace::collect_network_map_now);
    cx.dispatch_action(SetAccountFilter { account: None });
    cx.run_until_parked();

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members);
    for (idx, log) in logs.iter().enumerate() {
        let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(
            rec.sync_calls.len(),
            1,
            "account {idx} should receive one SyncNetworkMembers command"
        );
        assert!(
            rec.sync_calls[0].had_turn,
            "multi-account SyncMembers must gate every account on a fan_out_schedule turn (D11)"
        );
    }

    // Cancel immediately sets cancel watch to true and clears syncing state.
    cx.dispatch_action(CancelSyncMembers);
    cx.run_until_parked();
    assert!(!map_snap(&ws, cx).syncing_members);
    for log in &logs {
        let mut rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        let call = rec.sync_calls.pop().expect("call");
        assert!(*call.cancel.borrow(), "cancel watch must be signalled");
        drop(call.turn);
    }

    // Paused, SoftLoggedOut, SignedOut, and Unsupported accounts are never asked
    // to hit the network (verified via kyubi_core::account_state::sync_phase).
    for inactive in [
        AccountState::Paused,
        AccountState::SoftLoggedOut,
        AccountState::SignedOut,
        AccountState::Unsupported,
    ] {
        ws.update(cx, |w, _| {
            w.accounts[0].state = inactive;
            w.accounts[1].state = inactive;
        });
        cx.dispatch_action(SyncMembers);
        cx.run_until_parked();
        assert!(!map_snap(&ws, cx).syncing_members);
        for log in &logs {
            let rec = log.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(
                rec.sync_calls.is_empty(),
                "account in {inactive:?} must not receive SyncNetworkMembers"
            );
        }
    }
}

/// D1071 / D11: multi-account `SyncMembers` gates turns strictly sequentially
/// across `FAN_OUT_MIN_GAP_MS..=FAN_OUT_MAX_GAP_MS` — account 2 never receives
/// its turn until account 1 finishes AND a fresh randomized gap elapses — and
/// reports `failed > 0` in the status line.
#[gpui::test]
fn sync_members_multi_account_enforces_sequential_fan_out_gaps_and_failure_status(
    cx: &mut TestAppContext,
) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();

    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members);

    // Pop both SyncCalls so we can inspect their `turn` receivers across fake clock steps.
    let mut c0 = logs[0]
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sync_calls
        .pop()
        .expect("account 0 call");
    let mut c1 = logs[1]
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sync_calls
        .pop()
        .expect("account 1 call");
    let mut t0 = c0.turn.take().expect("account 0 turn");
    let mut t1 = c1.turn.take().expect("account 1 turn");

    // At t = 0, neither turn has fired yet (both wait at least FAN_OUT_MIN_GAP_MS).
    assert!(t0.try_recv().is_err());
    assert!(t1.try_recv().is_err());

    // Advance just below FAN_OUT_MIN_GAP_MS: still neither has fired.
    cx.executor()
        .advance_clock(Duration::from_millis(u64::from(FAN_OUT_MIN_GAP_MS) - 1));
    cx.run_until_parked();
    assert!(t0.try_recv().is_err());
    assert!(t1.try_recv().is_err());

    // Advance past FAN_OUT_MAX_GAP_MS: EXACTLY ONE account receives its turn.
    cx.executor().advance_clock(Duration::from_millis(
        u64::from(FAN_OUT_MAX_GAP_MS - FAN_OUT_MIN_GAP_MS) + 50,
    ));
    cx.run_until_parked();
    let r0 = t0.try_recv().is_ok();
    let r1 = t1.try_recv().is_ok();
    assert_ne!(
        r0, r1,
        "exactly one account must receive its turn first (r0={r0}, r1={r1})"
    );

    // Even after advancing another 10 seconds while the first account is still
    // running, the second account MUST remain blocked.
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    let (first_prog, mut second_turn, second_prog) = if r0 {
        (c0.progress, t1, c1.progress)
    } else {
        (c1.progress, t0, c0.progress)
    };
    assert!(
        second_turn.try_recv().is_err(),
        "second account must stay gated until first account sends done: true"
    );

    // Complete first account (with 1 failure to verify status reporting).
    let _closed = first_prog.send(NetworkMembersSyncProgress {
        synced: 1,
        failed: 1,
        total: 2,
        done: true,
    });
    cx.run_until_parked();

    // Immediately after first finishes, second still waits its own gap.
    assert!(second_turn.try_recv().is_err());
    cx.executor()
        .advance_clock(Duration::from_millis(u64::from(FAN_OUT_MAX_GAP_MS) + 50));
    cx.run_until_parked();
    assert!(
        second_turn.try_recv().is_ok(),
        "second account must receive its turn after its gap"
    );

    let _closed = second_prog.send(NetworkMembersSyncProgress {
        synced: 1,
        failed: 0,
        total: 1,
        done: true,
    });
    cx.run_until_parked();

    assert!(!map_snap(&ws, cx).syncing_members);
    let status = cx.update(|_, cx| ws.read(cx).status.as_ref().map(|s| s.text().clone()));
    assert!(
        status.as_deref().is_some_and(|s| s.contains("1 failed")),
        "expected failure summary in status line, got {status:?}"
    );
}

/// D1071: closing the Network Map via `panel::Close` (outside `Toggle`),
/// stepping the profile back, or removing an account mid-sync cancels the
/// in-flight member-list fetch immediately; triggering `SyncMembers` while the
/// map is closed is refused.
#[gpui::test]
fn sync_members_cancels_on_panel_close_step_back_and_account_removal(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);

    // Refused when the map is not open.
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(logs.iter().all(|l| {
        l.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sync_calls
            .is_empty()
    }));

    // Open map, start SyncMembers, then close via workspace `Close` (not `Toggle`).
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members);

    cx.dispatch_action(crate::actions::Close);
    cx.run_until_parked();
    assert!(cx.update(|_, cx| !ws.read(cx).network_map_is_open()));
    for log in &logs {
        let mut rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        let call = rec.sync_calls.pop().expect("call");
        assert!(
            *call.cancel.borrow(),
            "closing the map panel via Close must cancel sync_missing_members"
        );
    }

    // Re-open, start SyncMembers, and remove account 2 mid-sync: account 2's
    // cancel watch fires immediately while account 1 remains unaffected until step_back.
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();

    ws.update(cx, |w, cx| w.empty_slot(1, cx));
    cx.run_until_parked();
    {
        let mut r2 = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
        let c2 = r2.sync_calls.pop().expect("acct 2 call");
        assert!(
            *c2.cancel.borrow(),
            "removing account 2 mid-sync must cancel its fetch immediately"
        );
    }

    ws.update_in(cx, Workspace::step_back);
    cx.run_until_parked();
    {
        let mut r1 = logs[0].lock().unwrap_or_else(PoisonError::into_inner);
        let c1 = r1.sync_calls.pop().expect("acct 1 call");
        assert!(
            *c1.cancel.borrow(),
            "step_back mid-sync must cancel remaining fetches"
        );
    }
}

/// Display & Forces controls adjust physics/caps live, `ResetLayout` clears
/// manual pins, and member-list downloads register in Background Tasks so
/// cancelling from Background Tasks stops the network fetch.
#[gpui::test]
fn controls_forces_caps_and_background_task_cancellation(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();

    // Open Display & Forces popover, tweak forces & caps, and reset.
    cx.dispatch_action(ToggleControls);
    cx.dispatch_action(StepNumber {
        number: Some(NumberArg::RepelForce),
        by: 2,
    });
    for number in [NumberArg::PeoplePerRoom, NumberArg::PeopleTotal] {
        cx.dispatch_action(SetNumber { number, to: 1 });
    }
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 1);

    cx.dispatch_action(ResetLimits);
    cx.dispatch_action(ResetForces);
    cx.run_until_parked();
    assert_eq!(map_snap(&ws, cx).people, 2);

    // Pin a node, then ResetLayout clears pins.
    cx.dispatch_action(StepNext);
    cx.dispatch_action(TogglePin);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).selected.expect("selected").pinned);
    cx.dispatch_action(ResetLayout);
    cx.run_until_parked();
    assert!(!map_snap(&ws, cx).selected.expect("selected").pinned);

    // SyncMembers creates a Background Tasks entry; cancelling that task stops the fetch.
    cx.dispatch_action(SetAccountFilter { account: Some(2) });
    cx.dispatch_action(SyncMembers);
    cx.run_until_parked();
    assert!(map_snap(&ws, cx).syncing_members);
    let task_id = cx.update(|_, cx| {
        ws.read(cx)
            .tasks
            .rows()
            .first()
            .map(|r| r.task)
            .or_else(|| ws.read(cx).network_map.sync_members_task_id())
    });
    let task_id = task_id.expect("SyncMembers registers a Background Task");
    cx.dispatch_action(super::super::tasks::actions::Cancel {
        task: Some(task_id),
    });
    cx.run_until_parked();
    assert!(!map_snap(&ws, cx).syncing_members);
    let mut r2 = logs[1].lock().unwrap_or_else(PoisonError::into_inner);
    let call = r2.sync_calls.pop().expect("sync call");
    assert!(
        *call.cancel.borrow(),
        "cancelling the Background Task must cancel the member-list fetch"
    );
}

/// Regression test for B1219: pointer move, drag/pan, mouse-up, and scroll
/// wheel over `NetworkMapCanvas` must not re-enter `Entity<NetworkMapCanvas>`
/// when `Workspace` calls `notify_network_canvas(cx)`.
#[gpui::test]
fn canvas_pointer_move_drag_and_scroll_do_not_reenter_canvas_entity(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let vp = cx.update(|window, _| window.viewport_size());
    let center = point(vp.width * 0.5, vp.height * 0.5);
    let dragged = point(center.x + px(40.0), center.y + px(24.0));
    let none = Modifiers::default();

    cx.simulate_mouse_move(center, None::<MouseButton>, none);
    cx.simulate_mouse_down(center, MouseButton::Left, none);
    cx.simulate_mouse_move(dragged, MouseButton::Left, none);
    cx.simulate_mouse_up(dragged, MouseButton::Left, none);

    let zoom_before = map_snap(&ws, cx).zoom_pct;
    cx.simulate_event(ScrollEvent {
        position: center,
        delta: ScrollDelta::Pixels(point(px(0.0), px(48.0))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
    assert!(
        map_snap(&ws, cx).zoom_pct > zoom_before,
        "scroll wheel over the canvas should zoom in without re-entering NetworkMapCanvas"
    );
}

/// How often account `log` was asked for its rooms.
fn readings(log: &Log) -> usize {
    log.lock().unwrap_or_else(PoisonError::into_inner).collects
}

/// Answers the one reading that account `log` keeps waiting.
fn answer_reading(log: &Log, snapshot: NetworkMapSnapshot, cx: &mut VisualTestContext) {
    let held = {
        let mut rec = log.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(rec.held.len(), 1, "one reading at a time");
        rec.held.remove(0)
    };
    assert!(held.send(snapshot).is_ok(), "the map waits for the reading");
    cx.run_until_parked();
}

/// A setting that is written, such as whether the window may be captured,
/// leaves the map as the user has set it in the panel. One of the map's own
/// settings that changes is taken over, and it alone (B1630).
#[gpui::test]
fn a_written_setting_leaves_the_map_as_it_is(cx: &mut TestAppContext) {
    let config = Config::new(&[]);
    let settings = config.load();
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
    let (ws, logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    for number in [NumberArg::PeoplePerRoom, NumberArg::PeopleTotal] {
        cx.dispatch_action(SetNumber { number, to: 1 });
    }
    cx.dispatch_action(SetLabels {
        labels: LabelsArg::All,
    });
    cx.dispatch_action(SetWindow {
        window: WindowArg::Days30,
    });
    cx.run_until_parked();
    let chosen = map_snap(&ws, cx);
    assert_eq!(
        (chosen.people, chosen.labels, chosen.window),
        (1, "all", "30d")
    );
    let before = logs.iter().map(readings).collect::<Vec<_>>();

    let write = |text: &str, cx: &mut VisualTestContext| {
        config.write("settings.jsonc", text);
        let settings = config.load();
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        ws.update(cx, Workspace::settings_written_elsewhere);
        cx.run_until_parked();
    };
    write(r#"{ "privacy.screen_capture.exclude": false }"#, cx);
    assert_eq!(map_snap(&ws, cx), chosen);
    assert_eq!(logs.iter().map(readings).collect::<Vec<_>>(), before);

    write(
        r#"{ "interface.network_map.max_people_total": 2, "interface.network_map.max_people_per_room": 7 }"#,
        cx,
    );
    let taken = map_snap(&ws, cx);
    assert_eq!(
        (taken.people, taken.labels, taken.window),
        (2, "all", "30d")
    );
}

/// Changes that come faster than a reading ends neither start another beside
/// it nor throw its answer away: the map shows the answer, and the account is
/// read once more. Another account isn't read for them, and one that doesn't
/// answer holds nobody back (B1631).
#[gpui::test]
fn changes_during_a_reading_lead_to_one_more(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    for log in &logs {
        log.lock().unwrap_or_else(PoisonError::into_inner).slow = true;
    }
    cx.dispatch_action(Open);
    cx.run_until_parked();
    assert_eq!((readings(&logs[0]), readings(&logs[1])), (1, 1));

    for _ in 0..6 {
        ws.update(cx, |ws, cx| ws.network_map_changed(0, cx));
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
    }
    assert_eq!((readings(&logs[0]), readings(&logs[1])), (1, 1));

    answer_reading(&logs[0], snap_for_acct_1(), cx);
    assert_eq!(map_snap(&ws, cx).spaces, 2, "the answer is shown");
    assert_eq!(readings(&logs[0]), 1, "a pause comes first");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!((readings(&logs[0]), readings(&logs[1])), (2, 1));

    // Nothing changed since, so nothing follows.
    answer_reading(&logs[0], snap_for_acct_1(), cx);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!((readings(&logs[0]), readings(&logs[1])), (2, 1));
}

/// A map that closes while an account is read starts no second reading beside
/// the first when it opens again, and reads anew once that has ended.
#[gpui::test]
fn a_map_that_opens_again_waits_for_the_reading_on_its_way(cx: &mut TestAppContext) {
    let (ws, logs, cx) = setup_two_accounts(cx);
    let log = &logs[0];
    log.lock().unwrap_or_else(PoisonError::into_inner).slow = true;
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.network_map_changed(0, cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.dispatch_action(Toggle);
    cx.run_until_parked();
    assert_eq!(readings(log), 1);

    answer_reading(log, snap_for_acct_1(), cx);
    assert_eq!(readings(log), 2, "the map that opened reads at once");

    // While another profile is shown nothing is read, whatever happens.
    let other = readings(&logs[1]);
    ws.update_in(cx, Workspace::step_back);
    ws.update(cx, |ws, cx| {
        ws.network_map_changed(1, cx);
        ws.collect_network_map_now(cx);
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(readings(&logs[1]), other);
    ws.update_in(cx, Workspace::come_forward);
    cx.run_until_parked();
    assert_eq!(readings(&logs[1]), other + 1);
}

/// A notch of the wheel zooms the map by one step while scrolling is smooth
/// too: the parts of a glide would each be a step (B1670).
#[gpui::test]
fn a_notch_zooms_the_map_by_one_step(cx: &mut TestAppContext) {
    let (ws, _logs, cx) = setup_two_accounts(cx);
    cx.dispatch_action(Open);
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let size = cx.update(|window, _| window.viewport_size());
    let before = map_snap(&ws, cx).zoom_pct;
    for less in [true, false] {
        cx.update(|_, cx| cx.set_reduce_motion(less));
        for (lines, now) in [(3., before * 112 / 100), (-3., before)] {
            cx.simulate_event(ScrollEvent {
                position: point(size.width * 0.5, size.height * 0.5),
                delta: ScrollDelta::Lines(point(0., lines)),
                ..ScrollEvent::default()
            });
            super::smooth::frames(&ws, cx);
            let zoom = map_snap(&ws, cx).zoom_pct;
            assert!(zoom.abs_diff(now) <= 1, "{less} {lines}: {zoom} {now}");
        }
    }
}
