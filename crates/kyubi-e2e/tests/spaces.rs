// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, the space browser's hierarchy path against the throwaway tuwunel
//! ([features-and-mscs.md, Spaces](../../../docs/features-and-mscs.md#spaces)):
//! kyubi's account pages the seeded space `team` (MSC2946) through its own
//! actor under the core's permit, joins a child over its `via` servers,
//! and "browse as" a second account pages the same space through that
//! account's actor; and an account the core's permit names adds a room to
//! a space and removes it again (D63, RL-7, RL-15).
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use eyeball_im::Vector;
use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{EditorFacts, space_edit_permit, space_editors};
use kyubi_core::space::{BrowserContext, browse_as, hierarchy_permit};
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::space_edits::{EditorLocal, SpaceEdit, SpaceEditError};
use kyubi_matrix::account::spaces::{
    HierarchyUpdate, JoinedRoom, Membership, Paging, SpaceChild, SpaceRef, SpaceTarget, join_reply,
    space_reply,
};
use matrix_sdk::deserialized_responses::RawAnySyncOrStrippedState;
use matrix_sdk::ruma::api::client::room::create_room::v3::{
    CreationContent, Request as CreateRoom, RoomPreset,
};
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::space::child::SpaceChildEventContent;
use matrix_sdk::ruma::room::RoomType;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{Int, OwnedRoomId};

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
    // Wait for the two rows by name, not for a count: the SDK pushes a
    // page's children one diff at a time, the actor's forwarding task sends
    // them as it sees them, and the paging state can arrive between two of
    // them. The annex sorts last, its `m.space.child` event being the
    // newest, so a wait for any two rows could end without it.
    a.until("planning and the annex among team's children", |k| {
        let rows = children(k, 11);
        rows.iter().any(|c| c.name == "planning")
            && rows.iter().any(|c| c.name == annex_name)
            && matches!(paging(k, 11), Some(Paging::Idle { .. }))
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

/// The handle of the joined room named `name`, from the account's own
/// report of its joined rooms (`Command::JoinedRooms`, no request).
async fn joined_handle(kyubi: &Kyubi, name: &str) -> Option<SpaceRef> {
    let (done, answer) = space_reply::<Vec<JoinedRoom>>();
    kyubi
        .handle
        .command(Command::JoinedRooms { done })
        .expect("the actor takes commands");
    answer
        .await
        .expect("the actor answers")
        .into_iter()
        .find(|r| r.name == name)
        .map(|r| r.handle)
}

/// What the account's actor reports of `space` for an edit, as the core's
/// candidate for account `account`.
async fn editor(kyubi: &Kyubi, space: &SpaceRef, account: u32) -> EditorFacts {
    let (done, answer) = space_reply::<EditorLocal>();
    kyubi
        .handle
        .command(Command::SpaceEditor {
            space: space.clone(),
            done,
        })
        .expect("the actor takes commands");
    answer
        .await
        .expect("the actor answers")
        .facts(AcctRef::new(account))
}

/// Sends an edit of `space`'s children under `permit` through kyubi's
/// actor.
async fn edit_child(
    kyubi: &Kyubi,
    permit: kyubi_core::room_list::SpaceEditPermit,
    space: &SpaceRef,
    child: &SpaceRef,
    edit: SpaceEdit,
) {
    try_edit_child(kyubi, permit, space, child, edit)
        .await
        .expect("the edit is made");
}

/// Sends an edit as [`edit_child`] does and returns the actor's answer.
async fn try_edit_child(
    kyubi: &Kyubi,
    permit: kyubi_core::room_list::SpaceEditPermit,
    space: &SpaceRef,
    child: &SpaceRef,
    edit: SpaceEdit,
) -> Result<(), SpaceEditError> {
    let (done, answer) = space_reply();
    kyubi
        .handle
        .command(Command::EditSpaceChild {
            permit,
            space: space.clone(),
            child: child.clone(),
            edit,
            done,
        })
        .expect("the actor takes commands");
    answer.await.expect("the actor answers")
}

/// The `via` list of `space`'s `m.space.child` event for `child`, as
/// `peer` reads it after a sync; `None` without one.
async fn via(peer: &Peer, space: &OwnedRoomId, child: &OwnedRoomId) -> Option<Vec<String>> {
    peer.sync_once().await.expect("the peer syncs");
    let raw = peer
        .client()
        .get_room(space)
        .expect("the peer is in the space")
        .get_state_event(StateEventType::SpaceChild, child.as_str())
        .await
        .expect("the peer's store answers")?;
    let value: serde_json::Value = match raw {
        RawAnySyncOrStrippedState::Sync(raw) => raw.deserialize_as().ok()?,
        RawAnySyncOrStrippedState::Stripped(raw) => raw.deserialize_as().ok()?,
    };
    Some(
        value
            .pointer("/content/via")
            .and_then(serde_json::Value::as_array)
            .map_or_else(Vec::new, |v| {
                v.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            }),
    )
}

/// T1a, `spaces::AddChild` and `spaces::RemoveChild` without the view
/// (D63, RL-7, RL-15): peer-a makes a space and a room, invites kyubi-a to
/// both and gives it the level `m.space.child` needs in the space. kyubi-a
/// joins them; its actor reports, from local state, an editor the core
/// offers; the core's permit for it adds the room to the space and then,
/// once kyubi-a's own state shows the child, removes it, and peer-a reads
/// each change. kyubi-b, which has joined
/// neither, is offered nothing and gets no permit.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_space_child_is_added_and_removed_through_the_permitted_account() {
    let fixture = fixture();
    let owner = fixture.user("peer-a").expect("peer-a");
    let kyubi_id = fixture.user("kyubi-a").expect("kyubi-a").user_id.clone();
    let peer = Peer::login(&fixture.homeserver, &owner.localpart, &owner.password, None)
        .await
        .expect("peer-a logs in");
    peer.sync_once().await.expect("peer-a syncs");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let space_name = format!("edits-{}-{stamp}", fixture.run_id);
    let child_name = format!("edits-child-{}-{stamp}", fixture.run_id);
    let mut create = CreateRoom::new();
    create.name = Some(space_name.clone());
    create.invite = vec![kyubi_id.clone()];
    let mut content = CreationContent::new();
    content.room_type = Some(RoomType::Space);
    create.creation_content = Some(Raw::new(&content).expect("creation content"));
    let space_id = peer
        .client()
        .create_room(create)
        .await
        .expect("peer-a creates the space")
        .room_id()
        .to_owned();
    let child_id = peer
        .create_room(&child_name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the room");
    peer.sync_once().await.expect("peer-a syncs");
    peer.client()
        .get_room(&space_id)
        .expect("peer-a is in the space")
        .update_power_levels(vec![(&kyubi_id, Int::from(50))])
        .await
        .expect("peer-a lets kyubi-a send m.space.child");

    let mut a = Kyubi::login_as(&fixture, "kyubi-a", "space-edits-a").await;
    for name in [&space_name, &child_name] {
        a.until("the invite in the room list", |k| {
            k.rooms.iter().any(|e| &e.name == name)
        })
        .await;
        let room = a
            .rooms
            .iter()
            .find(|e| &e.name == name)
            .map(|e| e.room)
            .expect("listed");
        let (done, joined) = tokio::sync::oneshot::channel();
        a.handle
            .command(Command::Join { room, done })
            .expect("the actor takes commands");
        joined
            .await
            .expect("the actor answers")
            .expect("kyubi-a joins");
    }
    let mut space = None;
    let mut child = None;
    for _ in 0..100 {
        space = joined_handle(&a, &space_name).await;
        child = joined_handle(&a, &child_name).await;
        if space.is_some() && child.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let (space, child) = (space.expect("the space"), child.expect("the room"));

    // kyubi-a's report: joined, and at the level the space requires. The
    // power level may arrive a sync after the join.
    let mut facts = editor(&a, &space, 1).await;
    for _ in 0..100 {
        if space_editors(std::slice::from_ref(&facts)) == [0] {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        facts = editor(&a, &space, 1).await;
    }
    let candidates = [facts];
    assert_eq!(space_editors(&candidates), [0], "kyubi-a is offered");
    let permit = space_edit_permit(1, &candidates, AcctRef::new(1)).expect("kyubi-a's permit");
    edit_child(&a, permit, &space, &child, SpaceEdit::Add).await;
    let mut seen = None;
    for _ in 0..100 {
        seen = via(&peer, &space_id, &child_id).await;
        if seen.as_ref().is_some_and(|v| !v.is_empty()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(
        seen.is_some_and(|v| !v.is_empty()),
        "peer-a reads the room as a child of the space"
    );

    // kyubi-a removes the room once its own sync has brought the child
    // event back: until then its state shows no child, and the removal is
    // refused rather than reported as made with nothing sent.
    let mut removal = Err(SpaceEditError::NotAChild);
    for _ in 0..100 {
        let permit = space_edit_permit(1, &candidates, AcctRef::new(1)).expect("kyubi-a's permit");
        removal = try_edit_child(&a, permit, &space, &child, SpaceEdit::Remove).await;
        if !matches!(removal, Err(SpaceEditError::NotAChild)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    removal.expect("kyubi-a's state shows the child, and the removal is made");
    let mut seen = Some(vec!["not yet".to_owned()]);
    for _ in 0..100 {
        seen = via(&peer, &space_id, &child_id).await;
        if seen.as_ref().is_none_or(Vec::is_empty) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(
        seen.is_none_or(|v| v.is_empty()),
        "the child event is emptied: the room is no child any more"
    );

    // kyubi-b has joined neither: offered nothing, and no permit.
    let b = Kyubi::login_as(&fixture, "kyubi-b", "space-edits-b").await;
    let report = editor(&b, &space, 2).await;
    let candidates = [candidates[0], report];
    assert_eq!(space_editors(&candidates), [0], "only kyubi-a is offered");
    assert!(space_edit_permit(1, &candidates, AcctRef::new(2)).is_none());
}
