// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the space browser's hierarchy path
//! (`kyubi_matrix::account::spaces`) against matrix-sdk's
//! `MatrixMockServer`, one server per account: pages are loaded only under
//! the core's permit for the browser's own account (SH-1, and the "Not
//! proved" list of verification.md §28), "browse as" pages through the
//! chosen account alone, every page after the first carries the server's
//! token, and a join uses the child's `via` servers. A child's preview
//! asks the room summary endpoint over the child's `via` servers and
//! nothing else; leaving a space leaves it and the chosen rooms under it
//! that the account joined, and only those.

use std::time::Duration;

use kyubi_core::layout::AcctRef;
use kyubi_core::space::{
    BrowserContext, ChildLink, browse_as, descendant_permit, hierarchy_permit,
};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::spaces::{
    Hierarchies, HierarchyError, HierarchyUpdate, JoinRule, Membership, Paging, SpaceChild,
    SpaceRef, SpaceTarget,
};
use kyubi_matrix::reason::Reason;
use matrix_sdk::Client;
use matrix_sdk::ruma::{RoomId, RoomVersionId, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_ui::spaces::SpaceService;
use serde_json::{Value, json};
use tokio::sync::mpsc;

const SPACE: &str = "!space:a.example";
const ROOM: &str = "!room:b.example";
const SUBSPACE: &str = "!sub:c.example";
const LATER: &str = "!later:d.example";
const DEEP: &str = "!deep:e.example";

/// One summary of a `/hierarchy` response.
fn summary(id: &str, name: &str, extra: &Value) -> Value {
    let mut room = json!({
        "room_id": id,
        "name": name,
        "num_joined_members": 3,
        "world_readable": false,
        "guest_can_join": false,
        "join_rule": "public",
        "children_state": [],
    });
    if let (Some(room), Some(extra)) = (room.as_object_mut(), extra.as_object()) {
        for (k, v) in extra {
            room.insert(k.clone(), v.clone());
        }
    }
    room
}

/// The `m.space.child` event of a child in the space's summary.
fn child_state(id: &str, via: &[&str]) -> Value {
    json!({
        "type": "m.space.child",
        "state_key": id,
        "content": { "via": via },
        "sender": "@admin:a.example",
        "origin_server_ts": 1_700_000_000_000_u64,
    })
}

/// The first page: the space, a room and a subspace, and a token.
fn first_page() -> Value {
    json!({
        "rooms": [
            summary(SPACE, "Space", &json!({
                "room_type": "m.space",
                "children_state": [
                    child_state(ROOM, &["via.example"]),
                    child_state(SUBSPACE, &["c.example"]),
                    child_state(LATER, &["d.example"]),
                ],
            })),
            summary(ROOM, "Room", &json!({ "topic": "A topic" })),
            summary(SUBSPACE, "Sub", &json!({ "room_type": "m.space", "join_rule": "invite" })),
        ],
        "next_batch": "page2",
    })
}

/// The second and last page.
fn second_page() -> Value {
    json!({
        "rooms": [
            summary(SPACE, "Space", &json!({ "room_type": "m.space" })),
            summary(LATER, "Later", &json!({ "join_rule": "knock" })),
        ],
    })
}

/// The subspace's only page: itself and a room under it.
fn subspace_page() -> Value {
    json!({
        "rooms": [
            summary(SUBSPACE, "Sub", &json!({
                "room_type": "m.space",
                "children_state": [child_state(DEEP, &["e.example"])],
            })),
            summary(DEEP, "Deep", &json!({})),
        ],
    })
}

async fn account() -> (MatrixMockServer, Client) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    (server, client)
}

/// How many `/hierarchy` requests a server received, with their queries.
async fn hierarchy_requests(server: &MatrixMockServer) -> Vec<String> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().ends_with("/hierarchy"))
        .map(|r| r.url.query().unwrap_or_default().to_owned())
        .collect()
}

/// Drains the events a browser sent so far into its children, its last
/// paging state and the space's handle.
#[derive(Default)]
struct Seen {
    rooms: eyeball_im::Vector<SpaceChild>,
    paging: Option<Paging>,
    waiting: usize,
    handle: Option<SpaceRef>,
    space_name: Option<String>,
}

impl Seen {
    fn take(&mut self, events: &mut mpsc::UnboundedReceiver<AccountEvent>) {
        while let Ok(event) = events.try_recv() {
            if let AccountEvent::Hierarchy { update, .. } = event {
                match update {
                    HierarchyUpdate::Opened { handle, .. } => self.handle = Some(handle),
                    HierarchyUpdate::Space { name, .. } => self.space_name = Some(name),
                    HierarchyUpdate::Rooms(diffs) => {
                        for diff in diffs {
                            diff.apply(&mut self.rooms);
                        }
                    }
                    HierarchyUpdate::Waiting(waiting) => self.waiting = waiting,
                    HierarchyUpdate::Paging(state) => self.paging = Some(state),
                }
            }
        }
    }

    /// Waits until `done` holds, draining events as they come.
    #[expect(
        clippy::panic,
        reason = "a test helper that fails the test with what it waited for"
    )]
    async fn until(
        &mut self,
        events: &mut mpsc::UnboundedReceiver<AccountEvent>,
        done: impl Fn(&Self) -> bool,
    ) {
        for _ in 0..100 {
            self.take(events);
            if done(self) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the browser's events never reached the expected state");
    }
}

fn names(seen: &Seen) -> Vec<String> {
    seen.rooms.iter().map(|c| c.name.clone()).collect()
}

/// A browser opened on a space key the interner does not hold opens
/// nothing.
#[tokio::test]
async fn opening_an_unknown_key_is_refused() {
    let (_server, client) = account().await;
    let keys = Keys::default();
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let refused = hierarchies
        .open(
            &client,
            &keys,
            &tx,
            1,
            SpaceTarget::Room(kyubi_matrix::account::rows::RoomKey(99)),
            BrowserContext {
                account: AcctRef::new(1),
                space: 7,
            },
        )
        .await;
    assert_eq!(refused, Err(HierarchyError::UnknownSpace));
}

/// SH-1 carried out: the browser of (account 1, space 7) pages through
/// account 1's client under its permit, page by page with the server's
/// token, and converts every child; a permit for another account or space
/// pages nothing, and nothing is ever requested of the other account's
/// server.
#[tokio::test]
async fn pages_only_under_the_browsers_permit() {
    let (server_a, client_a) = account().await;
    let (server_b, _client_b) = account().await;
    server_a
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server_a
        .mock_get_hierarchy()
        .ok_json(second_page())
        .mock_once()
        .mount()
        .await;
    server_b.mock_get_hierarchy().ok().expect(0).mount().await;

    let keys = Keys::default();
    let space_key = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    let two = AcctRef::new(2);
    hierarchies
        .open(
            &client_a,
            &keys,
            &tx,
            5,
            SpaceTarget::Room(space_key),
            BrowserContext {
                account: one,
                space: 7,
            },
        )
        .await
        .expect("opened");
    assert!(
        hierarchy_requests(&server_a).await.is_empty(),
        "opening requests nothing"
    );

    // A permit is the core's answer for the panel's context.
    let panel = Some(BrowserContext {
        account: one,
        space: 7,
    });
    assert!(
        hierarchy_permit(panel, two, 7).is_none(),
        "the core refuses another account (SH-1)"
    );
    let permit = hierarchy_permit(panel, one, 7).expect("the panel's own account");
    hierarchies.page(&tx, 5, permit).await.expect("first page");
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.rooms.len() == 2).await;
    assert_eq!(names(&seen), ["Room", "Sub"]);
    let room = seen.rooms.iter().find(|c| c.name == "Room").expect("room");
    assert_eq!(room.topic.as_deref(), Some("A topic"));
    assert_eq!(room.members, 3);
    assert_eq!(room.join_rule, JoinRule::Public);
    assert!(!room.is_space);
    assert_eq!(room.membership, Membership::None);
    let sub = seen.rooms.iter().find(|c| c.name == "Sub").expect("sub");
    assert!(sub.is_space);
    assert_eq!(sub.join_rule, JoinRule::Invite);

    // A permit for the same account and another space is the browser's
    // only if the browser's space is that space: here it is not.
    let elsewhere = hierarchy_permit(
        Some(BrowserContext {
            account: one,
            space: 8,
        }),
        one,
        8,
    )
    .expect("a permit for another browser");
    assert_eq!(
        hierarchies.page(&tx, 5, elsewhere).await,
        Err(HierarchyError::WrongPermit)
    );

    let permit = hierarchy_permit(panel, one, 7).expect("again");
    hierarchies.page(&tx, 5, permit).await.expect("second page");
    seen.until(&mut rx, |s| {
        s.rooms.len() == 3 && s.paging == Some(Paging::Idle { end: true })
    })
    .await;
    assert_eq!(seen.space_name.as_deref(), Some("Space"));
    let queries = hierarchy_requests(&server_a).await;
    assert_eq!(queries.len(), 2, "one request per page");
    assert!(!queries[0].contains("from="), "the first page has no token");
    assert!(
        queries[1].contains("from=page2"),
        "the second page carries the server's token"
    );

    // Once the end is reached, paging again requests nothing.
    let permit = hierarchy_permit(panel, one, 7).expect("again");
    hierarchies.page(&tx, 5, permit).await.expect("no-op");
    assert_eq!(hierarchy_requests(&server_a).await.len(), 2);
    assert_eq!(hierarchy_requests(&server_b).await, Vec::<String>::new());
}

/// A browser opened again under its number, as the space browser does
/// after a change to its space's children, starts over: its first page is
/// requested again without a token, though the last page had been loaded,
/// and its rows are replaced.
#[tokio::test]
async fn a_browser_opened_again_pages_from_the_start() {
    let (server, client) = account().await;
    for page in [first_page(), second_page(), first_page()] {
        server
            .mock_get_hierarchy()
            .ok_json(page)
            .mock_once()
            .mount()
            .await;
    }
    let keys = Keys::default();
    let space_key = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    let panel = BrowserContext {
        account: one,
        space: 7,
    };
    let open = async |hierarchies: &mut Hierarchies| {
        hierarchies
            .open(&client, &keys, &tx, 5, SpaceTarget::Room(space_key), panel)
            .await
            .expect("opened");
    };
    open(&mut hierarchies).await;
    for _ in 0..2 {
        let permit = hierarchy_permit(Some(panel), one, 7).expect("the panel's own account");
        hierarchies.page(&tx, 5, permit).await.expect("a page");
    }
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| {
        s.rooms.len() == 3 && s.paging == Some(Paging::Idle { end: true })
    })
    .await;

    open(&mut hierarchies).await;
    let permit = hierarchy_permit(Some(panel), one, 7).expect("the panel's own account");
    hierarchies
        .page(&tx, 5, permit)
        .await
        .expect("the first page again");
    seen.until(&mut rx, |s| {
        s.rooms.len() == 2 && s.paging == Some(Paging::Idle { end: false })
    })
    .await;
    let queries = hierarchy_requests(&server).await;
    assert_eq!(queries.len(), 3, "{queries:?}");
    assert!(
        !queries[2].contains("from="),
        "the first page again, without a token: {queries:?}"
    );
}

/// SH-5 and SH-6 carried out for a subspace the browser shows in place: it
/// opens on the panel's account's actor under a number of its own, with
/// the context (account, subspace), and pages only under the core's
/// permit for the chain its parent's page listed. A chain whose link
/// another account's page listed gets no permit, the permit for the
/// panel's own space pages nothing there, and the one page requested is
/// the subspace's.
#[tokio::test]
async fn a_subspace_pages_in_place_only_through_the_panels_listing() {
    let (server, client) = account().await;
    server
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server
        .mock_get_hierarchy()
        .ok_json(subspace_page())
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let space_key = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    let two = AcctRef::new(2);
    let panel = BrowserContext {
        account: one,
        space: 7,
    };
    hierarchies
        .open(&client, &keys, &tx, 5, SpaceTarget::Room(space_key), panel)
        .await
        .expect("opened");
    let permit = hierarchy_permit(Some(panel), one, 7).expect("the panel's own account");
    hierarchies.page(&tx, 5, permit).await.expect("first page");
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.rooms.len() == 2).await;
    let sub = seen
        .rooms
        .iter()
        .find(|c| c.is_space)
        .expect("the subspace")
        .room;

    // The subspace, interned as 9, under a number of its own.
    hierarchies
        .open(
            &client,
            &keys,
            &tx,
            6,
            SpaceTarget::Room(sub),
            BrowserContext {
                account: one,
                space: 9,
            },
        )
        .await
        .expect("opened in place");
    let theirs = [ChildLink {
        parent: 7,
        child: 9,
        listed_by: two,
    }];
    assert!(
        descendant_permit(Some(panel), one, 9, &theirs).is_none(),
        "another account's listing grants no page (SH-6)"
    );
    let own_space = hierarchy_permit(Some(panel), one, 7).expect("the panel's space");
    assert_eq!(
        hierarchies.page(&tx, 6, own_space).await,
        Err(HierarchyError::WrongPermit),
        "the panel's own permit is not the subspace's"
    );
    let ours = [ChildLink {
        parent: 7,
        child: 9,
        listed_by: one,
    }];
    let permit = descendant_permit(Some(panel), one, 9, &ours).expect("the panel's own listing");
    hierarchies
        .page(&tx, 6, permit)
        .await
        .expect("the subspace's page");
    seen.until(&mut rx, |s| s.rooms.iter().any(|c| c.name == "Deep"))
        .await;
    let paths: Vec<String> = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().ends_with("/hierarchy"))
        .map(|r| r.url.path().to_owned())
        .collect();
    assert_eq!(paths.len(), 2, "one page of each space: {paths:?}");
    assert!(paths[0].contains("space"), "{paths:?}");
    assert!(paths[1].contains("sub"), "the subspace's own: {paths:?}");
}

/// SH-3 carried out: after "browse as" account 2, the panel's space opens
/// on account 2's actor from the handle account 1's browser gave, and the
/// next page goes to account 2's server alone.
#[tokio::test]
async fn browse_as_pages_through_the_chosen_account_only() {
    let (server_a, client_a) = account().await;
    let (server_b, client_b) = account().await;
    server_a
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server_b
        .mock_get_hierarchy()
        .ok_json(second_page())
        .mock_once()
        .mount()
        .await;

    let keys_a = Keys::default();
    let keys_b = Keys::default();
    let space_a = keys_a.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx_a, mut rx_a) = mpsc::unbounded_channel();
    let (tx_b, mut rx_b) = mpsc::unbounded_channel();
    let mut on_a = Hierarchies::default();
    let mut on_b = Hierarchies::default();
    let one = AcctRef::new(1);
    let two = AcctRef::new(2);
    let context = BrowserContext {
        account: one,
        space: 7,
    };
    on_a.open(
        &client_a,
        &keys_a,
        &tx_a,
        5,
        SpaceTarget::Room(space_a),
        context,
    )
    .await
    .expect("opened on A");
    let permit = hierarchy_permit(Some(context), one, 7).expect("A's permit");
    on_a.page(&tx_a, 5, permit).await.expect("A's page");
    let mut seen_a = Seen::default();
    seen_a.until(&mut rx_a, |s| s.handle.is_some()).await;
    let handle = seen_a.handle.clone().expect("the space's handle");

    // The core re-targets the panel; the UI closes A's browser and opens
    // the same space on B from the handle.
    let next = browse_as(context, two);
    on_a.close(5);
    on_b.open(&client_b, &keys_b, &tx_b, 5, SpaceTarget::Ref(handle), next)
        .await
        .expect("opened on B");
    assert!(
        hierarchy_permit(Some(next), one, 7).is_none(),
        "A may no longer page for the panel (SH-3)"
    );
    let permit = hierarchy_permit(Some(next), two, 7).expect("B's permit");
    on_b.page(&tx_b, 5, permit).await.expect("B's page");
    let mut seen_b = Seen::default();
    seen_b.until(&mut rx_b, |s| s.rooms.len() == 1).await;
    assert_eq!(names(&seen_b), ["Later"]);
    assert_eq!(hierarchy_requests(&server_a).await.len(), 1);
    assert_eq!(hierarchy_requests(&server_b).await.len(), 1);
}

/// A failed page says so, and paging again retries.
#[tokio::test]
async fn a_failed_page_is_reported() {
    let (server, client) = account().await;
    server
        .mock_get_hierarchy()
        .error500()
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let space = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    hierarchies
        .open(
            &client,
            &keys,
            &tx,
            1,
            SpaceTarget::Room(space),
            BrowserContext {
                account: one,
                space: 3,
            },
        )
        .await
        .expect("opened");
    let permit = hierarchy_permit(
        Some(BrowserContext {
            account: one,
            space: 3,
        }),
        one,
        3,
    )
    .expect("permit");
    assert_eq!(
        hierarchies.page(&tx, 1, permit).await,
        Err(HierarchyError::Failed)
    );
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.paging == Some(Paging::Failed))
        .await;
}

/// A join goes through the browser's account to the child's `via`
/// servers, never to a server taken from the room ID.
#[tokio::test]
async fn join_uses_the_childs_via_servers() {
    let (server, client) = account().await;
    server
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server
        .mock_room_join_by_id_or_alias(room_id!("!room:b.example"))
        .ok(room_id!("!room:b.example"))
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let space = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    hierarchies
        .open(
            &client,
            &keys,
            &tx,
            1,
            SpaceTarget::Room(space),
            BrowserContext {
                account: one,
                space: 3,
            },
        )
        .await
        .expect("opened");
    let permit = hierarchy_permit(
        Some(BrowserContext {
            account: one,
            space: 3,
        }),
        one,
        3,
    )
    .expect("permit");
    hierarchies.page(&tx, 1, permit).await.expect("page");
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.rooms.len() == 2).await;
    let room = seen
        .rooms
        .iter()
        .find(|c| c.name == "Room")
        .expect("room")
        .room;

    // A key the browser does not list is no child to join.
    let stranger = keys.room(<&RoomId>::try_from(LATER).expect("room ID"));
    assert_eq!(
        hierarchies.join(&client, &keys, 1, stranger).await,
        Err(HierarchyError::UnknownChild)
    );

    hierarchies
        .join(&client, &keys, 1, room)
        .await
        .expect("joined");
    let joins: Vec<String> = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().contains("/join/"))
        .map(|r| r.url.query().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(joins.len(), 1);
    assert!(joins[0].contains("via.example"), "the child's via server");
    assert!(
        !joins[0].split('&').any(|p| p.ends_with("=b.example")),
        "no server name taken from the room ID"
    );
    // The child shows as joined once sync reports the join, which the mock
    // server sends none of; the T1a test `spaces::kyubi_pages_a_space_joins_a_child_and_browses_as_another_account`
    // checks it against tuwunel.
}

/// The paths of every request a server received.
async fn paths(server: &MatrixMockServer) -> Vec<(String, String)> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            (
                r.url.path().to_owned(),
                r.url.query().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// Opens browser 1 on `SPACE` through `client` and loads the first page.
async fn opened(
    client: &Client,
    keys: &Keys,
) -> (Hierarchies, Seen, mpsc::UnboundedReceiver<AccountEvent>) {
    let space = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    let one = AcctRef::new(1);
    let context = BrowserContext {
        account: one,
        space: 3,
    };
    hierarchies
        .open(client, keys, &tx, 1, SpaceTarget::Room(space), context)
        .await
        .expect("opened");
    let permit = hierarchy_permit(Some(context), one, 3).expect("permit");
    hierarchies.page(&tx, 1, permit).await.expect("page");
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.rooms.len() == 2).await;
    (hierarchies, seen, rx)
}

/// A preview of a child the account has not joined asks the room summary
/// endpoint of the account's own server, over the child's `via` servers,
/// and nothing else: no directory search, no room state. A key the
/// browser does not list is refused.
#[tokio::test]
async fn a_preview_asks_the_summary_over_the_childs_via_servers() {
    let (server, client) = account().await;
    server
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server
        .mock_room_summary()
        .ok(room_id!("!room:b.example"))
        .mock_once()
        .mount()
        .await;
    let keys = Keys::default();
    let (hierarchies, seen, _rx) = opened(&client, &keys).await;
    let room = seen
        .rooms
        .iter()
        .find(|c| c.name == "Room")
        .expect("room")
        .room;

    let stranger = keys.room(<&RoomId>::try_from(LATER).expect("room ID"));
    assert_eq!(
        hierarchies.preview(&client, &keys, 1, stranger).await,
        Err(HierarchyError::UnknownChild)
    );

    let preview = hierarchies
        .preview(&client, &keys, 1, room)
        .await
        .expect("a summary");
    assert_eq!(preview.members, 1);
    assert_eq!(preview.join_rule, JoinRule::Public);
    assert_eq!(preview.world_readable, Some(true));
    assert_eq!(preview.membership, Membership::None, "not joined");
    assert!(!preview.is_space);
    let all = paths(&server).await;
    for (path, _) in &all {
        assert!(
            !path.contains("publicRooms")
                && !path.contains("/state")
                && !path.contains("joined_members"),
            "no directory search or room state: {path}"
        );
    }
    let asked: Vec<(String, String)> = all
        .into_iter()
        .filter(|(path, _)| path.contains("summary"))
        .collect();
    assert_eq!(asked.len(), 1, "one summary request: {asked:?}");
    assert!(asked[0].0.contains("summary"), "{asked:?}");
    assert!(asked[0].1.contains("via.example"), "the child's via server");
    assert!(
        !asked[0].1.split('&').any(|p| p.ends_with("=b.example")),
        "no server name taken from the room ID"
    );
}

/// A failed summary is reported as such.
#[tokio::test]
async fn a_failed_preview_is_reported() {
    let (server, client) = account().await;
    server
        .mock_get_hierarchy()
        .ok_json(first_page())
        .mock_once()
        .mount()
        .await;
    server.mock_room_summary().error500().mount().await;
    let keys = Keys::default();
    let (hierarchies, seen, _rx) = opened(&client, &keys).await;
    let room = seen
        .rooms
        .iter()
        .find(|c| c.name == "Room")
        .expect("room")
        .room;
    assert_eq!(
        hierarchies.preview(&client, &keys, 1, room).await,
        Err(HierarchyError::Failed)
    );
}

/// An account that has joined `SPACE` and its child `ROOM`, its space
/// service, and browser 1 open on the space.
async fn joined_space() -> (
    MatrixMockServer,
    Client,
    SpaceService,
    Keys,
    Hierarchies,
    mpsc::UnboundedSender<AccountEvent>,
) {
    joined_space_whose_room_names(None).await
}

/// [`joined_space`], whose `ROOM` names `predecessor` as the room it
/// replaced.
async fn joined_space_whose_room_names(
    predecessor: Option<&str>,
) -> (
    MatrixMockServer,
    Client,
    SpaceService,
    Keys,
    Hierarchies,
    mpsc::UnboundedSender<AccountEvent>,
) {
    let (server, client) = account().await;
    let user = client.user_id().expect("logged in").to_owned();
    let factory = EventFactory::new().sender(&user);
    let space_id = <&RoomId>::try_from(SPACE).expect("room ID").to_owned();
    let room_id = <&RoomId>::try_from(ROOM).expect("room ID").to_owned();
    server.mock_room_state_encryption().plain().mount().await;
    let mut create = factory.create(&user, RoomVersionId::V1);
    if let Some(predecessor) = predecessor {
        create = create.predecessor(<&RoomId>::try_from(predecessor).expect("room ID"));
    }
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(&room_id)
                .add_state_event(create)
                .add_state_event(factory.room_name("Room"))
                .add_state_event(factory.space_parent(space_id.clone(), room_id.clone()))
                .add_state_event(factory.member(&user)),
        )
        .await;
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(&space_id)
                .add_state_event(factory.create(&user, RoomVersionId::V1).with_space_type())
                .add_state_event(factory.room_name("Space"))
                .add_state_event(factory.space_child(space_id.clone(), room_id.clone()))
                .add_state_event(factory.member(&user)),
        )
        .await;
    server.mock_room_leave().ok(&*room_id).mount().await;
    let spaces = SpaceService::new(client.clone()).await;
    assert_eq!(spaces.top_level_joined_spaces().await.len(), 1, "the space");
    let keys = Keys::default();
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut hierarchies = Hierarchies::default();
    hierarchies
        .open(
            &client,
            &keys,
            &tx,
            1,
            SpaceTarget::Room(keys.room(&space_id)),
            BrowserContext {
                account: AcctRef::new(1),
                space: 3,
            },
        )
        .await
        .expect("opened");
    (server, client, spaces, keys, hierarchies, tx)
}

/// The paths of the `/leave` requests a server received, in order.
async fn leaves(server: &MatrixMockServer) -> Vec<String> {
    paths(server)
        .await
        .into_iter()
        .filter(|(path, _)| path.ends_with("/leave"))
        .map(|(path, _)| path)
        .collect()
}

/// The leave question lists the space and the joined rooms under it,
/// deepest first and the space last, with the space marked as the target.
/// With no room chosen, leaving leaves the space alone. Without a
/// question, or after it was cancelled, nothing is left; a space the
/// account has not joined has no question.
#[tokio::test]
async fn leaving_with_no_room_chosen_leaves_the_space_alone() {
    let (server, client, spaces, keys, mut hierarchies, tx) = joined_space().await;
    let space = keys.room(<&RoomId>::try_from(SPACE).expect("room ID"));
    let room = keys.room(<&RoomId>::try_from(ROOM).expect("room ID"));
    assert_eq!(
        hierarchies.leave(&client, &keys, 1, &[], None).await,
        Err(HierarchyError::NoLeave),
        "nothing is left without a question"
    );
    let _rooms = hierarchies
        .prepare_leave(&spaces, &keys, 1)
        .await
        .expect("the question");
    hierarchies.cancel_leave(1);
    assert_eq!(
        hierarchies.leave(&client, &keys, 1, &[room], None).await,
        Err(HierarchyError::NoLeave),
        "a cancelled question leaves nothing"
    );
    assert_eq!(leaves(&server).await, Vec::<String>::new());

    let rooms = hierarchies
        .prepare_leave(&spaces, &keys, 1)
        .await
        .expect("the question");
    let listed: Vec<(_, bool)> = rooms.iter().map(|r| (r.room, r.is_target)).collect();
    assert_eq!(listed, [(room, false), (space, true)]);
    assert_eq!(rooms[0].name, "Room");
    hierarchies
        .leave(&client, &keys, 1, &[], None)
        .await
        .expect("left");
    let left = leaves(&server).await;
    assert_eq!(left.len(), 1, "the space alone: {left:?}");
    assert!(left[0].contains("a.example"), "{left:?}");

    // A space the account has not joined has nothing to leave.
    let later = keys.room(<&RoomId>::try_from(LATER).expect("room ID"));
    hierarchies
        .open(
            &client,
            &keys,
            &tx,
            2,
            SpaceTarget::Room(later),
            BrowserContext {
                account: AcctRef::new(1),
                space: 4,
            },
        )
        .await
        .expect("opened");
    assert!(matches!(
        hierarchies.prepare_leave(&spaces, &keys, 2).await,
        Err(HierarchyError::NotJoined)
    ));
}

/// With a room chosen, leaving leaves it first and the space last.
#[tokio::test]
async fn leaving_leaves_the_chosen_rooms_before_the_space() {
    let (server, client, spaces, keys, mut hierarchies, _tx) = joined_space().await;
    let room = keys.room(<&RoomId>::try_from(ROOM).expect("room ID"));
    let _rooms = hierarchies
        .prepare_leave(&spaces, &keys, 1)
        .await
        .expect("the question");
    hierarchies
        .leave(&client, &keys, 1, &[room], Reason::given("moved").as_ref())
        .await
        .expect("left");
    let left = leaves(&server).await;
    assert_eq!(left.len(), 2, "the room and the space: {left:?}");
    assert!(left[0].contains("b.example"), "the room first: {left:?}");
    assert!(left[1].contains("a.example"), "the space last: {left:?}");
    let requests = server.server().received_requests().await;
    let reasons: Vec<Value> = requests
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().ends_with("/leave"))
        .map(|r| serde_json::from_slice(&r.body).unwrap_or_default())
        .collect();
    let why = json!({ "reason": "moved" });
    assert_eq!(reasons, [why.clone(), why], "each says why");
}

/// A room under the space whose creator named another room the account is
/// in as its predecessor takes that one with it in the SDK's own leave.
/// Kyubi leaves what the question listed and nothing else (D281, B220).
#[tokio::test]
async fn leaving_a_space_follows_no_predecessor() {
    let (server, client, spaces, keys, mut hierarchies, _tx) =
        joined_space_whose_room_names(Some(DEEP)).await;
    let user = client.user_id().expect("logged in").to_owned();
    let factory = EventFactory::new().sender(&user);
    let named = <&RoomId>::try_from(DEEP).expect("room ID");
    server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(named)
                .add_state_event(factory.create(&user, RoomVersionId::V1))
                .add_state_event(factory.member(&user)),
        )
        .await;
    let room = keys.room(<&RoomId>::try_from(ROOM).expect("room ID"));
    let listed = hierarchies
        .prepare_leave(&spaces, &keys, 1)
        .await
        .expect("the question");
    assert_eq!(listed.len(), 2, "the space and its room");
    hierarchies
        .leave(&client, &keys, 1, &[room], None)
        .await
        .expect("left");
    let left = leaves(&server).await;
    assert_eq!(left.len(), 2, "the room and the space alone: {left:?}");
    assert!(!left.iter().any(|path| path.contains("e.example")));
}
