// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, answering invitations and leaving rooms against the throwaway
//! tuwunel ([ui-and-keyboard.md, Invitations and leaving](../../../docs/ui-and-keyboard.md#invitations-and-leaving);
//! D280, D281): a peer invites kyubi's account, which reads the
//! invitation, accepts it, reads a message in the room and leaves again,
//! and a room that names another as its predecessor is left alone. The
//! next sync brings each new membership, also after the one request kyubi
//! sends itself, which the design assumes (verification.md §95).
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use std::time::Duration;

use kyubi_core::room_list::Membership;
use kyubi_e2e_peer::{Fixture, Peer};
use kyubi_matrix::account::actor::{AccountHandle as _, Command, PageAnswer, page_reply};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::membership::{
    ChangeMembership, MembershipAsk, MembershipChange, MembershipError, MembershipOutcome,
    membership_reply,
};
use kyubi_matrix::account::rows::{RoomKey, RowContent};
use kyubi_matrix::reason::Reason;
use matrix_sdk::ruma::api::client::room::create_room::v3::{
    CreationContent, Request as CreateRoomRequest,
};
use matrix_sdk::ruma::events::room::create::PreviousRoom;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId, RoomId, UserId};
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

/// Asks the actor, and answers what came of it.
async fn ask(
    kyubi: &Kyubi,
    room: RoomKey,
    ask: MembershipAsk,
    confirmed: bool,
) -> MembershipOutcome {
    ask_why(kyubi, room, ask, confirmed, None).await
}

/// [`ask`], with a reason.
async fn ask_why(
    kyubi: &Kyubi,
    room: RoomKey,
    ask: MembershipAsk,
    confirmed: bool,
    why: Option<&str>,
) -> MembershipOutcome {
    let (done, answer) = membership_reply();
    kyubi
        .handle
        .command(Command::ChangeMembership(ChangeMembership {
            room,
            ask,
            confirmed,
            stop: None,
            reason: why.and_then(Reason::given),
            done,
        }))
        .expect("the actor takes commands");
    answer.await.expect("the actor answers")
}

/// The room named `name` once the account's list shows it with
/// `membership`.
async fn listed(kyubi: &mut Kyubi, name: &str, membership: Membership) -> RoomKey {
    let is =
        |e: &&kyubi_matrix::account::rows::RoomEntry| e.name == name && e.membership == membership;
    kyubi
        .until("the room in the list with its membership", |k| {
            k.rooms.iter().any(|e| is(&e))
        })
        .await;
    kyubi
        .rooms
        .iter()
        .find(is)
        .map(|e| e.room)
        .expect("the room is listed")
}

/// Waits until `peer` reads `why` as the reason of `user`'s membership.
async fn told(peer: &Peer, room: &RoomId, user: &UserId, why: &str) {
    let mut reason = None;
    for _ in 0..50 {
        peer.sync_once().await.expect("the peer syncs");
        let told = peer.client().get_room(room).expect("the peer is in it");
        let member = told
            .get_member_no_sync(user)
            .await
            .expect("the store reads");
        reason = member.and_then(|m| m.event().reason().map(str::to_owned));
        if reason.as_deref() == Some(why) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(reason.as_deref(), Some(why));
}

async fn gone(kyubi: &mut Kyubi, room: RoomKey) {
    kyubi
        .until("the room to go from the list", |k| {
            k.rooms.iter().all(|e| e.room != room)
        })
        .await;
}

/// A peer, and the user ID of kyubi's account.
async fn peer_and_own(fixture: &Fixture) -> (Peer, OwnedUserId) {
    let peer = fixture.user("peer-a").expect("peer-a");
    let peer = Peer::login(&fixture.homeserver, &peer.localpart, &peer.password, None)
        .await
        .expect("peer-a logs in");
    let own = fixture.user("kyubi-a").expect("kyubi-a").user_id.clone();
    (peer, own)
}

/// A private room of `peer` that names `predecessor` and invites `own`.
async fn create_successor(
    peer: &Peer,
    name: &str,
    predecessor: OwnedRoomId,
    own: &OwnedUserId,
) -> OwnedRoomId {
    let mut content = CreationContent::new();
    content.predecessor = Some(PreviousRoom::new(predecessor));
    let mut request = CreateRoomRequest::new();
    request.name = Some(name.to_owned());
    request.invite = vec![own.clone()];
    request.creation_content = Some(Raw::new(&content).expect("the content serialises"));
    peer.client()
        .create_room(request)
        .await
        .expect("peer-a creates the later room")
        .room_id()
        .to_owned()
}

/// An invitation is listed and read with who sent it; accepting it joins
/// the room, whose messages arrive; leaving is asked about first, then
/// takes the room off the list. A second invitation is declined. The room is
/// told why, both times (D463).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_accepts_an_invitation_and_leaves_the_room() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "membership").await;
    let (peer, own) = peer_and_own(&fixture).await;
    let name = format!("invited {}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&own))
        .await
        .expect("peer-a creates the room");
    let room = listed(&mut kyubi, &name, Membership::Invited).await;

    let (done, read) = oneshot::channel();
    kyubi
        .handle
        .command(Command::ReadInvitation { room, done })
        .expect("the actor takes commands");
    let invitation = read
        .await
        .expect("the actor answers")
        .expect("the invitation is read");
    assert!(!invitation.space);
    let inviter = invitation.inviter;
    assert_eq!(
        Some(inviter.id.unwrap_or(inviter.name)),
        peer.user_id().map(|u| u.to_string()),
        "it says who sent it"
    );

    // An invited room has no timeline to open, so none to page either.
    kyubi
        .handle
        .command(Command::OpenTimeline {
            room,
            claims: TimelineClaims::none(),
        })
        .expect("the actor takes commands");
    kyubi
        .handle
        .command(Command::FetchTimelines)
        .expect("the actor takes commands");
    let (done, page) = page_reply();
    kyubi
        .handle
        .command(Command::Paginate { room, done })
        .expect("the actor takes commands");
    assert_eq!(
        page.await.expect("the actor answers"),
        PageAnswer::Failed,
        "no timeline is open"
    );

    // A room it is only invited to is not left, it is declined.
    assert_eq!(
        ask(&kyubi, room, MembershipAsk::Leave, true).await,
        Err(MembershipError::NotJoined)
    );
    assert_eq!(
        ask(&kyubi, room, MembershipAsk::Accept, false).await,
        Ok(MembershipChange::Joined { space: false })
    );
    assert_eq!(listed(&mut kyubi, &name, Membership::Joined).await, room);
    assert_eq!(kyubi.open(&name).await, room);
    let body = format!("welcome {}", fixture.run_id);
    peer.sync_once().await.expect("peer-a syncs");
    peer.send_text(&room_id, &body).await.expect("peer-a sends");
    kyubi
        .until("the message in the joined room", |k| {
            k.rows
                .iter()
                .any(|r| matches!(&r.content, RowContent::Message { body: b, .. } if *b == body))
        })
        .await;

    assert!(matches!(
        ask(&kyubi, room, MembershipAsk::Leave, false).await,
        Ok(MembershipChange::Asks {
            members_known: true,
            ..
        })
    ));
    assert_eq!(
        ask_why(&kyubi, room, MembershipAsk::Leave, true, Some("too loud")).await,
        Ok(MembershipChange::Left)
    );
    gone(&mut kyubi, room).await;
    told(&peer, &room_id, &own, "too loud").await;

    let name = format!("declined {}", fixture.run_id);
    let room_id = peer
        .create_room(&name, std::slice::from_ref(&own))
        .await
        .expect("peer-a creates the room");
    let room = listed(&mut kyubi, &name, Membership::Invited).await;
    assert_eq!(
        ask_why(&kyubi, room, MembershipAsk::Decline, false, Some("not now")).await,
        Ok(MembershipChange::Left)
    );
    gone(&mut kyubi, room).await;
    told(&peer, &room_id, &own, "not now").await;
}

/// A room whose creator names a room the account is in as its predecessor:
/// declining it, and leaving it after joining, takes only that room off the
/// list (B220), and the next sync brings that.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_named_predecessor_is_never_left() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "predecessor").await;
    let (peer, own) = peer_and_own(&fixture).await;
    let kept_name = format!("kept {}", fixture.run_id);
    let kept_id = peer
        .create_room(&kept_name, std::slice::from_ref(&own))
        .await
        .expect("peer-a creates the kept room");
    let kept = listed(&mut kyubi, &kept_name, Membership::Invited).await;
    assert_eq!(
        ask(&kyubi, kept, MembershipAsk::Accept, false).await,
        Ok(MembershipChange::Joined { space: false })
    );
    assert_eq!(
        listed(&mut kyubi, &kept_name, Membership::Joined).await,
        kept
    );

    for joins in [false, true] {
        let name = format!("later {joins} {}", fixture.run_id);
        create_successor(&peer, &name, kept_id.clone(), &own).await;
        let room = listed(&mut kyubi, &name, Membership::Invited).await;
        let ends = if joins {
            assert_eq!(
                ask(&kyubi, room, MembershipAsk::Accept, false).await,
                Ok(MembershipChange::Joined { space: false })
            );
            listed(&mut kyubi, &name, Membership::Joined).await;
            MembershipAsk::Leave
        } else {
            MembershipAsk::Decline
        };
        assert_eq!(
            ask(&kyubi, room, ends, true).await,
            Ok(MembershipChange::Left)
        );
        gone(&mut kyubi, room).await;
        // The server's word, not only the client's.
        let members = peer
            .client()
            .get_room(&kept_id)
            .expect("peer-a has the kept room");
        peer.sync_once().await.expect("peer-a syncs");
        let still = members
            .get_member(&own)
            .await
            .expect("peer-a reads the member")
            .expect("kyubi's account is a member");
        assert_eq!(still.membership().as_str(), "join");
        assert!(kyubi.rooms.iter().any(|e| e.room == kept));
    }
}
