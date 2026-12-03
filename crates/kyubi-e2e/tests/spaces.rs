// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the space browser's hierarchy path against the throwaway tuwunel
//! ([features-and-mscs.md, Spaces](../../../docs/features-and-mscs.md#spaces)):
//! kyubi's account pages the seeded space `team` (MSC2946) through its own
//! actor under the core's permit, joins a child over its `via` servers,
//! and "browse as" a second account pages the same space through that
//! account's actor.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use eyeball_im::Vector;
use kyubi_core::layout::AcctRef;
use kyubi_core::space::{BrowserContext, browse_as, hierarchy_permit};
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::spaces::{
    HierarchyUpdate, Membership, Paging, SpaceChild, SpaceRef, SpaceTarget, join_reply,
};
use matrix_sdk::ruma::api::client::room::create_room::v3::{Request as CreateRoom, RoomPreset};
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;

use super::real::{Kyubi, fixture};

/// The children a browser shows, from the updates kyubi's actor sent for
/// it.
fn children(kyubi: &Kyubi, browser: u64) -> Vector<SpaceChild> {
    let mut rows = Vector::new();
    for (b, update) in &kyubi.hierarchy {
        if *b == browser
            && let HierarchyUpdate::Rooms(diffs) = update
        {
            for diff in diffs.iter().cloned() {
                diff.apply(&mut rows);
            }
        }
    }
    rows
}

/// The browser's last paging state.
fn paging(kyubi: &Kyubi, browser: u64) -> Option<Paging> {
    kyubi.hierarchy.iter().rev().find_map(|(b, u)| match u {
        HierarchyUpdate::Paging(p) if *b == browser => Some(*p),
        _ => None,
    })
}

/// The space's handle, from the browser's `Opened` update.
fn handle(kyubi: &Kyubi, browser: u64) -> Option<SpaceRef> {
    kyubi.hierarchy.iter().find_map(|(b, u)| match u {
        HierarchyUpdate::Opened { handle, .. } if *b == browser => Some(handle.clone()),
        _ => None,
    })
}

/// T1a: `peer-a`, who made `team`, adds a public room `annex` to it.
/// kyubi-a opens a browser on `team` through its own actor and pages it
/// under its permit: `planning`, which it joined, and `annex`, which it did
/// not. It joins `annex` from the browser, over the `via` servers of its
/// `m.space.child` event, and the browser then shows it joined. Browsing
/// as kyubi-b opens the same space on kyubi-b's actor from the handle
/// kyubi-a's browser gave, and kyubi-b's permit pages it there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_pages_a_space_joins_a_child_and_browses_as_another_account() {
    let fixture = fixture();

    // peer-a adds a public child to the seeded space.
    let owner = fixture.user("peer-a").expect("peer-a");
    let owner = Peer::login(&fixture.homeserver, &owner.localpart, &owner.password, None)
        .await
        .expect("peer-a logs in");
    owner.sync_once().await.expect("peer-a syncs");
    let annex_name = format!("annex-{}", fixture.run_id);
    let mut create = CreateRoom::new();
    create.name = Some(annex_name.clone());
    create.preset = Some(RoomPreset::PublicChat);
    let annex = owner
        .client()
        .create_room(create)
        .await
        .expect("peer-a creates the annex")
        .room_id()
        .to_owned();
    let team = fixture.room("team").expect("the seeded space");
    let server = owner
        .user_id()
        .expect("peer-a is logged in")
        .server_name()
        .to_owned();
    owner
        .client()
        .get_room(&team.room_id)
        .expect("peer-a is in team")
        .send_state_event_for_key(&annex, SpaceChildEventContent::new(vec![server]))
        .await
        .expect("peer-a adds the annex to team");

    // kyubi-a browses team, as the space browser does for (account 1,
    // space 7).
    let mut a = Kyubi::login_as(&fixture, "kyubi-a", "spaces-a").await;
    a.until("team in kyubi-a's room list", |k| {
        k.rooms.iter().any(|e| e.name == "team")
    })
    .await;
    let team_key = a
        .rooms
        .iter()
        .find(|e| e.name == "team")
        .map(|e| e.room)
        .expect("team is listed");
    let one = AcctRef::new(1);
    let two = AcctRef::new(2);
    let context = BrowserContext {
        account: one,
        space: 7,
    };
    a.handle
        .command(Command::OpenHierarchy {
            browser: 11,
            target: SpaceTarget::Room(team_key),
            account: one,
            space: 7,
        })
        .expect("the actor takes commands");
    let permit = hierarchy_permit(Some(context), one, 7).expect("kyubi-a's own permit");
    a.handle
        .command(Command::PageHierarchy {
            browser: 11,
            permit,
        })
        .expect("the actor takes commands");
    a.until("team's children through kyubi-a", |k| {
        children(k, 11).len() >= 2 && matches!(paging(k, 11), Some(Paging::Idle { .. }))
    })
    .await;
    let rows = children(&a, 11);
    let planning = rows
        .iter()
        .find(|c| c.name == "planning")
        .expect("planning is a child");
    assert_eq!(planning.membership, Membership::Joined);
    assert!(!planning.is_space);
    let annex_row = rows
        .iter()
        .find(|c| c.name == annex_name)
        .expect("the annex is a child")
        .clone();
    assert_eq!(annex_row.membership, Membership::None);

    // Join the annex from the browser.
    let (done, joined) = join_reply();
    a.handle
        .command(Command::JoinChild {
            browser: 11,
            room: annex_row.room,
            done,
        })
        .expect("the actor takes commands");
    joined
        .await
        .expect("the actor answers")
        .expect("kyubi-a joins the annex over its via servers");
    a.until("the annex shown as joined", |k| {
        children(k, 11)
            .iter()
            .any(|c| c.room == annex_row.room && c.membership == Membership::Joined)
    })
    .await;

    // Browse as kyubi-b: the core re-targets the panel, kyubi-a's browser
    // closes, and the space opens on kyubi-b's actor from its handle.
    let handle = handle(&a, 11).expect("the browser's handle");
    let next = browse_as(context, two);
    assert!(
        hierarchy_permit(Some(next), one, 7).is_none(),
        "kyubi-a may no longer page for the panel"
    );
    a.handle
        .command(Command::CloseHierarchy { browser: 11 })
        .expect("the actor takes commands");
    let mut b = Kyubi::login_as(&fixture, "kyubi-b", "spaces-b").await;
    b.handle
        .command(Command::OpenHierarchy {
            browser: 12,
            target: SpaceTarget::Ref(handle),
            account: two,
            space: 7,
        })
        .expect("the actor takes commands");
    let permit = hierarchy_permit(Some(next), two, 7).expect("kyubi-b's permit");
    b.handle
        .command(Command::PageHierarchy {
            browser: 12,
            permit,
        })
        .expect("the actor takes commands");
    b.until("team's children through kyubi-b", |k| {
        children(k, 12).iter().any(|c| c.name == "planning")
    })
    .await;
}
