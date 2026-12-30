// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, asking to join a room and answering those who ask, against the
//! throwaway tuwunel ([ui-and-keyboard.md, Asking to join](../../../docs/ui-and-keyboard.md#asking-to-join);
//! D740 to D742): the homeserver's own summary leads to the question, the
//! request shows the room as waiting, and what a peer does about it comes
//! back through the sync as what it is, which the design assumes
//! (verification.md §144). The other way round a peer asks, and kyubi's
//! account sees who and why, and lets them in.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use kyubi_core::knocking::{Outcome, WayIn};
use kyubi_core::moderation::Act;
use kyubi_core::room_list::Membership;
use kyubi_e2e_peer::{Fixture, Peer};
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::knocking::{
    KnockCommand, KnockError, KnockOutcome, Looked, Place, knock_reply, look_reply,
};
use kyubi_matrix::account::membership::{
    ChangeMembership, MembershipAsk, MembershipChange, membership_reply,
};
use kyubi_matrix::account::moderation::{Answer, Batch, ModerationCommand, Pair, stopper};
use kyubi_matrix::account::requests::outcome_name;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::{OwnedUserId, RoomId};
use tokio::sync::mpsc;

use crate::real::{Kyubi, fixture};

async fn peer(fixture: &Fixture, role: &str) -> Peer {
    let user = fixture.user(role).expect("a user of the fixture");
    Peer::login(&fixture.homeserver, &user.localpart, &user.password, None)
        .await
        .expect("the peer logs in")
}

fn own(fixture: &Fixture) -> OwnedUserId {
    fixture.user("kyubi-a").expect("kyubi-a").user_id.clone()
}

/// A room's name that no other test, and no other run on this homeserver,
/// gives.
fn unique(name: &str) -> String {
    format!("{name} {}", AcctId::new_random())
}

fn link(room: &RoomId) -> Place {
    Place::Link(format!("https://matrix.to/#/{room}"))
}

async fn look(kyubi: &Kyubi, place: Place) -> Looked {
    let (done, answer) = look_reply();
    kyubi
        .handle
        .command(Command::Knock(KnockCommand::Look {
            place,
            join_refused: false,
            done,
        }))
        .expect("the actor takes commands");
    answer.await.expect("the actor answers").expect("a room")
}

async fn knock(kyubi: &Kyubi, place: Place, reason: &str) -> KnockOutcome {
    let (done, answer) = knock_reply();
    kyubi
        .handle
        .command(Command::Knock(KnockCommand::Ask {
            place,
            named: None,
            reason: reason.to_owned(),
            confirmed: true,
            done,
        }))
        .expect("the actor takes commands");
    answer.await.expect("the actor answers")
}

/// Waits until the list shows `room` with `membership`, or without it for
/// `None`.
async fn shows(kyubi: &mut Kyubi, room: RoomKey, membership: Option<Membership>) {
    kyubi
        .until("the room's membership in the list", |k| {
            let entry = k.rooms.iter().find(|e| e.room == room);
            entry.map(|e| e.membership) == membership
        })
        .await;
}

/// Waits until the list shows the request, and the sync told of the room:
/// from then on the homeserver tells this connection what becomes of it.
async fn waits(kyubi: &mut Kyubi, room: RoomKey, id: &RoomId) {
    shows(kyubi, room, Some(Membership::Knocked)).await;
    kyubi
        .until("the sync to tell of the request", |k| {
            let known = k.client.get_room(id);
            known.is_some_and(|room| room.create_content().is_some())
        })
        .await;
}

/// The next word on what became of the request to join `room`. The account
/// hears of the other tests' requests too, since it is one user. The
/// homeserver may tell of an answer only when a sync request of 30 s runs
/// out, and where it never does kyubi asks twice within a minute.
async fn answered(kyubi: &mut Kyubi, room: RoomKey, to: &str) -> (Outcome, Option<String>) {
    kyubi
        .until_within(90, to, |k| k.answered.iter().any(|a| a.room == room))
        .await;
    let at = kyubi.answered.iter().position(|a| a.room == room);
    let answered = kyubi.answered.remove(at.expect("it is there"));
    (answered.outcome, answered.reason)
}

/// Asked, turned down with a reason, asked again, let in, and banned after
/// a third request: each comes back as what it is, and the list follows.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_asks_to_join_and_hears_the_answer() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "knocking").await;
    let peer = peer(&fixture, "peer-a").await;
    let own = own(&fixture);
    let name = unique("tea");
    let id = peer.create_knock_room(&name).await.expect("a room");
    let theirs = peer.client().get_room(&id).expect("peer-a is in it");

    let looked = look(&kyubi, link(&id)).await;
    assert!(matches!(looked.way, WayIn::Ask));
    assert_eq!(looked.name.as_deref(), Some(name.as_str()));
    let room = looked.room.expect("its ID is known");
    assert_eq!(knock(&kyubi, link(&id), "We met").await, Ok(room));
    waits(&mut kyubi, room, &id).await;
    assert_eq!(
        knock(&kyubi, link(&id), "We met").await,
        Err(KnockError::AlreadyAsked)
    );

    theirs
        .kick_user(&own, Some("Full today"))
        .await
        .expect("peer-a turns it down");
    let (outcome, reason) = answered(&mut kyubi, room, "the refusal").await;
    assert_eq!(outcome_name(outcome), outcome_name(Outcome::TurnedDown));
    assert_eq!(reason.as_deref(), Some("Full today"));
    shows(&mut kyubi, room, None).await;

    // Asked again from the room's page.
    assert_eq!(knock(&kyubi, Place::Room(room), "").await, Ok(room));
    shows(&mut kyubi, room, Some(Membership::Knocked)).await;
    peer.invite(&id, &own).await.expect("peer-a lets it in");
    assert!(matches!(
        answered(&mut kyubi, room, "the invitation").await.0,
        Outcome::LetIn
    ));
    shows(&mut kyubi, room, Some(Membership::Invited)).await;
    let (done, answer) = membership_reply();
    kyubi
        .handle
        .command(Command::ChangeMembership(ChangeMembership {
            room,
            ask: MembershipAsk::Decline,
            confirmed: false,
            reason: None,
            stop: None,
            done,
        }))
        .expect("the actor takes commands");
    assert_eq!(
        answer.await.expect("the actor answers"),
        Ok(MembershipChange::Left)
    );
    shows(&mut kyubi, room, None).await;

    assert_eq!(knock(&kyubi, link(&id), "").await, Ok(room));
    shows(&mut kyubi, room, Some(Membership::Knocked)).await;
    theirs
        .ban_user(&own, Some("Spam"))
        .await
        .expect("peer-a bans it");
    let (outcome, reason) = answered(&mut kyubi, room, "the ban").await;
    assert_eq!(outcome_name(outcome), outcome_name(Outcome::Banned));
    assert_eq!(reason.as_deref(), Some("Spam"));
    shows(&mut kyubi, room, None).await;
    assert!(matches!(look(&kyubi, link(&id)).await.way, WayIn::Barred));
}

/// A request that is answered before the sync told of it, so that the
/// homeserver may never tell of the answer, does not wait for ever: kyubi
/// asks what became of it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn an_answer_the_sync_does_not_tell_is_asked_for() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "answered-at-once").await;
    let peer = peer(&fixture, "peer-a").await;
    let name = unique("attic");
    let id = peer.create_knock_room(&name).await.expect("a room");
    let room = knock(&kyubi, link(&id), "").await.expect("asked");
    let theirs = peer.client().get_room(&id).expect("peer-a is in it");
    theirs
        .kick_user(&own(&fixture), None)
        .await
        .expect("peer-a turns it down");
    let (outcome, _) = answered(&mut kyubi, room, "the end").await;
    // Who ended it is known only where the sync did tell.
    assert!(matches!(outcome, Outcome::Ended | Outcome::TurnedDown));
    shows(&mut kyubi, room, None).await;
}

/// A request the user takes back goes from the list, and nothing says that
/// it was turned down.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_takes_a_request_back() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "withdrawing").await;
    let peer = peer(&fixture, "peer-a").await;
    let name = unique("garden");
    let id = peer.create_knock_room(&name).await.expect("a room");
    let room = knock(&kyubi, link(&id), "").await.expect("asked");
    shows(&mut kyubi, room, Some(Membership::Knocked)).await;
    let (done, answer) = membership_reply();
    kyubi
        .handle
        .command(Command::ChangeMembership(ChangeMembership {
            room,
            ask: MembershipAsk::Withdraw,
            confirmed: false,
            reason: None,
            stop: None,
            done,
        }))
        .expect("the actor takes commands");
    assert_eq!(
        answer.await.expect("the actor answers"),
        Ok(MembershipChange::Left)
    );
    shows(&mut kyubi, room, None).await;
    assert!(kyubi.answered.iter().all(|a| a.room != room));
    assert!(matches!(look(&kyubi, link(&id)).await.way, WayIn::Ask));
}

/// A peer asks to join a room kyubi's account may answer for: the account
/// is told who and why, lets them in, and the list is empty again. Without
/// the power to answer it is told nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn kyubi_lets_in_who_asks() {
    let fixture = fixture();
    let mut kyubi = Kyubi::login_as(&fixture, "kyubi-a", "answering").await;
    let host = peer(&fixture, "peer-a").await;
    let guest = peer(&fixture, "peer-b").await;
    let own = own(&fixture);
    let name = unique("shed");
    let id = host.create_knock_room(&name).await.expect("a room");
    host.invite(&id, &own).await.expect("peer-a invites");
    kyubi
        .until("the invitation", |k| {
            let named = k.rooms.iter().find(|e| e.name == name);
            named.is_some_and(|e| e.membership == Membership::Invited)
        })
        .await;
    let room = kyubi
        .rooms
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.room)
        .expect("listed");
    let (done, answer) = membership_reply();
    kyubi
        .handle
        .command(Command::ChangeMembership(ChangeMembership {
            room,
            ask: MembershipAsk::Accept,
            confirmed: false,
            reason: None,
            stop: None,
            done,
        }))
        .expect("the actor takes commands");
    assert_eq!(
        answer.await.expect("the actor answers"),
        Ok(MembershipChange::Joined { space: false })
    );
    shows(&mut kyubi, room, Some(Membership::Joined)).await;
    host.set_power(&id, &own, 50).await.expect("power");

    guest.knock(&id, "We met").await.expect("peer-b asks");
    // A list read before the new power arrived is followed by another.
    kyubi
        .until("the request", |k| {
            k.requests
                .last()
                .is_some_and(|r| r.room == room && r.total == 1 && r.people.iter().all(|p| p.bans))
        })
        .await;
    let list = kyubi.requests.pop().expect("a list");
    assert_eq!(list.room, room);
    let [request] = &list.people[..] else {
        panic!("one asks");
    };
    assert_eq!(request.reason.as_deref(), Some("We met"));
    assert!(request.told && request.lets_in && request.turns_down && request.bans);

    let (_stopper, stop) = stopper();
    let (answers, mut answer) = mpsc::unbounded_channel();
    kyubi
        .handle
        .command(Command::Moderation(ModerationCommand::Act {
            batch: Batch {
                act: Act::Invite,
                pairs: vec![Pair {
                    room,
                    user: request.person.user,
                    agreed: None,
                    own: None,
                }],
                reason: None,
                answers: true,
                pattern: false,
                yes: true,
                unshared: false,
                ahead: Vec::new(),
            },
            stop,
            answers,
        }))
        .expect("the actor takes commands");
    assert_eq!(answer.recv().await, Some((0, Answer::Done)));
    kyubi
        .until("the empty list", |k| {
            k.requests
                .last()
                .is_some_and(|r| r.room == room && r.total == 0)
        })
        .await;
    guest.join(&id).await.expect("peer-b is let in");
}
