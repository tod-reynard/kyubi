// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Independent second check of `kyubi_core::network_map` (component 183 of
//! verification.md, NM-1 to NM-13; D77, D1070), kept here because the
//! verified core holds no tests.
//!
//! Written from D1070 and the prose of section 183 by the shell session
//! (which wrote neither the frozen spec nor the proof). Tested here,
//! verified in `kyubi-core`.

use std::collections::{BTreeMap, BTreeSet};

use kyubi_core::network_map::{
    ACTIVITY_SCORE_CEILING, AccountObs, ActivityWindow, Filter, GraphNode, LabelMode,
    MEMBER_SCORE_CEILING, MemberEdge, NetworkGraph, NodeKind, NodeRef, OpenDecision, ParentClaim,
    PersonObs, RoomObs, SizeMode, SpaceEdge, SpaceEdgeKind, StepDir, build_graph,
    canonical_hull_members, cycle_label_mode, next_size_mode, open_room_decision,
    rate_tenths_per_day, score_log, step_selection, window_days,
};
use proptest::prelude::*;

fn kind_rank(kind: NodeKind) -> u8 {
    match kind {
        NodeKind::Account => 0,
        NodeKind::Space => 1,
        NodeKind::Room => 2,
        NodeKind::Person => 3,
    }
}

fn default_filter() -> Filter {
    Filter {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 12,
        max_people_total: 400,
        kept: Vec::new(),
    }
}

fn find_node(graph: &NetworkGraph, kind: NodeKind, id: u64) -> Option<&GraphNode> {
    graph
        .nodes
        .iter()
        .find(|node| node.kind == kind && node.id == id)
}

fn find_space_edge(graph: &NetworkGraph, parent: u64, child: u64) -> Option<&SpaceEdge> {
    graph
        .space_edges
        .iter()
        .find(|edge| edge.parent == parent && edge.child == child)
}

fn find_member_edge(
    graph: &NetworkGraph,
    member_kind: NodeKind,
    member: u64,
    room: u64,
) -> Option<&MemberEdge> {
    graph
        .member_edges
        .iter()
        .find(|edge| edge.member_kind == member_kind && edge.member == member && edge.room == room)
}

/// NM-1, NM-2, NM-3, NM-5, NM-6, NM-9, NM-11 on a rich multi-account profile
/// with canonical parents, non-canonical listings, mutual space cycles,
/// own-account folding, stale unobserved-room `PersonObs`, and an inactive
/// account outside the profile.
#[test]
fn multi_account_profile_rules_hold() {
    let active = vec![
        AccountObs {
            account: 1,
            user_id: 100,
        },
        AccountObs {
            account: 2,
            user_id: 200,
        },
    ];
    let rooms = vec![
        // Space 10 observed by both accounts; lists room 20 and space 11.
        RoomObs {
            account: 1,
            room: 10,
            is_space: true,
            members: 40,
            msgs_in_window: 0,
            observed_span_days: 30,
            child_level: 50,
            children: vec![20, 11],
            parents: vec![],
        },
        RoomObs {
            account: 2,
            room: 10,
            is_space: false, // mixed is_space -> OR yields Space
            members: 42,
            msgs_in_window: 0,
            observed_span_days: 10,
            child_level: 100,
            children: vec![20],
            parents: vec![ParentClaim {
                space: 11,
                canonical: false,
                sender_level: 50,
            }],
        },
        // Space 11 creates a mutual listing with Space 10 and lists room 20.
        RoomObs {
            account: 1,
            room: 11,
            is_space: true,
            members: 15,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: vec![10, 20],
            parents: vec![ParentClaim {
                space: 10,
                canonical: true,
                sender_level: 50,
            }],
        },
        // Room 20 shared by accounts 1 and 2; canonical parent is Space 10,
        // also listed in Space 11.
        RoomObs {
            account: 1,
            room: 20,
            is_space: false,
            members: 100,
            msgs_in_window: 70,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![ParentClaim {
                space: 10,
                canonical: true,
                sender_level: 50,
            }],
        },
        RoomObs {
            account: 2,
            room: 20,
            is_space: false,
            members: 120,
            msgs_in_window: 56,
            observed_span_days: 14,
            child_level: 50,
            children: vec![],
            parents: vec![],
        },
        // Room 21 observed only by account 2.
        RoomObs {
            account: 2,
            room: 21,
            is_space: false,
            members: 8,
            msgs_in_window: 14,
            observed_span_days: 2,
            child_level: 50,
            children: vec![],
            parents: vec![],
        },
        // Inactive account 99 outside the profile must contribute nothing.
        RoomObs {
            account: 99,
            room: 999,
            is_space: false,
            members: 500,
            msgs_in_window: 500,
            observed_span_days: 1,
            child_level: 0,
            children: vec![],
            parents: vec![],
        },
    ];
    let people = vec![
        // Own account 1's user_id in room 20 -> folds into Account edge, not Person.
        PersonObs {
            account: 1,
            person: 100,
            room: 20,
            msgs_in_window: 12,
        },
        // Shared observation of person 300 in room 20 -> max(20, 15) = 20, not 35.
        PersonObs {
            account: 1,
            person: 300,
            room: 20,
            msgs_in_window: 20,
        },
        PersonObs {
            account: 2,
            person: 300,
            room: 20,
            msgs_in_window: 15,
        },
        // Stale PersonObs from account 1 for room 21 (which only account 2 joined) -> ignored!
        PersonObs {
            account: 1,
            person: 301,
            room: 21,
            msgs_in_window: 500,
        },
        // Inactive account 99's person observation -> ignored!
        PersonObs {
            account: 99,
            person: 302,
            room: 20,
            msgs_in_window: 999,
        },
    ];

    let graph = build_graph(&active, &rooms, &people, &default_filter());

    // NM-1: Inactive account 99, room 999, person 302, stale person 301 all excluded.
    assert!(find_node(&graph, NodeKind::Account, 99).is_none());
    assert!(find_node(&graph, NodeKind::Room, 999).is_none());
    assert!(find_node(&graph, NodeKind::Person, 301).is_none());
    assert!(find_node(&graph, NodeKind::Person, 302).is_none());
    // Own user 100 never appears as a Person node; folds into Account(1) -> Room(20).
    assert!(find_node(&graph, NodeKind::Person, 100).is_none());
    let own_edge = find_member_edge(&graph, NodeKind::Account, 1, 20).expect("own account edge");
    assert_eq!(own_edge.msgs_in_window, 12);

    // NM-5: Space 10 merged as Space (OR); Room 20 takes max(100,120)=120, max(70,56)=70.
    let space10 = find_node(&graph, NodeKind::Space, 10).expect("space 10");
    assert_eq!(space10.seen_by, vec![1, 2]);
    assert_eq!(
        space10.member_score,
        score_log(space10.members, MEMBER_SCORE_CEILING)
    );
    assert_eq!(space10.activity_score, 0);

    let room20 = find_node(&graph, NodeKind::Room, 20).expect("room 20");
    assert_eq!(room20.seen_by, vec![1, 2]);
    assert_eq!(room20.members, 120);
    assert_eq!(room20.msgs_in_window, 70);
    // Window Days7 (7d), merged span max(7,14)=14 -> clamped to 7 -> 70*10/7 = 100 tenths/day.
    assert_eq!(room20.msgs_per_day_tenths, 100);
    assert_eq!(room20.member_score, score_log(120, MEMBER_SCORE_CEILING));
    assert_eq!(
        room20.activity_score,
        score_log(100, ACTIVITY_SCORE_CEILING)
    );

    // Shared person 300 takes max(20, 15) = 20, not sum 35.
    let p300_edge = find_member_edge(&graph, NodeKind::Person, 300, 20).expect("person 300 edge");
    assert_eq!(p300_edge.msgs_in_window, 20);

    // NM-2 & NM-3: Space 10 -> Room 20 is Canonical; Space 11 -> Room 20 is Listed;
    // Space 10 <-> Space 11 are opposing arcs.
    let e_10_20 = find_space_edge(&graph, 10, 20).expect("10 -> 20");
    assert_eq!(e_10_20.kind, SpaceEdgeKind::Canonical);
    assert!(!e_10_20.has_opposite);

    let e_11_20 = find_space_edge(&graph, 11, 20).expect("11 -> 20");
    assert_eq!(e_11_20.kind, SpaceEdgeKind::Listed);
    assert!(!e_11_20.has_opposite);

    let e_10_11 = find_space_edge(&graph, 10, 11).expect("10 -> 11");
    assert_eq!(e_10_11.kind, SpaceEdgeKind::Canonical);
    assert!(e_10_11.has_opposite);

    let e_11_10 = find_space_edge(&graph, 11, 10).expect("11 -> 10");
    assert_eq!(e_11_10.kind, SpaceEdgeKind::Listed);
    assert!(e_11_10.has_opposite);

    // NM-11: Canonical hull of Space 10 holds Space 10, Space 11, Room 20;
    // Space 11 has no canonical children so its hull is just [Space 11].
    assert_eq!(
        canonical_hull_members(&graph, 10),
        vec![
            NodeRef {
                kind: NodeKind::Space,
                id: 10
            },
            NodeRef {
                kind: NodeKind::Space,
                id: 11
            },
            NodeRef {
                kind: NodeKind::Room,
                id: 20
            },
        ]
    );
    assert_eq!(
        canonical_hull_members(&graph, 11),
        vec![NodeRef {
            kind: NodeKind::Space,
            id: 11
        }]
    );
    assert_eq!(canonical_hull_members(&graph, 20), Vec::new());

    // NM-6: Filtering to account 1 drops account 2 and room 21, keeping shared seen_by.
    let filtered = build_graph(
        &active,
        &rooms,
        &people,
        &Filter {
            account: Some(1),
            ..default_filter()
        },
    );
    assert!(find_node(&filtered, NodeKind::Account, 2).is_none());
    assert!(find_node(&filtered, NodeKind::Room, 21).is_none());
    for node in &filtered.nodes {
        assert!(node.seen_by.contains(&1));
    }
}

/// NM-9: Daily rate normalization distinguishes 40 msg/day in 24h from
/// 4 msg/day over 365d, handles 0 `observed_span_days` safely, and saturates.
#[test]
fn rate_normalization_and_log_scores() {
    let busy_24h = rate_tenths_per_day(40, ActivityWindow::Hours24, 1);
    let slow_all = rate_tenths_per_day(1460, ActivityWindow::All, 365);
    assert_eq!(busy_24h, 400);
    assert_eq!(slow_all, 40);
    assert!(
        score_log(busy_24h, ACTIVITY_SCORE_CEILING) > score_log(slow_all, ACTIVITY_SCORE_CEILING)
    );
    assert_eq!(rate_tenths_per_day(10, ActivityWindow::Days7, 0), 100);
    assert_eq!(rate_tenths_per_day(14, ActivityWindow::Days7, 30), 20);
    assert_eq!(
        rate_tenths_per_day(u64::MAX, ActivityWindow::Hours24, 1),
        u64::MAX
    );
    assert_eq!(score_log(0, 500), 0);
    assert_eq!(score_log(500, 500), 1000);
    assert_eq!(score_log(1, 0), 1000);
    assert_eq!(score_log(0, 0), 0);
}

/// NM-10: Multi-account open decision refuses to guess when 2+ active
/// accounts see a room under `All accounts`.
#[test]
fn open_room_decision_exact_cases() {
    assert_eq!(
        open_room_decision(&[1, 2], &[2, 1, 99], None),
        OpenDecision::ChooseAccount(vec![1, 2])
    );
    assert_eq!(
        open_room_decision(&[1, 2], &[2, 1], Some(2)),
        OpenDecision::OpenAs(2)
    );
    assert_eq!(
        open_room_decision(&[1, 2], &[2], None),
        OpenDecision::OpenAs(2)
    );
    assert_eq!(
        open_room_decision(&[1, 2], &[2], Some(1)),
        OpenDecision::Unavailable
    );
    assert_eq!(
        open_room_decision(&[1, 2], &[99], None),
        OpenDecision::Unavailable
    );
}

/// NM-12 & NM-13: Wrap-around keyboard stepping and toolbar mode cycles.
#[test]
fn selection_stepping_and_toolbar_cycles() {
    let nodes = vec![
        NodeRef {
            kind: NodeKind::Account,
            id: 1,
        },
        NodeRef {
            kind: NodeKind::Space,
            id: 10,
        },
        NodeRef {
            kind: NodeKind::Room,
            id: 20,
        },
        NodeRef {
            kind: NodeKind::Space,
            id: 11,
        },
    ];
    assert_eq!(step_selection(&[], None, StepDir::Next), None);
    assert_eq!(step_selection(&nodes, None, StepDir::Next), Some(nodes[0]));
    assert_eq!(step_selection(&nodes, None, StepDir::Prev), Some(nodes[3]));
    assert_eq!(
        step_selection(&nodes, Some(nodes[3]), StepDir::Next),
        Some(nodes[0])
    );
    assert_eq!(
        step_selection(&nodes, Some(nodes[0]), StepDir::Prev),
        Some(nodes[3])
    );
    assert_eq!(
        step_selection(&nodes, Some(nodes[1]), StepDir::SpaceNext),
        Some(nodes[3])
    );
    assert_eq!(
        step_selection(&nodes, Some(nodes[3]), StepDir::SpaceNext),
        Some(nodes[1])
    );
    assert_eq!(
        step_selection(&[nodes[0], nodes[2]], None, StepDir::SpaceNext),
        None
    );

    assert_eq!(window_days(ActivityWindow::Hours24), 1);
    assert_eq!(window_days(ActivityWindow::Days7), 7);
    assert_eq!(window_days(ActivityWindow::Days30), 30);
    assert_eq!(window_days(ActivityWindow::All), 365);

    assert_eq!(next_size_mode(SizeMode::Dual), SizeMode::Members);
    assert_eq!(next_size_mode(SizeMode::Members), SizeMode::Activity);
    assert_eq!(next_size_mode(SizeMode::Activity), SizeMode::Dual);

    assert_eq!(cycle_label_mode(LabelMode::Auto), LabelMode::All);
    assert_eq!(cycle_label_mode(LabelMode::All), LabelMode::None);
    assert_eq!(cycle_label_mode(LabelMode::None), LabelMode::Auto);
}

fn arb_window() -> impl Strategy<Value = ActivityWindow> {
    prop_oneof![
        Just(ActivityWindow::Hours24),
        Just(ActivityWindow::Days7),
        Just(ActivityWindow::Days30),
        Just(ActivityWindow::All),
    ]
}

fn arb_level() -> impl Strategy<Value = i64> {
    prop_oneof![Just(i64::MIN), Just(i64::MAX), -10i64..=100,]
}

fn arb_parent_claim() -> impl Strategy<Value = ParentClaim> {
    (10u64..16, any::<bool>(), arb_level()).prop_map(|(space, canonical, sender_level)| {
        ParentClaim {
            space,
            canonical,
            sender_level,
        }
    })
}

fn arb_room_obs() -> impl Strategy<Value = RoomObs> {
    (
        1u64..=4,
        10u64..16,
        any::<bool>(),
        0u64..800,
        0u64..2000,
        prop_oneof![Just(0u64), 1u64..400],
        arb_level(),
        prop::collection::vec(10u64..16, 0..4),
        prop::collection::vec(arb_parent_claim(), 0..3),
    )
        .prop_map(
            |(
                account,
                room,
                is_space,
                members,
                msgs_in_window,
                observed_span_days,
                child_level,
                children,
                parents,
            )| RoomObs {
                account,
                room,
                is_space,
                members,
                msgs_in_window,
                observed_span_days,
                child_level,
                children,
                parents,
            },
        )
}

fn arb_person_obs() -> impl Strategy<Value = PersonObs> {
    (1u64..=4, 100u64..112, 10u64..16, 0u64..500).prop_map(
        |(account, person, room, msgs_in_window)| PersonObs {
            account,
            person,
            room,
            msgs_in_window,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Randomized structural invariants NM-1..NM-9 across arbitrary profiles,
    /// filters, caps, cycles, and own-account overlaps.
    #[test]
    fn graph_invariants_hold_for_random_inputs(
        active_ids in prop::collection::vec(1u64..=3, 0..4),
        rooms in prop::collection::vec(arb_room_obs(), 0..14),
        people in prop::collection::vec(arb_person_obs(), 0..20),
        account_filter in prop_oneof![Just(None), (1u64..=4).prop_map(Some)],
        window in arb_window(),
        show_hierarchy in any::<bool>(),
        show_people in any::<bool>(),
        max_per_room in 0usize..=4,
        max_total in 0usize..=6,
    ) {
        let active: Vec<AccountObs> = active_ids
            .iter()
            .map(|&account| AccountObs {
                account,
                user_id: 99 + account, // overlaps 100..=102 in arb_person_obs
            })
            .collect();
        let filter = Filter {
            account: account_filter,
            window,
            show_hierarchy,
            show_people,
            max_people_per_room: max_per_room,
            max_people_total: max_total,
            kept: Vec::new(),
        };
        let graph = build_graph(&active, &rooms, &people, &filter);

        let active_set: BTreeSet<u64> = active.iter().map(|a| a.account).collect();
        let own_users: BTreeSet<u64> = active.iter().map(|a| a.user_id).collect();

        // NM-4: strict sorting & uniqueness on nodes, seen_by, edges.
        for pair in graph.nodes.windows(2) {
            let a = (kind_rank(pair[0].kind), pair[0].id);
            let b = (kind_rank(pair[1].kind), pair[1].id);
            prop_assert!(a < b);
        }
        let mut node_set = BTreeSet::new();
        for node in &graph.nodes {
            prop_assert!(node_set.insert((kind_rank(node.kind), node.id)));
            for pair in node.seen_by.windows(2) {
                prop_assert!(pair[0] < pair[1]);
            }
            // NM-1: active profile boundary & own-user suppression.
            for &acct in &node.seen_by {
                prop_assert!(active_set.contains(&acct));
            }
            if node.kind == NodeKind::Account {
                prop_assert!(active_set.contains(&node.id));
            }
            if node.kind == NodeKind::Person {
                prop_assert!(!own_users.contains(&node.id));
            }
            // NM-6: single-account filter.
            if let Some(a) = account_filter {
                prop_assert!(node.seen_by.contains(&a));
                if node.kind == NodeKind::Account {
                    prop_assert_eq!(node.id, a);
                }
            }
            // NM-9: score bounds.
            prop_assert!(node.member_score <= 1000);
            prop_assert!(node.activity_score <= 1000);
            if node.kind != NodeKind::Room {
                prop_assert_eq!(node.msgs_per_day_tenths, 0);
                prop_assert_eq!(node.activity_score, 0);
            }
            // D1273: spaces are sized by their members as rooms are, people
            // and accounts aren't.
            let of_members = match node.kind {
                NodeKind::Room | NodeKind::Space => score_log(node.members, MEMBER_SCORE_CEILING),
                NodeKind::Account | NodeKind::Person => 0,
            };
            prop_assert_eq!(node.member_score, of_members);
        }

        // NM-2, NM-3, NM-4, NM-7: space edges.
        if !show_hierarchy {
            prop_assert!(graph.space_edges.is_empty());
        }
        let space_edge_pairs: BTreeSet<(u64, u64)> = graph
            .space_edges
            .iter()
            .map(|e| (e.parent, e.child))
            .collect();
        prop_assert_eq!(space_edge_pairs.len(), graph.space_edges.len());
        for pair in graph.space_edges.windows(2) {
            prop_assert!((pair[0].parent, pair[0].child) < (pair[1].parent, pair[1].child));
        }
        for edge in &graph.space_edges {
            prop_assert_ne!(edge.parent, edge.child);
            prop_assert_eq!(
                edge.has_opposite,
                space_edge_pairs.contains(&(edge.child, edge.parent))
            );
            prop_assert!(node_set.contains(&(kind_rank(NodeKind::Space), edge.parent)));
            prop_assert!(
                node_set.contains(&(kind_rank(NodeKind::Space), edge.child))
                    || node_set.contains(&(kind_rank(NodeKind::Room), edge.child))
            );
        }

        // NM-4, NM-7, NM-8: member edges and people caps.
        let mut person_edges_per_room: BTreeMap<u64, usize> = BTreeMap::new();
        let mut connected_people: BTreeSet<u64> = BTreeSet::new();
        for pair in graph.member_edges.windows(2) {
            let a = (kind_rank(pair[0].member_kind), pair[0].member, pair[0].room);
            let b = (kind_rank(pair[1].member_kind), pair[1].member, pair[1].room);
            prop_assert!(a < b);
        }
        for edge in &graph.member_edges {
            prop_assert!(
                edge.member_kind == NodeKind::Account || edge.member_kind == NodeKind::Person
            );
            prop_assert!(node_set.contains(&(kind_rank(edge.member_kind), edge.member)));
            prop_assert!(
                node_set.contains(&(kind_rank(NodeKind::Space), edge.room))
                    || node_set.contains(&(kind_rank(NodeKind::Room), edge.room))
            );
            if edge.member_kind == NodeKind::Person {
                *person_edges_per_room.entry(edge.room).or_default() += 1;
                connected_people.insert(edge.member);
            }
        }
        let emitted_people: Vec<u64> = graph
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Person)
            .map(|n| n.id)
            .collect();
        if !show_people || max_per_room == 0 || max_total == 0 {
            prop_assert!(emitted_people.is_empty());
            prop_assert!(connected_people.is_empty());
        }
        prop_assert!(emitted_people.len() <= max_total);
        // D1071: per-room Person edges are bounded by max_total (every emitted
        // person keeps all their candidate edges across emitted rooms).
        for &count in person_edges_per_room.values() {
            prop_assert!(count <= max_total);
        }
        for p in &emitted_people {
            prop_assert!(connected_people.contains(p));
        }

        // D1071 second check: for every emitted person and every emitted room/space,
        // if any active account observed that room and observed that person in it,
        // the edge MUST be emitted (never stripped by another room's Stage-1 cap),
        // and Person.msgs_in_window MUST equal the sum of msgs_in_window over
        // that person's emitted MemberEdges (D1273).
        let emitted_people_set: BTreeSet<u64> = emitted_people.iter().copied().collect();
        let emitted_rooms_set: BTreeSet<u64> = graph
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Room || n.kind == NodeKind::Space)
            .map(|n| n.id)
            .collect();
        let acct_rooms: BTreeSet<(u64, u64)> = rooms
            .iter()
            .filter(|r| active_set.contains(&r.account))
            .map(|r| (r.account, r.room))
            .collect();
        let emitted_person_edges: BTreeMap<(u64, u64), u64> = graph
            .member_edges
            .iter()
            .filter(|e| e.member_kind == NodeKind::Person)
            .map(|e| ((e.member, e.room), e.msgs_in_window))
            .collect();
        // Everybody else whom an active account that is shown sees in an
        // emitted room.
        let seen_people: BTreeSet<u64> = people
            .iter()
            .filter(|po| {
                account_filter.is_none_or(|only| only == po.account)
                    && acct_rooms.contains(&(po.account, po.room))
                    && emitted_rooms_set.contains(&po.room)
                    && !own_users.contains(&po.person)
            })
            .map(|po| po.person)
            .collect();
        for po in &people {
            if active_set.contains(&po.account)
                && acct_rooms.contains(&(po.account, po.room))
                && emitted_people_set.contains(&po.person)
                && emitted_rooms_set.contains(&po.room)
            {
                prop_assert!(
                    emitted_person_edges.contains_key(&(po.person, po.room)),
                    "emitted person {} missing candidate edge to emitted room {}",
                    po.person,
                    po.room
                );
            }
        }
        for node in graph.nodes.iter().filter(|n| n.kind == NodeKind::Person) {
            let all_edge_msgs = graph
                .member_edges
                .iter()
                .filter(|e| e.member_kind == NodeKind::Person && e.member == node.id)
                .map(|e| e.msgs_in_window)
                .fold(0, u64::saturating_add);
            prop_assert_eq!(node.msgs_in_window, all_edge_msgs);
        }

        // D1273: a person who is kept stays wherever there is a place for
        // anybody, and keeping somebody who isn't there changes nothing.
        let places = show_people && max_per_room > 0 && max_total > 0;
        for &person in &seen_people {
            let keeps = Filter { kept: vec![person], ..filter };
            let with = build_graph(&active, &rooms, &people, &keeps);
            let shown = find_node(&with, NodeKind::Person, person).is_some();
            prop_assert_eq!(shown, places);
        }
        let keeps = Filter { kept: vec![99_999, 99_998], ..filter };
        prop_assert_eq!(&build_graph(&active, &rooms, &people, &keeps), &graph);
        // D1298: so do several, in any order, where the limits have room for
        // all of them, and where they don't the map is no fuller than it may be.
        let mut several: Vec<u64> = seen_people.iter().copied().step_by(2).collect();
        let keeps = Filter { kept: several.clone(), ..filter };
        let with = build_graph(&active, &rooms, &people, &keeps);
        let shown = |of: &NetworkGraph| {
            let people = of.nodes.iter().filter(|n| n.kind == NodeKind::Person);
            people.map(|n| n.id).collect::<BTreeSet<_>>()
        };
        prop_assert!(shown(&with).len() <= max_total);
        if show_people && several.len() <= max_per_room && several.len() <= max_total {
            prop_assert!(several.iter().all(|person| shown(&with).contains(person)));
        }
        several.reverse();
        let keeps = Filter { kept: several, ..filter };
        prop_assert_eq!(&build_graph(&active, &rooms, &people, &keeps), &with);

        // Order independence: reversing room/person input order yields the exact same graph.
        let mut rev_rooms = rooms.clone();
        rev_rooms.reverse();
        let mut rev_people = people.clone();
        rev_people.reverse();
        let rev_graph = build_graph(&active, &rev_rooms, &rev_people, &filter);
        prop_assert_eq!(graph, rev_graph);
    }

    /// NM-9: `score_log` is bounded in `0..=1000` and monotone in `value`.
    #[test]
    fn score_log_is_bounded_and_monotone(a in any::<u64>(), b in any::<u64>(), ceil in any::<u64>()) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let slo = score_log(lo, ceil);
        let shi = score_log(hi, ceil);
        prop_assert!(slo <= 1000);
        prop_assert!(shi <= 1000);
        prop_assert!(slo <= shi);
    }

    /// NM-9: `rate_tenths_per_day` is monotone in `msgs_in_window` and never panics
    /// even for `observed_span_days == 0` or `u64::MAX`.
    #[test]
    fn rate_tenths_is_monotone_in_messages(
        m1 in any::<u64>(),
        m2 in any::<u64>(),
        window in arb_window(),
        span in prop_oneof![Just(0u64), 1u64..=500, Just(u64::MAX)],
    ) {
        let (lo, hi) = if m1 <= m2 { (m1, m2) } else { (m2, m1) };
        prop_assert!(
            rate_tenths_per_day(lo, window, span) <= rate_tenths_per_day(hi, window, span)
        );
    }

    /// NM-10: `open_room_decision` returns only accounts present in both `active`
    /// and `seen_by`, obeys `filter`, and never guesses when 2+ accounts qualify.
    #[test]
    fn open_room_decision_obeys_d11(
        active in prop::collection::vec(1u64..=6, 0..6),
        seen_by in prop::collection::vec(1u64..=6, 0..6),
        filter in prop_oneof![Just(None), (1u64..=6).prop_map(Some)],
    ) {
        let expected: Vec<u64> = active
            .iter()
            .copied()
            .filter(|a| seen_by.contains(a) && filter.is_none_or(|f| f == *a))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let got = open_room_decision(&active, &seen_by, filter);
        match expected.as_slice() {
            [] => prop_assert_eq!(got, OpenDecision::Unavailable),
            [only] => prop_assert_eq!(got, OpenDecision::OpenAs(*only)),
            many => prop_assert_eq!(got, OpenDecision::ChooseAccount(many.to_vec())),
        }
    }

    /// NM-11 & NM-12: `canonical_hull_members` holds only canonical children of the
    /// space plus the space itself, and `step_selection` always returns a present node.
    #[test]
    fn hulls_and_stepping_match_built_graph(
        active_ids in prop::collection::vec(1u64..=3, 1..4),
        rooms in prop::collection::vec(arb_room_obs(), 0..10),
        people in prop::collection::vec(arb_person_obs(), 0..10),
        space_id in 10u64..16,
    ) {
        let active: Vec<AccountObs> = active_ids
            .iter()
            .map(|&account| AccountObs {
                account,
                user_id: 99 + account,
            })
            .collect();
        let graph = build_graph(&active, &rooms, &people, &default_filter());
        let hull = canonical_hull_members(&graph, space_id);
        let has_space = graph
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::Space && n.id == space_id);
        if has_space {
            let expected_space = NodeRef {
                kind: NodeKind::Space,
                id: space_id,
            };
            prop_assert!(hull.contains(&expected_space));
            for pair in hull.windows(2) {
                prop_assert!(
                    (kind_rank(pair[0].kind), pair[0].id) < (kind_rank(pair[1].kind), pair[1].id)
                );
            }
            for member in &hull {
                if *member == expected_space {
                    continue;
                }
                let is_canon = graph.space_edges.iter().any(|e| {
                    e.parent == space_id
                        && e.child == member.id
                        && e.kind == SpaceEdgeKind::Canonical
                });
                prop_assert!(is_canon);
            }
        } else {
            prop_assert_eq!(hull, Vec::new());
        }
        let refs: Vec<NodeRef> = graph
            .nodes
            .iter()
            .map(|n| NodeRef {
                kind: n.kind,
                id: n.id,
            })
            .collect();
        for dir in [StepDir::Next, StepDir::Prev, StepDir::SpaceNext, StepDir::SpacePrev] {
            if let Some(chosen) = step_selection(&refs, refs.first().copied(), dir) {
                prop_assert!(refs.contains(&chosen));
                if matches!(dir, StepDir::SpaceNext | StepDir::SpacePrev) {
                    prop_assert_eq!(chosen.kind, NodeKind::Space);
                }
            }
        }
    }
}

/// D1071 deterministic second check: a person who loses Stage 1 in room A (high
/// activity) but wins Stage 1 in room B keeps BOTH edges and carries all they
/// wrote in both (D1273); at equal activity, shared-room count
/// breaks ties ahead of lower opaque ID.
#[test]
fn d1071_cross_room_edges_and_shared_room_tiebreak() {
    let active = vec![AccountObs {
        account: 1,
        user_id: 999,
    }];
    let rooms = vec![
        RoomObs {
            account: 1,
            room: 10,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        },
        RoomObs {
            account: 1,
            room: 20,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        },
    ];
    // Room 10: person 50 (100 msgs) beats person 40 (80 msgs) with per_room = 1.
    // Room 20: person 40 (0 msgs, 2 shared rooms) beats person 10 (0 msgs, 1 room)
    // despite 40 > 10.
    let people = vec![
        PersonObs {
            account: 1,
            person: 50,
            room: 10,
            msgs_in_window: 100,
        },
        PersonObs {
            account: 1,
            person: 40,
            room: 10,
            msgs_in_window: 80,
        },
        PersonObs {
            account: 1,
            person: 40,
            room: 20,
            msgs_in_window: 0,
        },
        PersonObs {
            account: 1,
            person: 10,
            room: 20,
            msgs_in_window: 0,
        },
    ];
    let filter = Filter {
        account: None,
        window: ActivityWindow::Days7,
        show_hierarchy: true,
        show_people: true,
        max_people_per_room: 1,
        max_people_total: 10,
        kept: Vec::new(),
    };
    let graph = build_graph(&active, &rooms, &people, &filter);
    let p40 = graph
        .nodes
        .iter()
        .find(|n| n.kind == NodeKind::Person && n.id == 40)
        .expect("bridge person 40 wins Stage 1 in room 20 over lower-ID single-room person 10");
    assert_eq!(
        p40.msgs_in_window, 80,
        "what they wrote in room 10 counts though they have no place there"
    );
    let p40_rooms: Vec<u64> = graph
        .member_edges
        .iter()
        .filter(|e| e.member_kind == NodeKind::Person && e.member == 40)
        .map(|e| e.room)
        .collect();
    assert_eq!(p40_rooms, vec![10, 20]);
    assert!(
        !graph
            .nodes
            .iter()
            .any(|n| n.kind == NodeKind::Person && n.id == 10)
    );
}

/// D1273: who wrote most in all rooms together has a place before who wrote
/// most in one.
#[test]
fn people_rank_by_all_their_messages() {
    let active = vec![AccountObs {
        account: 1,
        user_id: 999,
    }];
    let rooms: Vec<RoomObs> = (10..13)
        .map(|room| RoomObs {
            account: 1,
            room,
            is_space: false,
            members: 5,
            msgs_in_window: 0,
            observed_span_days: 7,
            child_level: 50,
            children: vec![],
            parents: vec![],
        })
        .collect();
    let wrote = |person, room, msgs_in_window| PersonObs {
        account: 1,
        person,
        room,
        msgs_in_window,
    };
    let people = vec![
        wrote(50, 10, 50),
        wrote(60, 10, 40),
        wrote(60, 11, 40),
        wrote(60, 12, 40),
    ];
    let one = Filter {
        max_people_total: 1,
        ..default_filter()
    };
    let shown = |filter: &Filter| {
        let graph = build_graph(&active, &rooms, &people, filter);
        let people = graph.nodes.into_iter();
        people
            .filter(|node| node.kind == NodeKind::Person)
            .map(|node| (node.id, node.msgs_in_window))
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&one), [(60, 120)]);
    let kept = Filter {
        kept: vec![50],
        ..one
    };
    assert_eq!(shown(&kept), [(50, 50)]);
}
