// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a preview of a room not joined asks a mock homeserver, request by
//! request, and what it hands the UI (D730, D731). Every identifier is
//! synthetic.

use matrix_sdk::ruma::{room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex, query_param};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;

use super::*;

const ROOM: &str = "!open:hs.test";
const ALIAS: &str = "#open:hs.test";
const HANA: &str = "@hana:hs.test";
const KEN: &str = "@ken:hs.test";

fn summary_of(room: &str, visible: bool) -> Value {
    json!({
        "room_id": room,
        "name": "Harbour",
        "topic": "Boats",
        "num_joined_members": 3,
        "world_readable": visible,
        "guest_can_join": false,
        "join_rule": "public",
    })
}

fn event(id: &str, sender: &str, kind: &str, content: &Value) -> Value {
    json!({
        "event_id": id,
        "sender": sender,
        "type": kind,
        "origin_server_ts": 1_000,
        "room_id": ROOM,
        "content": content,
    })
}

fn text(id: &str, sender: &str, body: &str) -> Value {
    event(
        id,
        sender,
        "m.room.message",
        &json!({ "msgtype": "m.text", "body": body }),
    )
}

fn edit(id: &str, sender: &str, of: &str, body: &str) -> Value {
    event(
        id,
        sender,
        "m.room.message",
        &json!({
            "msgtype": "m.text",
            "body": format!("* {body}"),
            "m.new_content": { "msgtype": "m.text", "body": body },
            "m.relates_to": { "rel_type": "m.replace", "event_id": of },
        }),
    )
}

/// A page of messages, newest first.
fn page_of(chunk: &[Value], end: Option<&str>) -> Value {
    let mut page = json!({
        "chunk": chunk,
        "start": "s",
        "state": [{
            "event_id": "$hana",
            "sender": HANA,
            "state_key": HANA,
            "type": "m.room.member",
            "origin_server_ts": 1,
            "room_id": ROOM,
            "content": { "membership": "join", "displayname": "Hana" },
        }],
    });
    if let Some(end) = end {
        page["end"] = json!(end);
    }
    page
}

struct Rig {
    server: MatrixMockServer,
    keys: Keys,
    previews: RoomPreviews,
    busy: Busy,
    events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The rows and the state as the UI would hold them.
    rows: eyeball_im::Vector<TimelineRow>,
    state: Option<PreviewState>,
}

impl Rig {
    async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        Self::with(server, client)
    }

    fn with(server: MatrixMockServer, client: Client) -> Self {
        let keys = Keys::default();
        let (tx, events) = mpsc::unbounded_channel();
        let busy = Busy::default();
        let previews = RoomPreviews::new(client, keys.clone(), tx, busy.clone());
        Self {
            server,
            keys,
            previews,
            busy,
            events,
            rows: eyeball_im::Vector::new(),
            state: None,
        }
    }

    /// Has the homeserver answer the next `times` requests for a summary.
    async fn summary(&self, answer: ResponseTemplate, times: u64) {
        Mock::given(method("GET"))
            .and(path_regex("/room_summary/|/summary$"))
            .respond_with(answer)
            .up_to_n_times(times)
            .mount(self.server.server())
            .await;
    }

    async fn messages(&self, answer: ResponseTemplate, times: u64) {
        Mock::given(method("GET"))
            .and(path_regex("/messages$"))
            .respond_with(answer)
            .up_to_n_times(times)
            .mount(self.server.server())
            .await;
    }

    async fn open(&mut self, id: &str) -> PreviewOutcome<Found> {
        let target = Target {
            id: OwnedRoomOrAliasId::try_from(id).unwrap(),
            via: vec!["via.test".try_into().unwrap()],
        };
        let (done, answer) = oneshot::channel();
        self.previews.open(1, Ok(target), done);
        answer.await.unwrap()
    }

    /// Waits until the preview waits for nothing, and takes the events in as
    /// the UI does.
    async fn settle(&mut self) -> PreviewState {
        self.previews.show(1);
        tokio::time::timeout(Duration::from_secs(10), async {
            while self.busy.get() != 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        while let Ok(event) = self.events.try_recv() {
            match event {
                AccountEvent::RoomPreview(state) => self.state = Some(state),
                AccountEvent::Focused(FocusEvent::Rows { rows, .. }) => {
                    self.rows = rows.into_iter().collect();
                }
                AccountEvent::Focused(FocusEvent::Timeline { diffs, .. }) => {
                    for diff in diffs {
                        diff.apply(&mut self.rows);
                    }
                }
                _ => {}
            }
        }
        self.state.clone().unwrap()
    }

    fn said(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| match &row.content {
                RowContent::Message { body, .. } => format!("{}: {body}", row.sender_name),
                RowContent::Undecryptable => format!("{}: ?", row.sender_name),
                _ => format!("{}: something else", row.sender_name),
            })
            .collect()
    }

    /// The requests about rooms the homeserver got, in order.
    async fn asked(&self) -> Vec<String> {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|request| request.url.path().contains("/room"))
            .map(|request| format!("{} {}", request.method, request.url.path()))
            .collect()
    }

    async fn asked_for_messages(&self) -> usize {
        let asked = self.asked().await;
        asked.iter().filter(|a| a.ends_with("/messages")).count()
    }
}

fn ok(body: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

fn refused(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "errcode": code, "error": "" }))
}

/// The summary goes out first and names the servers of the link, then one
/// request for at most 20 messages. What is drawn: each message with its
/// sender's last edit, oldest first, and neither what was deleted nor a
/// membership.
#[tokio::test]
async fn an_open_room_shows_its_messages_and_nothing_else_is_asked() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    let mut gone = text("$5", KEN, "");
    gone["content"] = json!({});
    gone["unsigned"] = json!({ "redacted_because": text("$6", KEN, "") });
    rig.messages(
        ok(page_of(
            &[
                event(
                    "$8",
                    KEN,
                    "m.room.encrypted",
                    &json!({
                        "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "", "session_id": "s",
                    }),
                ),
                edit("$7", KEN, "$2", "a stranger's edit"),
                gone,
                edit("$4", HANA, "$2", "at noon"),
                event("$3", KEN, "m.room.member", &json!({ "membership": "join" })),
                text("$2", HANA, "at ten"),
                text("$1", KEN, "when?"),
            ],
            None,
        )),
        1,
    )
    .await;

    let found = rig.open(ALIAS).await.unwrap();
    assert_eq!(found.room, rig.keys.room(room_id!("!open:hs.test")));
    assert!(!found.joined);
    let state = rig.settle().await;
    assert_eq!(state.says, Says::Shown);
    assert!(!state.older);
    let about = state.about.unwrap();
    assert_eq!(about.name.as_deref(), Some("Harbour"));
    assert_eq!(about.members, 3);
    assert_eq!(
        rig.said(),
        ["@ken:hs.test: when?", "Hana: at noon", "@ken:hs.test: ?"]
    );

    let requests = rig.server.server().received_requests().await.unwrap();
    let asked: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path().contains("/room"))
        .collect();
    let [summary, messages] = asked.as_slice() else {
        panic!("{} requests", asked.len());
    };
    assert!(summary.url.query().unwrap().contains("via=via.test"));
    let query: HashMap<_, _> = messages.url.query_pairs().into_owned().collect();
    assert_eq!(query["limit"], "20");
    assert_eq!(query["dir"], "b");
    assert!(query["filter"].contains("lazy_load_members"));
    // Nothing was put, posted or read of a profile.
    assert!(requests.iter().all(|r| r.method.as_str() == "GET"));
    assert!(requests.iter().all(|r| !r.url.path().contains("/profile")));
}

/// Where only members may read, the messages are not asked for.
#[tokio::test]
async fn a_room_for_members_only_is_not_asked_for_messages() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, false)), 1).await;
    rig.open(ROOM).await.unwrap();
    let state = rig.settle().await;
    assert_eq!(state.says, Says::MembersOnly);
    assert!(state.about.is_some());
    assert_eq!(rig.asked_for_messages().await, 0);
}

/// A homeserver that nobody of the room is on gives a summary and refuses
/// the messages.
#[tokio::test]
async fn an_open_room_whose_messages_are_refused_says_so() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    rig.messages(refused(403, "M_FORBIDDEN"), 1).await;
    rig.open(ROOM).await.unwrap();
    assert_eq!(rig.settle().await.says, Says::NotGiven);
    assert_eq!(rig.asked_for_messages().await, 1);
}

/// A room nobody knows opens nothing, and a request that fails is sent once,
/// without the SDK's retries.
#[tokio::test]
async fn no_preview_opens_without_a_summary() {
    let mut rig = Rig::new().await;
    rig.summary(refused(404, "M_NOT_FOUND"), 1).await;
    assert_eq!(rig.open(ROOM).await, Err(PreviewError::NoSuchRoom));
    rig.summary(refused(502, "M_UNKNOWN"), 9).await;
    assert_eq!(rig.open(ROOM).await, Err(PreviewError::Failed));
    assert_eq!(rig.asked().await.len(), 2);
}

/// A room the account is in answers at once, and nothing is asked.
#[tokio::test]
async fn a_room_the_account_is_in_is_not_asked_about() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server
        .sync_joined_room(&client, room_id!("!open:hs.test"))
        .await;
    let mut rig = Rig::with(server, client);
    assert!(rig.open(ROOM).await.unwrap().joined);
    assert_eq!(rig.asked().await, Vec::<String>::new());
}

/// Few messages among other events: the next page is asked for by itself,
/// up to five for one act, and further ones only when the user asks, from
/// where the last one ended. Older rows go before the ones shown.
#[tokio::test]
async fn older_messages_come_only_when_asked_for() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    rig.messages(ok(page_of(&[text("$9", KEN, "newest")], Some("t0"))), 1)
        .await;
    for page in 0..4 {
        let noise = event("$n", KEN, "m.room.topic", &json!({ "topic": "" }));
        let end = format!("t{}", page + 1);
        rig.messages(ok(page_of(&[noise], Some(&end))), 1).await;
    }
    rig.open(ROOM).await.unwrap();
    let state = rig.settle().await;
    assert_eq!((state.says, state.older), (Says::Shown, true));
    assert_eq!(rig.asked_for_messages().await, 5);

    Mock::given(method("GET"))
        .and(path_regex("/messages$"))
        .and(query_param("from", "t4"))
        .respond_with(ok(page_of(&[text("$1", HANA, "oldest")], None)))
        .expect(1)
        .mount(rig.server.server())
        .await;
    rig.previews.ask(1, Act::Older);
    let state = rig.settle().await;
    assert!(!state.older);
    assert_eq!(rig.said(), ["Hana: oldest", "@ken:hs.test: newest"]);
    assert_eq!(rig.asked_for_messages().await, 6);
}

/// Loading again that fails keeps the messages and says what failed.
#[tokio::test]
async fn a_failed_reload_keeps_what_is_shown() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    rig.messages(ok(page_of(&[text("$1", KEN, "here")], None)), 1)
        .await;
    rig.open(ROOM).await.unwrap();
    rig.settle().await;
    rig.summary(refused(500, "M_UNKNOWN"), 1).await;
    rig.previews.ask(1, Act::Reload);
    let state = rig.settle().await;
    assert_eq!(
        (state.says, state.failed),
        (Says::Shown, Some(Request::Summary))
    );
    assert_eq!(rig.said(), ["@ken:hs.test: here"]);
}

/// An alias that names another room by now: the preview stays with the room
/// it read, asks for that one by its ID, and joins that one, over the
/// alias's server too.
#[tokio::test]
async fn a_moved_alias_changes_neither_what_is_read_nor_what_is_joined() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, false)), 1).await;
    rig.open(ALIAS).await.unwrap();
    rig.settle().await;
    // The homeserver names another room, whatever it was asked for.
    rig.summary(ok(summary_of("!other:hs.test", true)), 1).await;
    rig.previews.ask(1, Act::Reload);
    let state = rig.settle().await;
    assert_eq!(
        (state.says, state.failed),
        (Says::SummaryFailed, Some(Request::Summary))
    );
    let asked = rig.asked().await;
    assert!(asked[0].contains("%23open") || asked[0].contains("#open"));
    assert!(asked[1].contains("open") && !asked[1].contains("%23"));
    assert_eq!(rig.asked_for_messages().await, 0);

    Mock::given(method("POST"))
        .and(path_regex("/join/(!|%21)open"))
        .and(query_param("via", "hs.test"))
        .respond_with(ok(json!({ "room_id": ROOM })))
        .expect(1)
        .mount(rig.server.server())
        .await;
    let joined = rig.previews.join(1).unwrap().await;
    assert_eq!(joined, Ok(rig.keys.room(room_id!("!open:hs.test"))));
}

/// A join the homeserver forbids is told from one that failed: the room may
/// take requests to join.
#[tokio::test]
async fn a_forbidden_join_is_no_failed_one() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, false)), 1).await;
    rig.open(ALIAS).await.unwrap();
    rig.settle().await;
    for (status, code, why) in [
        (403, "M_FORBIDDEN", PreviewError::JoinForbidden),
        (404, "M_NOT_FOUND", PreviewError::JoinFailed),
    ] {
        Mock::given(method("POST"))
            .and(path_regex("/join/"))
            .respond_with(refused(status, code))
            .up_to_n_times(1)
            .expect(1)
            .mount(rig.server.server())
            .await;
        assert_eq!(rig.previews.join(1).unwrap().await, Err(why));
    }
}

/// A closed preview has nothing to join and answers nothing, and its room
/// can be opened again by its number.
#[tokio::test]
async fn a_closed_preview_is_silent_and_its_room_is_remembered() {
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, false)), 1).await;
    rig.open(ALIAS).await.unwrap();
    rig.settle().await;
    rig.previews.close(1);
    rig.previews.ask(1, Act::Reload);
    assert_eq!(rig.previews.join(1).err(), Some(PreviewError::Closed));
    assert_eq!(rig.asked().await.len(), 1);
    assert_eq!(rig.previews.target(1).unwrap().id.as_str(), ROOM);
    assert!(matches!(rig.previews.target(2), Err(PreviewError::Closed)));

    // The account's next actor knows the room too, and has nothing open.
    let (client, met) = (rig.previews.client.clone(), Arc::clone(&rig.previews.met));
    let (events, _none) = mpsc::unbounded_channel();
    let next =
        RoomPreviews::new(client, rig.keys.clone(), events, rig.busy.clone()).with_rooms(met);
    assert_eq!(next.target(1).unwrap().id.as_str(), ROOM);
    assert_eq!(next.join(1).err(), Some(PreviewError::Closed));
}

/// The messages of somebody the account ignores are left out.
#[tokio::test]
async fn ignored_people_are_not_shown() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let ignored = json!({
        "type": "m.ignored_user_list",
        "content": { "ignored_users": { KEN: {} } },
    });
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_custom_global_account_data(ignored);
        })
        .await;
    assert!(client.is_user_ignored(user_id!("@ken:hs.test")).await);
    let mut rig = Rig::with(server, client);
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    let page = page_of(&[text("$2", KEN, "no"), text("$1", HANA, "yes")], None);
    rig.messages(ok(page), 1).await;
    rig.open(ROOM).await.unwrap();
    rig.settle().await;
    assert_eq!(rig.said(), ["Hana: yes"]);
}

/// What a reply answers is said by its kind: a poll by its question, a
/// formatted message by its line (D696), and only an encrypted message as
/// one that cannot be read.
#[tokio::test]
async fn a_quote_says_what_kind_of_message_it_answers() {
    let reply = |id: &str, of: &str| {
        event(
            id,
            HANA,
            "m.room.message",
            &json!({
                "msgtype": "m.text", "body": "yes",
                "m.relates_to": { "m.in_reply_to": { "event_id": of } },
            }),
        )
    };
    let poll = json!({
        "m.text": "Tea?",
        "org.matrix.msc3381.poll.start": {
            "question": { "org.matrix.msc1767.text": "Tea?" },
            "answers": [{ "id": "1", "org.matrix.msc1767.text": "Yes" }],
        },
    });
    let sealed = json!({
        "algorithm": "m.megolm.v1.aes-sha2", "ciphertext": "", "session_id": "s",
    });
    let formatted = json!({
        "msgtype": "m.text", "body": "**Green** tea",
        "format": "org.matrix.custom.html",
        "formatted_body": "<b>Green</b> tea",
    });
    let mut rig = Rig::new().await;
    rig.summary(ok(summary_of(ROOM, true)), 1).await;
    let page = page_of(
        &[
            reply("$6", "$5"),
            reply("$4", "$2"),
            reply("$3", "$1"),
            event("$5", KEN, "m.room.message", &formatted),
            event("$2", KEN, "m.room.encrypted", &sealed),
            event("$1", KEN, "org.matrix.msc3381.poll.start", &poll),
        ],
        None,
    );
    rig.messages(ok(page), 1).await;
    rig.open(ROOM).await.unwrap();
    rig.settle().await;
    let quotes: Vec<_> = rig
        .rows
        .iter()
        .filter_map(|row| row.reply.as_ref())
        .map(|quote| (quote.shown, quote.text.clone()))
        .collect();
    assert_eq!(quotes.len(), 3);
    assert_eq!(
        quotes[0],
        (QuoteShown::Own, Some(QuoteText::Said("Tea?".to_owned())))
    );
    assert_eq!(quotes[1], (QuoteShown::Undecryptable, None));
    let Some(QuoteText::Line(runs)) = &quotes[2].1 else {
        panic!("the quote is not the formatted line");
    };
    let runs: Vec<_> = runs.iter().map(|r| (&*r.text, r.style.bold)).collect();
    assert_eq!(runs, [("Green", true), (" tea", false)]);
}
