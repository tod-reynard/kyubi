// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the history of a space's rooms shared ahead with an
//! invitation to the space, and of what is said when messages came later
//! (D1104 to D1106), against matrix-sdk's `MatrixMockServer`: Hana invites
//! Yuki to a space with two restricted, encrypted rooms. Every identifier is
//! synthetic.

use std::sync::atomic::{AtomicU64, Ordering};

use matrix_sdk::ruma::events::room::history_visibility::HistoryVisibility as RoomHistory;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
use matrix_sdk::ruma::room::Restricted;
use matrix_sdk::ruma::{RoomVersionId, device_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::{Value, json};

use super::super::offers::tests::{Meanwhile, Side, capture, hana, slow_claims, yuki};
use super::super::{HistoryCommand, ShareEnd, share_reply};
use super::*;
use crate::account::SendTo;
use crate::account::moderation::{Answer, Batch, Pair, run_told};
use crate::account::reach::Reaches;
use crate::account::steer::stopper;

const WAIT: Duration = Duration::from_secs(60);

/// Long enough for the task to have seen what came before.
const SETTLED: Duration = Duration::from_millis(400);

fn house() -> &'static RoomId {
    room_id!("!house:hs.test")
}

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

fn garden() -> &'static RoomId {
    room_id!("!garden:hs.test")
}

/// The member events the homeserver has, by room and person.
type Members = Arc<Mutex<HashMap<(String, String), Value>>>;

type Silent = Arc<Mutex<HashSet<String>>>;
type Refusals = Arc<Mutex<Vec<ResponseTemplate>>>;

fn barn() -> &'static RoomId {
    room_id!("!barn:hs.test")
}

fn mio() -> &'static UserId {
    matrix_sdk::ruma::user_id!("@mio:hs.test")
}

/// An answer that says no, and that the SDK takes as given.
fn no() -> ResponseTemplate {
    let body = json!({ "errcode": "M_FORBIDDEN", "error": "" });
    ResponseTemplate::new(403).set_body_json(body)
}

/// Hana with a space and its two rooms, and Yuki, whom Hana knows.
struct House {
    server: MatrixMockServer,
    hana: Side,
    _yuki: Side,
    members: Members,
    /// The rooms and spaces whose member events the homeserver does not give.
    silent: Silent,
    /// What the next uploads are answered instead of a place for the file.
    refusals: Refusals,
    /// What the next messages to devices are answered instead of being taken.
    undelivered: Refusals,
    uploads: Arc<Mutex<Vec<Vec<u8>>>>,
    to_device: Arc<Mutex<Vec<Value>>>,
    meanwhile: Meanwhile,
    events: AtomicU64,
}

fn restricted(to: &[&RoomId]) -> RoomJoinRule {
    let spaces = to.iter();
    let allow = spaces.map(|space| AllowRule::room_membership((*space).to_owned()));
    RoomJoinRule::Restricted(Restricted::new(allow.collect()))
}

impl House {
    async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        let versions = server.mock_versions().with_simplified_sliding_sync();
        versions.ok().mount().await;
        let (refusals, undelivered) = (Refusals::default(), Refusals::default());
        server.mock_crypto_endpoints_preset().await;
        let config = server.mock_authenticated_media_config();
        config.ok_default().mount().await;
        refuse(&server, ("POST", "^/_matrix/media/v3/upload"), &refusals).await;
        let messages = "^/_matrix/client/.*/sendToDevice/";
        refuse(&server, ("PUT", messages), &undelivered).await;
        let (uploads, to_device, meanwhile) = capture(&server).await;
        let (members, silent) = (Members::default(), Silent::default());
        tell_members(&server, &members, &silent).await;
        let send_to = SendTo::CrossSignedDevices;
        let hana_side = Side::new(&server, hana(), device_id!("HANADEVICE"), 0, send_to).await;
        let yuki_side = Side::new(&server, yuki(), device_id!("YUKIDEVICE"), 1, send_to).await;
        for side in [&hana_side.client, &yuki_side.client] {
            side.encryption().wait_for_e2ee_initialization_tasks().await;
            server.mock_sync().ok_and_run(side, |_| {}).await;
        }
        let f = EventFactory::new().sender(hana());
        let of = server.mock_get_members().ignore_access_token();
        let alone = f.member(hana()).room(house()).into_raw();
        of.ok(vec![alone]).mount().await;
        server
            .mock_room_send()
            .ignore_access_token()
            .ok(matrix_sdk::ruma::event_id!("$sent"))
            .mount()
            .await;
        take_invitations(&server, &members).await;
        let this = Self {
            server,
            hana: hana_side,
            _yuki: yuki_side,
            members,
            silent,
            refusals,
            undelivered,
            uploads,
            to_device,
            meanwhile,
            events: AtomicU64::new(0),
        };
        for room in [tea(), garden()] {
            let state = JoinedRoomBuilder::new(room)
                .add_state_event(f.create(hana(), RoomVersionId::V11))
                .add_state_event(f.member(hana()))
                .add_state_event(f.room_encryption())
                .add_state_event(f.room_join_rules(restricted(&[house()])))
                .add_state_event(f.room_history_visibility(RoomHistory::Shared));
            this.server.sync_room(&this.hana.client, state).await;
            this.write(room).await;
        }
        this.space(house(), &[tea(), garden()]).await;
        this
    }

    /// Hana is in `space`, which lists `rooms`.
    async fn space(&self, space: &RoomId, rooms: &[&RoomId]) {
        let f = EventFactory::new().sender(hana());
        let mut state = JoinedRoomBuilder::new(space)
            .add_state_event(f.create(hana(), RoomVersionId::V11).with_space_type())
            .add_state_event(f.member(hana()));
        for room in rooms {
            let child = json!({
                "type": "m.space.child",
                "state_key": room,
                "sender": hana(),
                "event_id": self.event_id(),
                "origin_server_ts": 1,
                "content": { "via": ["hs.test"] },
            });
            let child = Raw::new(&child).expect("JSON");
            let child: Raw<AnySyncStateEvent> = child.cast_unchecked();
            state = state.add_state_event(child);
        }
        self.server.sync_room(&self.hana.client, state).await;
    }

    async fn visibility(&self, room: &RoomId, visibility: RoomHistory) {
        let f = EventFactory::new().sender(hana());
        let event = f.room_history_visibility(visibility);
        let state = JoinedRoomBuilder::new(room).add_state_event(event);
        self.server.sync_room(&self.hana.client, state).await;
    }

    /// Hana writes in `room`, with a key of its own.
    async fn write(&self, room: &RoomId) {
        let room = self.hana.client.get_room(room).expect("in the room");
        room.discard_room_key().await.expect("a new key");
        room.send(RoomMessageEventContent::text_plain("the kettle is on"))
            .await
            .expect("the message goes");
    }

    fn room(&self, room: &RoomId) -> RoomKey {
        self.hana.keys.room(room)
    }

    async fn plan(&self) -> AheadPlan {
        self.plan_of(house()).await
    }

    async fn plan_of(&self, space: &RoomId) -> AheadPlan {
        let (done, answer) = plan_reply();
        let command = HistoryCommand::AheadRooms {
            spaces: vec![self.room(space)],
            people: vec![self.hana.keys.user(yuki())],
            done,
        };
        let work = self.hana.history.command(command);
        work.expect("a plan takes a task").await;
        let mut plans = answer.await.expect("a plan is made");
        plans.pop().expect("a plan for the space")
    }

    /// Hana invites Yuki to the space and shares the rooms of `ticked`.
    async fn invite(&self, ticked: &[&RoomId], after_join: AfterJoin) {
        let choice = self.choice(house(), ticked, after_join).await;
        self.invite_with(vec![choice]).await;
    }

    async fn choice(
        &self,
        space: &RoomId,
        ticked: &[&RoomId],
        after_join: AfterJoin,
    ) -> Arc<AheadChoice> {
        let plan = self.plan_of(space).await;
        let ticked: Vec<RoomKey> = ticked.iter().map(|room| self.room(room)).collect();
        let rooms = plan.rooms.iter();
        Arc::new(AheadChoice {
            space: plan.space,
            rooms: rooms.map(|room| (*room, ticked.contains(room))).collect(),
            after_join,
            people: (plan.people.iter())
                .filter_map(|(user, identity)| Some((*user, (*identity)?)))
                .collect(),
        })
    }

    async fn invite_with(&self, ahead: Vec<Arc<AheadChoice>>) {
        let mut spaces: Vec<RoomKey> = ahead.iter().map(|choice| choice.space).collect();
        if spaces.is_empty() {
            spaces.push(self.room(house()));
        }
        let many = spaces.len();
        let spaces = spaces.into_iter();
        let batch = Batch {
            act: kyubi_core::moderation::Act::Invite,
            pairs: spaces
                .map(|room| Pair {
                    room,
                    user: self.hana.keys.user(yuki()),
                    agreed: None,
                    own: None,
                })
                .collect(),
            reason: None,
            pattern: false,
            yes: many > 1,
            unshared: false,
            answers: false,
            ahead,
        };
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let (client, keys) = (&self.hana.client, &self.hana.keys);
        let gate = &self.hana.read_only;
        let notes = self.hana.history.ahead();
        // Nobody here is another account of the user's own.
        let reaches = Reaches::new(crate::storage::AcctId::new_random(), None, keys.clone());
        let of = (client, keys, gate, &reaches);
        run_told(of, &batch, false, stop, &answers, Some(&notes)).await;
        for at in 0..many {
            assert_eq!(heard.recv().await, Some((at, Answer::Done)));
        }
    }

    /// The homeserver has this member event of `person`.
    fn stands(
        &self,
        room: &RoomId,
        person: &UserId,
        membership: &str,
        by: &UserId,
        before: Option<(&str, &UserId)>,
    ) {
        let mut event = json!({
            "type": "m.room.member",
            "state_key": person,
            "sender": by,
            "event_id": self.event_id(),
            "origin_server_ts": 1_700_000_000_000_u64,
            "content": { "membership": membership },
        });
        if let Some((before, by)) = before {
            event["unsigned"] = json!({
                "prev_content": { "membership": before },
                "prev_sender": by,
            });
        }
        let key = (room.to_string(), person.to_string());
        self.members.lock().expect("no panic").insert(key, event);
    }

    fn event_id(&self) -> String {
        let number = self.events.fetch_add(1, Ordering::Relaxed);
        format!("$event{number}")
    }

    /// Hana's next sync tells of the member event that stands in `room`.
    async fn sync_member(&self, room: &RoomId, person: &UserId) {
        let key = (room.to_string(), person.to_string());
        let event = self.members.lock().expect("no panic")[&key].clone();
        let event = Raw::new(&event).expect("JSON");
        let event: Raw<AnySyncTimelineEvent> = event.cast_unchecked();
        let update = JoinedRoomBuilder::new(room).add_timeline_event(event);
        self.server.sync_room(&self.hana.client, update).await;
    }

    /// Hana's next sync leaves out what happened in `room`.
    async fn sync_with_a_gap(&self, room: &RoomId) {
        let update = JoinedRoomBuilder::new(room).set_timeline_limited();
        self.server.sync_room(&self.hana.client, update).await;
    }

    /// The homeserver answers questions about members of `room`, or not.
    fn answers(&self, room: &RoomId, answers: bool) {
        let mut silent = self.silent.lock().expect("no panic");
        if answers {
            silent.remove(room.as_str());
        } else {
            silent.insert(room.to_string());
        }
    }

    /// How often the homeserver was asked for Yuki's membership of `room`.
    async fn asked_of(&self, room: &RoomId) -> usize {
        let requests = self.server.server().received_requests().await;
        let requests = requests.expect("they are kept");
        let of_member = |request: &&Request| {
            let segments = segments(request);
            segments.get(4).map(String::as_str) == Some(room.as_str())
                && segments.get(6).map(String::as_str) == Some("m.room.member")
        };
        requests.iter().filter(of_member).count()
    }

    /// Yuki accepts Hana's invitation to the space.
    async fn yuki_joins_the_space(&self) {
        self.stands(house(), yuki(), "join", yuki(), Some(("invite", hana())));
        self.sync_member(house(), yuki()).await;
    }

    /// Yuki joins `room` by themself.
    async fn yuki_joins(&self, room: &RoomId) {
        self.stands(room, yuki(), "join", yuki(), None);
        self.sync_member(room, yuki()).await;
    }

    async fn hana_hears<T>(&mut self, of: impl Fn(AccountEvent) -> Option<T>) -> T {
        let next = async {
            loop {
                let event = self.hana.events.recv().await.expect("the task runs");
                if let Some(heard) = of(event) {
                    return heard;
                }
            }
        };
        let heard = tokio::time::timeout(WAIT, next).await;
        heard.expect("it is told in time")
    }

    async fn run(&mut self) -> AheadRun {
        self.hana_hears(|event| match event {
            AccountEvent::SharingAhead(run) => Some(run),
            _ => None,
        })
        .await
    }

    /// What the notice of a room says next.
    async fn told(&mut self) -> (RoomKey, Vec<LackingKeys>) {
        self.hana_hears(|event| match event {
            AccountEvent::LackingKeys { room, people } => Some((room, people)),
            _ => None,
        })
        .await
    }

    /// Nothing is said of a room, and nothing begins to go.
    async fn hears_nothing(&mut self) {
        tokio::time::sleep(SETTLED).await;
        while let Ok(event) = self.hana.events.try_recv() {
            assert!(
                !matches!(
                    event,
                    AccountEvent::LackingKeys { .. } | AccountEvent::SharingAhead(_)
                ),
                "not {event:?}"
            );
        }
    }

    /// How many files were uploaded, and how many devices got a key.
    fn went(&self) -> (usize, usize) {
        let uploads = self.uploads.lock().expect("no panic").len();
        let keys = self.to_device.lock().expect("no panic").len();
        (uploads, keys)
    }

    /// Waits until so much went.
    async fn wait_went(&self, went: (usize, usize)) {
        let waits = async {
            while self.went() != went {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let done = tokio::time::timeout(WAIT, waits).await;
        assert!(done.is_ok(), "{:?} went, not {went:?}", self.went());
    }

    fn change_member_meanwhile(&self, membership: &'static str, by: &'static UserId) {
        let members = Arc::clone(&self.members);
        let change = move || {
            let key = (house().to_string(), yuki().to_string());
            let mut members = members.lock().expect("no panic");
            let event = members.get_mut(&key).expect("they were invited");
            event["content"]["membership"] = json!(membership);
            event["sender"] = json!(by);
        };
        *self.meanwhile.lock().expect("no panic") = Some(Box::new(change));
    }
}

/// Answers such requests with what a test set, while there is any.
async fn refuse(server: &MatrixMockServer, (verb, path): (&str, &str), refusals: &Refusals) {
    let next = Arc::clone(refusals);
    let left = Arc::clone(refusals);
    Mock::given(method(verb))
        .and(path_regex(path))
        .and(move |_: &Request| !left.lock().expect("no panic").is_empty())
        .respond_with(move |_: &Request| {
            let next = next.lock().expect("no panic").pop();
            next.unwrap_or_else(|| ResponseTemplate::new(500))
        })
        .with_priority(1)
        .mount(server.server())
        .await;
}

/// Takes invitations, which stand from then on.
async fn take_invitations(server: &MatrixMockServer, members: &Members) {
    let members = Arc::clone(members);
    Mock::given(method("POST"))
        .and(path_regex("^/_matrix/client/v3/rooms/.*/invite$"))
        .respond_with(move |request: &Request| {
            let body: Value = request.body_json().expect("JSON");
            let user = body["user_id"].as_str().expect("a person").to_owned();
            let event = json!({
                "type": "m.room.member",
                "state_key": user,
                "sender": hana(),
                "event_id": "$invited",
                "origin_server_ts": 1,
                "content": { "membership": "invite" },
            });
            let room = segments(request)[4].clone();
            let mut members = members.lock().expect("no panic");
            members.insert((room, user), event);
            ResponseTemplate::new(200).set_body_json(json!({}))
        })
        .mount(server.server())
        .await;
}

/// The parts of a request's path, as they were before they were escaped.
fn segments(request: &Request) -> Vec<String> {
    let parts = request.url.path_segments().expect("a path");
    let plain = |part: &str| {
        let part = part.replace("%21", "!").replace("%3A", ":");
        part.replace("%40", "@")
    };
    parts.map(plain).collect()
}

/// Answers for the member events, whole or their content alone. What was
/// before is not in them: not every homeserver says it here.
async fn tell_members(server: &MatrixMockServer, members: &Members, silent: &Silent) {
    let members = Arc::clone(members);
    let silent = Arc::clone(silent);
    Mock::given(method("GET"))
        .and(path_regex(
            "^/_matrix/client/v3/rooms/.*/state/m.room.member/",
        ))
        .respond_with(move |request: &Request| {
            let whole = request
                .url
                .query()
                .unwrap_or_default()
                .contains("format=event");
            let segments = segments(request);
            let key = (segments[4].clone(), segments[7].clone());
            if silent.lock().expect("no panic").contains(&key.0) {
                return no();
            }
            let members = members.lock().expect("no panic");
            let Some(event) = members.get(&key) else {
                return ResponseTemplate::new(404)
                    .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "no event" }));
            };
            let mut event = event.clone();
            event["unsigned"] = json!({});
            let body = if whole { &event } else { &event["content"] };
            ResponseTemplate::new(200).set_body_json(body)
        })
        .mount(server.server())
        .await;
}

async fn steps(run: &mut AheadRun) -> Vec<(usize, AheadStep)> {
    let mut steps = Vec::new();
    let all = async {
        while let Some(step) = run.steps.recv().await {
            steps.push(step);
        }
    };
    let ended = tokio::time::timeout(WAIT, all).await;
    ended.expect("the run ends");
    steps
}

/// The invitation takes the ticked room along at once. Once Yuki is there,
/// only the room that was not ticked is spoken of; *Not now* settles it.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_to_a_space_takes_the_ticked_rooms_along() {
    let mut house_ = House::new().await;
    let plan = house_.plan().await;
    let mut rooms = plan.rooms.clone();
    rooms.sort_unstable();
    let mut both = vec![house_.room(tea()), house_.room(garden())];
    both.sort_unstable();
    assert_eq!((rooms, plan.left_out), (both, 0));
    assert!(plan.people.iter().all(|(_, identity)| identity.is_some()));
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    assert_eq!((run.space, run.people), (house_.room(house()), 1));
    assert_eq!(run.rooms, [house_.room(tea())]);
    assert_eq!(steps(&mut run).await, [(0, AheadStep::Shared(1))]);
    assert_eq!(house_.went(), (1, 1));
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    house_.yuki_joins(garden()).await;
    let (room, people) = house_.told().await;
    assert_eq!(room, house_.room(garden()));
    assert_eq!(people.len(), 1);
    let one = &people[0];
    assert_eq!(one.user_id, yuki().as_str());
    assert_eq!((one.space, one.sessions), (house_.room(house()), 1));
    assert_eq!(one.last_ms, None, "nothing ever went");
    let not_now = HistoryCommand::KeepMissing {
        room,
        people: vec![one.user],
    };
    assert!(house_.hana.history.command(not_now).is_none());
    assert_eq!(house_.told().await, (room, Vec::new()));
    assert_eq!(house_.went(), (1, 1), "nothing more goes");
}

/// Messages that came between the invitation and the joining are what the
/// notice speaks of, after a restart too; a share by hand settles it.
#[tokio::test(flavor = "multi_thread")]
async fn later_messages_are_asked_about_and_shared_by_hand() {
    let mut house_ = House::new().await;
    house_.invite(&[tea(), garden()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    let went = steps(&mut run).await;
    assert_eq!(went.len(), 2);
    assert!(went.iter().all(|(_, step)| *step == AheadStep::Shared(1)));
    house_.yuki_joins_the_space().await;
    house_.write(tea()).await;
    house_.write(tea()).await;
    house_.yuki_joins(tea()).await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(tea()), 1));
    assert_eq!(people[0].sessions, 2);
    assert!(people[0].last_ms.is_some());
    house_.hana.restart().await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(tea()), 1));
    assert_eq!(people[0].sessions, 2, "the notes were kept");
    assert_eq!(house_.went(), (2, 2));
    let (done, answer) = share_reply();
    let share = house_.hana.history.command(HistoryCommand::Share {
        room,
        user: people[0].user,
        yes: ShareYes::Skipped,
        done,
    });
    share.expect("a share takes a task").await;
    let shared = answer.await.expect("a share is answered");
    assert!(matches!(shared, Ok(ShareEnd::Sent { devices: 1, .. })));
    assert_eq!(house_.told().await, (room, Vec::new()));
}

/// With the choice to do so the rest goes as soon as they join, and only
/// what is missing.
#[tokio::test(flavor = "multi_thread")]
async fn the_rest_goes_when_they_join_where_the_user_chose_that() {
    let mut house_ = House::new().await;
    house_.invite(&[tea()], AfterJoin::WhenTheyJoin).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (1, 1), "they are not in the space");
    house_.yuki_joins_the_space().await;
    house_.wait_went((2, 2)).await;
    house_.hears_nothing().await;
    // Once for a person and a room: a message now takes its key along as
    // every message does, and no file.
    house_.write(tea()).await;
    house_.sync_member(tea(), yuki()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (2, 3));
}

/// With the choice to do so the rest goes along with the user's next
/// message in that room, not before and not with one in another room.
#[tokio::test(flavor = "multi_thread")]
async fn the_rest_goes_with_the_next_message_where_the_user_chose_that() {
    let mut house_ = House::new().await;
    let choice = AfterJoin::WithMyNextMessage;
    house_.invite(&[tea(), garden()], choice).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (2, 2));
    for (room, went) in [(garden(), (2, 2)), (tea(), (3, 3))] {
        let room = house_.hana.client.get_room(room).expect("in the room");
        let queue = room.send_queue();
        let words = RoomMessageEventContent::text_plain("welcome");
        queue.send(words.into()).await.expect("it waits to go");
        if went == (2, 2) {
            tokio::time::sleep(SETTLED).await;
        }
        house_.wait_went(went).await;
    }
    house_.hears_nothing().await;
}

/// *Never* says nothing and sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_said_where_the_user_chose_never() {
    let mut house_ = House::new().await;
    house_.invite(&[tea()], AfterJoin::Never).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (1, 1));
}

/// An invitation that is declined, or replaced by somebody else's, while the
/// file goes up: the file's key goes to nobody.
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_invitation_takes_nothing_along() {
    let mut house_ = House::new().await;
    house_.change_member_meanwhile("leave", yuki());
    house_.invite(&[tea()], AfterJoin::WhenTheyJoin).await;
    let mut run = house_.run().await;
    assert_eq!(steps(&mut run).await, [(0, AheadStep::Later)]);
    assert_eq!(house_.went(), (1, 0));
    house_.sync_member(house(), yuki()).await;
    tokio::time::sleep(SETTLED).await;
    // They come back by themself: that is no invitation of Hana's.
    house_.stands(house(), yuki(), "join", yuki(), Some(("leave", yuki())));
    house_.sync_member(house(), yuki()).await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (1, 0));
}

/// A homeserver that says "too often" is asked again when it allows it; a
/// file it finds too large never goes, and the notice speaks of that room.
#[tokio::test(flavor = "multi_thread")]
async fn a_limit_is_waited_out_and_a_file_too_large_is_given_up() {
    let mut house_ = House::new().await;
    let limited = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 50 });
    let too_large = json!({ "errcode": "M_TOO_LARGE", "error": "" });
    *house_.refusals.lock().expect("no panic") = vec![
        ResponseTemplate::new(413).set_body_json(too_large),
        ResponseTemplate::new(429).set_body_json(limited),
    ];
    house_.invite(&[tea(), garden()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    let went = steps(&mut run).await;
    assert_eq!(went, [(0, AheadStep::Never), (1, AheadStep::Shared(1))]);
    assert_eq!(house_.went(), (1, 1));
    let never = run.rooms[0];
    let id = house_.hana.keys.room_id(never).expect("a known room");
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(&id).await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (never, 1));
}

/// After a stop nothing of the invitation goes by itself, not after a
/// restart and not when they join.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_holds_for_the_whole_invitation() {
    let mut house_ = House::new().await;
    let slow = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 5_000 });
    let slow = ResponseTemplate::new(429).set_body_json(slow);
    *house_.refusals.lock().expect("no panic") = vec![slow];
    let choice = AfterJoin::WhenTheyJoin;
    house_.invite(&[tea(), garden()], choice).await;
    let mut run = house_.run().await;
    let emptied = async {
        while !house_.refusals.lock().expect("no panic").is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let asked = tokio::time::timeout(WAIT, emptied).await;
    asked.expect("the first upload was asked for");
    run.stopper.stop();
    let ended = steps(&mut run).await;
    assert_eq!(ended, [(0, AheadStep::Stopped), (1, AheadStep::Stopped)]);
    tokio::time::sleep(SETTLED).await;
    house_.hana.restart().await;
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(tea()), 1));
    assert_eq!(house_.went(), (0, 0));
}

/// What ends the permission while the homeserver is asked for a key of the
/// person's device, the last request before the message, keeps the key here.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_once_the_permission_ended_in_the_last_moment() {
    let waits = Duration::from_millis(1_500);
    for stopped in [true, false] {
        let mut house_ = House::new().await;
        let asked = slow_claims(&house_.server, &house_.hana.client, waits).await;
        house_.invite(&[tea()], AfterJoin::Ask).await;
        let mut run = house_.run().await;
        let claims = async {
            while asked.load(Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let claims = tokio::time::timeout(WAIT, claims).await;
        claims.expect("a key is asked for");
        if stopped {
            run.stopper.stop();
        } else {
            // The mock's sync would wait for the same lock of the SDK's as the
            // claim, unlike the account's, so the homeserver's word is given.
            house_.stands(house(), yuki(), "leave", yuki(), None);
            let key = (house().to_string(), yuki().to_string());
            let event = house_.members.lock().expect("no panic")[&key].clone();
            let event = Raw::new(&event).expect("JSON");
            house_.hana.history.ahead().tell(AheadNote::Member {
                room: house().to_owned(),
                person: yuki().to_owned(),
                missed: false,
                said: Said::Event(Box::new(event.cast_unchecked())),
            });
        }
        let step = steps(&mut run).await;
        let expected = if stopped {
            AheadStep::Stopped
        } else {
            AheadStep::Later
        };
        assert_eq!(step, [(0, expected)]);
        tokio::time::sleep(waits).await;
        assert_eq!(house_.went(), (1, 0), "stopped: {stopped}");
    }
}

/// Whoever joined while Kyubi was closed, or in a stretch that a sync left
/// out, is seen in the room all the same, and nobody has to open it.
#[tokio::test(flavor = "multi_thread")]
async fn a_joining_that_no_sync_told_of_is_asked_for() {
    for restarted in [true, false] {
        let mut house_ = House::new().await;
        house_.invite(&[tea()], AfterJoin::Ask).await;
        let mut run = house_.run().await;
        let _went = steps(&mut run).await;
        house_.write(tea()).await;
        house_.stands(house(), yuki(), "join", yuki(), Some(("invite", hana())));
        house_.stands(tea(), yuki(), "join", yuki(), None);
        if restarted {
            tokio::time::sleep(SETTLED).await;
            house_.hana.restart().await;
        } else {
            house_.sync_with_a_gap(house()).await;
            house_.sync_with_a_gap(tea()).await;
        }
        let (room, people) = house_.told().await;
        assert_eq!((room, people.len()), (house_.room(tea()), 1));
        assert_eq!(people[0].sessions, 1);
    }
}

/// A question the homeserver does not answer is asked again. Until it does,
/// nobody counts as having joined, and nobody as not banned.
#[tokio::test(flavor = "multi_thread")]
async fn what_had_no_answer_is_asked_again() {
    let mut house_ = House::new().await;
    house_.answers(tea(), false);
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    assert_eq!(steps(&mut run).await, [(0, AheadStep::Later)]);
    assert_eq!(house_.went(), (0, 0));
    house_.answers(tea(), true);
    house_.wait_went((1, 1)).await;
    house_.write(tea()).await;
    house_.answers(house(), false);
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    tokio::time::sleep(SETTLED).await;
    house_.answers(house(), true);
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(tea()), 1));
}

/// Whose invitation somebody accepted is in the sync, also where the
/// homeserver leaves it out of what it answers later.
#[tokio::test(flavor = "multi_thread")]
async fn somebody_elses_invitation_ends_the_note() {
    let mut house_ = House::new().await;
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.stands(house(), yuki(), "join", yuki(), Some(("invite", mio())));
    house_.sync_member(house(), yuki()).await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
}

/// A room of two spaces goes once to somebody who is invited to both, and
/// both invitations know of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_of_two_spaces_goes_once() {
    let mut house_ = House::new().await;
    let f = EventFactory::new().sender(hana());
    let rules = f.room_join_rules(restricted(&[house(), barn()]));
    let both = JoinedRoomBuilder::new(tea()).add_state_event(rules);
    house_.server.sync_room(&house_.hana.client, both).await;
    house_.space(barn(), &[tea()]).await;
    let ask = AfterJoin::Ask;
    let choices = vec![
        house_.choice(house(), &[tea()], ask).await,
        house_.choice(barn(), &[tea()], ask).await,
    ];
    house_.invite_with(choices).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.wait_went((1, 1)).await;
    tokio::time::sleep(SETTLED).await;
    assert_eq!(house_.went(), (1, 1));
    house_.yuki_joins_the_space().await;
    house_.stands(barn(), yuki(), "join", yuki(), Some(("invite", hana())));
    house_.sync_member(barn(), yuki()).await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
}

/// Where only the message with the file's key did not arrive, the file is not
/// uploaded again.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_did_not_arrive_goes_again_without_the_file() {
    let mut house_ = House::new().await;
    *house_.undelivered.lock().expect("no panic") = vec![no(), no()];
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    assert_eq!(steps(&mut run).await, [(0, AheadStep::Later)]);
    house_.wait_went((1, 1)).await;
    assert!(house_.undelivered.lock().expect("no panic").is_empty());
    // It is told to the window again, before it goes.
    let mut again = house_.run().await;
    assert_eq!(steps(&mut again).await, [(0, AheadStep::Later)]);
    let mut last = house_.run().await;
    assert_eq!(steps(&mut last).await, [(0, AheadStep::Shared(1))]);
}

/// What is tried again can be stopped before anything of it went. A window
/// that closes while it is paused has not stopped it.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_tried_again_can_be_stopped_or_goes_on_after_a_pause() {
    for stopped in [true, false] {
        let mut house_ = House::new().await;
        house_.answers(tea(), false);
        house_.invite(&[tea()], AfterJoin::WhenTheyJoin).await;
        let mut run = house_.run().await;
        assert_eq!(steps(&mut run).await, [(0, AheadStep::Later)]);
        let slow = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 1_000 });
        let slow = ResponseTemplate::new(429).set_body_json(slow);
        *house_.refusals.lock().expect("no panic") = vec![slow];
        house_.answers(tea(), true);
        let mut run = house_.run().await;
        assert_eq!(house_.went(), (0, 0), "told before anything goes");
        if stopped {
            run.stopper.stop();
            assert_eq!(steps(&mut run).await, [(0, AheadStep::Stopped)]);
            tokio::time::sleep(SETTLED).await;
            house_.hana.restart().await;
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            assert_eq!(house_.went(), (0, 0));
        } else {
            run.stopper.hold();
            drop(run);
            tokio::time::sleep(SETTLED).await;
            house_.hana.restart().await;
            house_.wait_went((1, 1)).await;
        }
    }
}

/// A pause while the file is uploaded gives the account's turn back. The
/// message with its key takes a turn of its own then, and keeps it until it
/// went (B1720).
#[tokio::test(flavor = "multi_thread")]
async fn after_a_pause_a_message_goes_in_a_turn_of_its_own() {
    let mut house_ = House::new().await;
    let waits = Duration::from_millis(1_500);
    let asked = slow_claims(&house_.server, &house_.hana.client, waits).await;
    let slow = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 500 });
    let slow = ResponseTemplate::new(429).set_body_json(slow);
    *house_.refusals.lock().expect("no panic") = vec![slow];
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let AheadRun {
        stopper, mut steps, ..
    } = house_.run().await;
    let stopper = Arc::new(stopper);
    let pauses = Arc::clone(&stopper);
    *house_.meanwhile.lock().expect("no panic") = Some(Box::new(move || pauses.hold()));
    house_.wait_went((1, 0)).await;

    let (_controls, stop) = self::stopper();
    let mut other = stop.at(&house_.hana.turns);
    let turn = tokio::time::timeout(WAIT, other.turn()).await;
    drop(turn.expect("what is paused holds nobody up"));
    stopper.go_on();
    let claims = async {
        while asked.load(Ordering::Relaxed) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let claims = tokio::time::timeout(WAIT, claims).await;
    claims.expect("a key is asked for");
    let beside = tokio::time::timeout(waits / 3, other.turn()).await;
    assert!(beside.is_err(), "two of the account's requests at once");
    let step = tokio::time::timeout(WAIT, steps.recv()).await;
    assert_eq!(step.expect("in time"), Some((0, AheadStep::Shared(1))));
}

/// An invitation to a room whose history is closed gives nobody anything, so
/// what they lack is spoken of once it is open again.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_to_a_closed_room_shared_nothing() {
    let mut house_ = House::new().await;
    house_.invite(&[], AfterJoin::Ask).await;
    house_.yuki_joins_the_space().await;
    house_.visibility(garden(), RoomHistory::Joined).await;
    for room in [garden(), tea()] {
        house_.hana.history.ahead().tell(AheadNote::RoomInvited {
            room: house_.room(room),
            person: house_.hana.keys.user(yuki()),
        });
    }
    tokio::time::sleep(SETTLED).await;
    house_.visibility(garden(), RoomHistory::Shared).await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    house_.yuki_joins(garden()).await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(garden()), 1));
}

/// The keys in the account's backup are read before anything is said of a
/// room. A failure is tried again, and reading who is in the room does not
/// stand in the way.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_that_did_not_answer_is_read_again() {
    let mut house_ = House::new().await;
    house_.invite(&[tea()], AfterJoin::Ask).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.yuki_joins_the_space().await;
    house_
        .server
        .mock_add_room_keys_version()
        .ok()
        .mount()
        .await;
    let asked = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&asked);
    Mock::given(method("GET"))
        .and(path_regex("^/_matrix/client/v3/room_keys/keys/"))
        .respond_with(
            move |_: &Request| match count.fetch_add(1, Ordering::Relaxed) {
                0 => no(),
                _ => ResponseTemplate::new(200).set_body_json(json!({ "sessions": {} })),
            },
        )
        .mount(house_.server.server())
        .await;
    let backups = house_.hana.client.encryption().backups();
    backups.create().await.expect("a backup");
    house_.sync_with_a_gap(tea()).await;
    house_
        .hana
        .history
        .ahead()
        .tell(AheadNote::Opened(house_.room(tea())));
    house_.yuki_joins(tea()).await;
    let (room, people) = house_.told().await;
    assert_eq!((room, people.len()), (house_.room(tea()), 1));
    assert_eq!(asked.load(Ordering::Relaxed), 2);
}

/// What was refused is judged again once the account's own signing changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_own_signing_is_a_new_judgement() {
    let mut house_ = House::new().await;
    let choice = house_.choice(house(), &[tea()], AfterJoin::Ask).await;
    let held = std::mem::take(&mut *house_.hana.accounts.lock().expect("no panic"));
    house_.invite_with(vec![choice]).await;
    let mut run = house_.run().await;
    assert_eq!(steps(&mut run).await, [(0, AheadStep::Later)]);
    *house_.hana.accounts.lock().expect("no panic") = held;
    tokio::time::sleep(SETTLED).await;
    assert_eq!(house_.went(), (0, 0), "nothing says that it changed");
    let encryption = house_.hana.client.encryption();
    let signed = encryption.reset_cross_signing().await;
    signed.expect("a new identity");
    house_.wait_went((1, 1)).await;
}

/// The user's message in a room asks nothing about people who are not in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_asks_nothing_about_people_elsewhere() {
    let mut house_ = House::new().await;
    house_.invite(&[tea()], AfterJoin::WithMyNextMessage).await;
    let mut run = house_.run().await;
    let _went = steps(&mut run).await;
    house_.write(tea()).await;
    house_.yuki_joins_the_space().await;
    tokio::time::sleep(SETTLED).await;
    let before = house_.asked_of(tea()).await;
    let room = house_.hana.client.get_room(tea()).expect("in the room");
    let words = RoomMessageEventContent::text_plain("welcome");
    let queue = room.send_queue();
    queue.send(words.into()).await.expect("it waits to go");
    tokio::time::sleep(SETTLED).await;
    assert_eq!(house_.asked_of(tea()).await, before);
    assert_eq!(house_.went(), (1, 1));
}

/// An invitation without a choice, or one that did not go out, notes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_without_a_choice_shares_nothing() {
    let mut house_ = House::new().await;
    house_.invite_with(Vec::new()).await;
    house_.yuki_joins_the_space().await;
    house_.yuki_joins(tea()).await;
    house_.hears_nothing().await;
    assert_eq!(house_.went(), (0, 0));
}

/// What a member event of a space says of whose invitation it was.
#[test]
fn a_joining_is_told_from_somebody_elses() {
    let event = |membership: &str, by: &UserId, before: Option<(&str, &UserId)>| {
        let mut event = json!({
            "type": "m.room.member",
            "state_key": yuki(),
            "sender": by,
            "event_id": "$one",
            "origin_server_ts": 1,
            "content": { "membership": membership },
        });
        if let Some((before, by)) = before {
            event["unsigned"] = json!({
                "prev_content": { "membership": before },
                "prev_sender": by,
            });
        }
        let event: OriginalSyncRoomMemberEvent =
            serde_json::from_value(event).expect("a member event");
        let known = standing(&event, Some(hana()), false);
        // Where the event says it, what was heard before makes no odds.
        let other = standing(&event, Some(hana()), true);
        if invited_by_us(&event, Some(hana())).is_some() || membership == "leave" {
            assert_eq!(known, other);
        } else {
            assert_eq!(other.map(|(_, ours)| ours), Some(false));
        }
        known
    };
    let joined = |ours| Some((Membership::Joined, ours));
    assert_eq!(
        event("invite", hana(), None),
        Some((Membership::Invited, true))
    );
    assert_eq!(
        event("invite", mio(), None),
        Some((Membership::Invited, false))
    );
    assert_eq!(
        event("join", yuki(), Some(("invite", hana()))),
        joined(true)
    );
    assert_eq!(
        event("join", yuki(), Some(("invite", mio()))),
        joined(false)
    );
    assert_eq!(
        event("join", yuki(), Some(("leave", yuki()))),
        joined(false)
    );
    // A new name, or a server that tells nothing of before.
    assert_eq!(event("join", yuki(), Some(("join", yuki()))), joined(true));
    assert_eq!(event("join", yuki(), None), joined(true));
    assert_eq!(
        event("leave", yuki(), None),
        Some((Membership::Left, false))
    );
}
