// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Forwarding an encrypted file as it is (D1372, component 231), through a
//! started actor of an account in three rooms: what the setting, the two
//! rooms and the file have to be for it, what the new message says, and that
//! nothing is fetched or uploaded for it.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use kyubi_core::attachment::NameMode;
use kyubi_core::same_file::{SameFileFacts, same_file_for_all, same_file_permit};
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options, SendError};
use kyubi_matrix::account::attachments::{self, AttachmentSend, ReviewedFile};
use kyubi_matrix::account::broadcast::{BroadcastCommand, BroadcastError, BroadcastSend, KEEP_OUT};
use kyubi_matrix::account::downloads::{FileKey, NotFetched, SentFile};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::same_file::{
    FORWARD_WITHOUT_COPYING, Said, SameFile, SameFileAsk, SameReview,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::events::room::message::FileInfo;
use matrix_sdk::ruma::{RoomId, room_id};
use matrix_sdk::send_queue::{LocalEchoContent, RoomSendQueueUpdate};
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, SENDER, STEP, Syncs, create, encryption};

/// The room the files are in, another encrypted one, and one that is not.
const FROM: &str = "!from:hs.test";
const INTO: &str = "!into:hs.test";
const CLEAR: &str = "!clear:hs.test";

/// The name of the encrypted picture.
const PICTURE: &str = "IMG_2031.jpg";

/// What the account's settings say, by room.
#[derive(Default)]
struct Says {
    /// The rooms in which the setting is on.
    on: BTreeSet<&'static str>,
    /// The room that refuses a file which was not found clean.
    refuses: Option<&'static str>,
    /// The setting that gets no answer.
    unread: Option<&'static str>,
}

fn settings(says: &Arc<Mutex<Says>>) -> RoomSettingsLookups {
    let known: HashMap<&str, Value> = HashMap::from([
        ("writing.composer.confirm_send", json!("never")),
        (READ_ONLY, json!(false)),
        (KEEP_OUT, json!(false)),
        (attachments::STRIP, json!(true)),
        (attachments::ORIGINAL_QUALITY, json!(false)),
        (attachments::FILENAME_MODE, json!("neutral")),
        (attachments::REVIEW, json!("always")),
        (attachments::MAX_DIMENSION, json!(2048)),
        (attachments::JPEG_QUALITY, json!(85)),
    ]);
    let says = Arc::clone(says);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let says = says.lock().expect("the settings");
            let room = lookup.room_id.as_ref().map(|room| room.as_str());
            let answer = |key: &String| match key.as_str() {
                key if says.unread == Some(key) => None,
                FORWARD_WITHOUT_COPYING => {
                    Some(json!(room.is_some_and(|room| says.on.contains(room))))
                }
                attachments::UNSTRIPPABLE => Some(json!(if room == says.refuses {
                    "refuse"
                } else {
                    "ask"
                })),
                key => known.get(key).cloned(),
            };
            let _answered = lookup.reply.send(lookup.keys.iter().map(answer).collect());
        }
    });
    route
}

/// The encrypted file of an event, as its sender uploaded it.
fn sealed(address: &str) -> Value {
    json!({
        "url": address,
        "v": "v2",
        "key": {
            "kty": "oct",
            "alg": "A256CTR",
            "ext": true,
            "k": "qcHVMSgYg-71CauWBezXI5qkaRb0LuIy-Wx5kIaHMIA",
            "key_ops": ["decrypt", "encrypt"],
        },
        "iv": "X85+XgHN+HEAAAAAAAAAAA",
        "hashes": { "sha256": "5qG4fFnbbVdlAB1Q72JDKwCagV6Dbkx9uds4rSak37c" },
    })
}

/// A message of Carol's with this content.
fn said(id: &str, content: &Value) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "sender": SENDER,
        "origin_server_ts": 1_000,
        "content": content,
    })
}

/// A picture with a caption and everything else an event can say of one.
fn picture() -> Value {
    json!({
        "msgtype": "m.image",
        "body": "the <b>pier</b> for @alice:hs.test",
        "format": "org.matrix.custom.html",
        "formatted_body": "the <b>pier</b>",
        "filename": "IMG_2031.jpg",
        "file": sealed("mxc://hs.test/pier"),
        "m.mentions": { "user_ids": ["@alice:hs.test"] },
        "m.relates_to": { "m.in_reply_to": { "event_id": "$earlier:hs.test" } },
        "info": {
            "mimetype": "image/jpeg; from=carol",
            "size": 5_000_000,
            "w": 4000,
            "h": 3000,
            "xyz.amorgan.blurhash": "LKO2?U%2Tw=w]~RBVZRi};RPxuwH",
            "thumbnail_file": sealed("mxc://hs.test/small"),
            "thumbnail_info": { "mimetype": "x-carol/small", "size": 900, "w": 80, "h": 60 },
        },
        "org.example.extra": "left behind",
    })
}

/// A message with the file `name` of the kind `kind`, sealed as `file` says,
/// with what `info` says of it.
fn holds(kind: &str, name: &str, file: &Value, info: &Value) -> Value {
    json!({ "msgtype": kind, "body": name, "file": file, "info": info })
}

/// [`sealed`] with `value` at `key`.
fn sealed_with(address: &str, key: &str, value: Value) -> Value {
    let mut file = sealed(address);
    file[key] = value;
    file
}

/// Files that name no place on a server, or that nobody could open or check.
fn not_as_they_are() -> Vec<(&'static str, Value)> {
    vec![
        ("address", sealed("https://hs.test/x?room=from")),
        ("unsent", sealed("mxc://send-queue.localhost/x")),
        ("place", sealed("mxc://preview.invalid/x")),
        ("version", sealed_with("mxc://hs.test/v", "v", json!("x"))),
        (
            "unchecked",
            sealed_with("mxc://hs.test/h", "hashes", json!({})),
        ),
    ]
}

/// A video, a sound and a file, each with words of its sender's wherever an
/// event has room for them: beside the hash, and in a thumbnail that is not
/// encrypted.
fn with_words() -> [(&'static str, Value); 3] {
    let sha256 = sealed("")["hashes"]["sha256"].clone();
    let hashes = json!({ "sha256": sha256, "from-carol": "Y2Fyb2w" });
    let file = |name: &str| {
        let mut file = sealed_with(&format!("mxc://hs.test/{name}"), "hashes", hashes.clone());
        file["org.example.room"] = json!("from");
        file
    };
    let small = json!({
        "size": 70,
        "w": 64,
        "h": 48,
        "duration": 9_000,
        "thumbnail_url": "mxc://hs.test/seen",
        "thumbnail_info": { "size": 900 },
        "org.example.extra": "left behind",
    });
    [
        ("film", holds("m.video", "film", &file("film"), &small)),
        ("song", holds("m.audio", "song", &file("song"), &small)),
        ("note", holds("m.file", "note", &file("note"), &small)),
    ]
}

/// An account in the three rooms, with the source room open.
struct Three {
    account: Account,
    says: Arc<Mutex<Says>>,
    from: RoomKey,
    into: RoomKey,
    clear: RoomKey,
}

impl Three {
    async fn new(name: &str) -> Self {
        let room = |name: &str, encrypted: bool, timeline: Value| {
            let named = json!({
                "type": "m.room.name",
                "state_key": "",
                "event_id": format!("$name-{name}:hs.test"),
                "sender": SENDER,
                "origin_server_ts": 1,
                "content": { "name": name },
            });
            let mut state = vec![create(), named];
            state.extend(encrypted.then(encryption));
            json!({
                "name": name,
                "initial": true,
                "required_state": state,
                "timeline": timeline,
            })
        };
        let mut files = vec![
            said("$picture:hs.test", &picture()),
            said(
                "$open:hs.test",
                &json!({
                    "msgtype": "m.file",
                    "body": "open.txt",
                    "url": "mxc://hs.test/open",
                    "info": { "mimetype": "text/plain", "size": 3 },
                }),
            ),
        ];
        for (name, content) in with_words() {
            files.push(said(&format!("${name}:hs.test"), &content));
        }
        for (name, file) in not_as_they_are() {
            let content = holds("m.file", name, &file, &json!({}));
            files.push(said(&format!("${name}:hs.test"), &content));
        }
        let shown = files.len();
        let first = json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 3 } },
            "rooms": {
                FROM: room("from", true, files.into()),
                INTO: room("into", true, json!([])),
                CLEAR: room("clear", false, json!([])),
            },
        });
        let syncs = Syncs {
            first: Mutex::new(Some(first)),
        };
        let says = Arc::default();
        let options = Options {
            room_settings: Some(settings(&says)),
            ..Options::default()
        };
        let mut account = Account::start_over(name, syncs, options, async |_| {}).await;
        let server = &account.server;
        for (path, body) in [
            ("/keys/upload$", json!({ "one_time_key_counts": {} })),
            ("/keys/query$", json!({ "device_keys": {} })),
            ("/members$", json!({ "chunk": [] })),
        ] {
            Mock::given(path_regex(path))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .mount(server.server())
                .await;
        }
        let named = |account: &Account, name: &str| {
            let mut listed = account.listed.iter();
            listed
                .find(|entry| entry.name == name)
                .map(|entry| entry.room)
        };
        let all = |account: &Account| {
            let rooms = ["from", "into", "clear"].map(|name| named(account, name));
            matches!(rooms, [Some(_), Some(_), Some(_)])
        };
        // A room is listed a moment before its name is known.
        account.until(all).await;
        let key = |name: &str| named(&account, name).expect("it is listed");
        let (from, into, clear) = (key("from"), key("into"), key("clear"));
        account.room = from;
        account.open(TimelineClaims::none()).await;
        account
            .until(|account| files_of(account).len() == shown)
            .await;
        Self {
            account,
            says,
            from,
            into,
            clear,
        }
    }

    /// The file of this name.
    fn file(&self, name: &str) -> FileKey {
        let files = files_of(&self.account);
        let file = files.into_iter().find(|(_, of)| of == name);
        file.expect("its row").0
    }

    fn turn_on(&self, rooms: &[&'static str]) {
        self.says.lock().expect("the settings").on = rooms.iter().copied().collect();
    }

    fn acct(&self) -> AcctId {
        self.account.handle.acct()
    }

    /// Whether the encrypted picture may go to `to` as it is.
    async fn ask(&mut self, to: Vec<(AcctId, RoomKey)>) -> Option<SameReview> {
        self.ask_for(self.file(PICTURE), to).await
    }

    async fn ask_for(&mut self, file: FileKey, to: Vec<(AcctId, RoomKey)>) -> Option<SameReview> {
        let (done, answer) = oneshot::channel();
        self.account.command(Command::SameFile(SameFileAsk {
            file,
            from: self.from,
            to,
            done,
        }));
        self.account.answer(answer).await
    }

    /// Sends what `review` shows in room `room`, as its dialog does.
    async fn send(
        &mut self,
        review: &SameReview,
        room: RoomKey,
        caption: Option<&str>,
        name: NameMode,
    ) -> Result<(), SendError> {
        let acct = self.acct();
        let (done, sent) = oneshot::channel();
        self.account.command(Command::SendAttachment {
            send_as: SendAs::new(acct),
            room,
            target: Target { acct, room },
            thread: None,
            answers: None,
            send: AttachmentSend {
                item: review.file.item(),
                caption: caption.map(str::to_owned),
                name,
                confirmed: Vec::new(),
            },
            notify: false,
            confirmed: false,
            done,
        });
        self.account.answer(sent).await
    }

    /// The same as one of several rooms.
    async fn broadcast(
        &mut self,
        review: &SameReview,
        room: RoomKey,
    ) -> Result<(), BroadcastError> {
        let (done, sent) = oneshot::channel();
        let send = BroadcastSend {
            send_as: SendAs::new(self.acct()),
            room,
            thread: None,
            body: String::new().into(),
            file: Some(ReviewedFile {
                item: review.file.clone().into(),
                name: NameMode::Neutral,
                confirmed: Vec::new(),
            }),
            again: false,
            done,
        };
        self.account
            .command(Command::Broadcast(BroadcastCommand::Send(send)));
        self.account.answer(sent).await
    }

    /// Nothing went to or came from the media repository.
    async fn no_media(&self) {
        assert_eq!(self.account.asked("/media/").await, 0);
    }
}

/// The files the open room's rows show, with their names.
fn files_of(account: &Account) -> Vec<(FileKey, String)> {
    let files = account.rows.iter().filter_map(|row| {
        let file = row.source.as_ref()?.file.as_ref()?;
        Some((file.file, file.name.to_string()))
    });
    files.collect()
}

/// The content of the next message that `room`'s send queue takes while
/// `send` goes on, before it is encrypted.
async fn queued<T>(
    client: &matrix_sdk::Client,
    room: &RoomId,
    send: impl Future<Output = T>,
) -> (Value, T) {
    let room = client.get_room(room).expect("joined");
    let queue = room.send_queue();
    let (_, mut updates) = queue.subscribe().await.expect("the queue");
    let answer = send.await;
    let content = tokio::time::timeout(STEP, async {
        loop {
            if let RoomSendQueueUpdate::NewLocalEvent(echo) = updates.recv().await.expect("runs")
                && let LocalEchoContent::Event {
                    serialized_event, ..
                } = echo.content
            {
                return serde_json::from_str(serialized_event.raw().0.json().get()).expect("JSON");
            }
        }
    });
    (content.await.expect("a message is queued"), answer)
}

/// It is off unless both rooms have it on (SF-1), and everything else that
/// speaks against the same file does so alone: a room that is not encrypted,
/// another account, a file that is not encrypted, and a room that refuses
/// what was not found clean. One such room among several decides for all
/// (SF-3). Nobody is asked for the file.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_file_needs_both_rooms_and_the_same_account() {
    let mut three = Three::new("same-file-asks").await;
    let acct = three.acct();
    let (into, clear) = ((acct, three.into), (acct, three.clear));
    for (on, may) in [
        (&[][..], false),
        (&[FROM][..], false),
        (&[INTO][..], false),
        (&[FROM, INTO][..], true),
    ] {
        three.turn_on(on);
        assert_eq!(three.ask(vec![into]).await.is_some(), may, "{on:?}");
    }

    three.turn_on(&[FROM, INTO, CLEAR]);
    assert!(three.ask(vec![clear]).await.is_none(), "not encrypted");
    let other = (AcctId::new_random(), three.into);
    assert!(three.ask(vec![other]).await.is_none(), "another account");
    let open = three.file("open.txt");
    assert!(three.ask_for(open, vec![into]).await.is_none(), "no key");
    assert!(three.ask(Vec::new()).await.is_none(), "nowhere");

    let itself = (acct, three.from);
    assert!(three.ask(vec![into, itself]).await.is_some());
    for odd in [clear, other] {
        assert!(three.ask(vec![into, odd]).await.is_none());
        assert!(three.ask(vec![into, itself, odd]).await.is_none());
    }

    for (name, _) in not_as_they_are() {
        let odd = three.file(name);
        assert!(three.ask_for(odd, vec![into]).await.is_none(), "{name}");
    }

    three.says.lock().expect("the settings").refuses = Some(INTO);
    assert!(three.ask(vec![into]).await.is_none(), "must be clean");
    assert!(three.ask(vec![itself]).await.is_some(), "only that room");
    three.says.lock().expect("the settings").refuses = None;
    for unread in [FORWARD_WITHOUT_COPYING, attachments::UNSTRIPPABLE] {
        three.says.lock().expect("the settings").unread = Some(unread);
        assert!(three.ask(vec![into]).await.is_none(), "{unread}");
    }
    three.no_media().await;
    three.account.stop().await;
}

/// The message names the address and the key that the received one names,
/// under the caption and the name the review showed, and nothing else of it
/// but what a receiver needs: not its sender's words, whom it mentioned, what
/// it answered or any field Kyubi does not write itself.
#[tokio::test(flavor = "multi_thread")]
async fn the_message_names_the_same_file_and_little_else() {
    let mut three = Three::new("same-file-sends").await;
    three.turn_on(&[FROM, INTO]);
    let into = three.into;
    let to = vec![(three.acct(), into)];
    let review = three.ask(to.clone()).await.expect("it may");
    assert_eq!(
        review.sent_name(NameMode::Neutral).as_deref(),
        Some("image.jpg")
    );
    assert_eq!(review.sent_name(NameMode::Hash), None, "it was not read");
    assert_eq!(review.file.mime_type(), Some("image/jpeg"));
    assert_eq!(review.file.sides(), Some((4000, 3000)));

    // The timeline of the room it goes to is open, as its panel has it.
    three.account.command(Command::OpenTimeline {
        room: into,
        claims: TimelineClaims::none(),
    });
    let client = three.account.client.clone();
    let room = room_id!("!into:hs.test");
    let send = three.send(&review, into, Some("look"), NameMode::Neutral);
    let (content, answer) = queued(&client, room, send).await;
    answer.expect("it is queued");
    let info = json!({
        "mimetype": "image/jpeg",
        "size": 5_000_000,
        "w": 4000,
        "h": 3000,
        "thumbnail_file": sealed("mxc://hs.test/small"),
        "thumbnail_info": {
            "mimetype": "application/octet-stream", "size": 900, "w": 80, "h": 60,
        },
    });
    let expected = json!({
        "msgtype": "m.image",
        "body": "look",
        "filename": "image.jpg",
        "file": sealed("mxc://hs.test/pier"),
        "info": info,
        "m.mentions": {},
    });
    assert_eq!(content, expected);

    // It was given up when it was queued.
    let again = three.send(&review, into, None, NameMode::Neutral).await;
    assert!(
        matches!(again, Err(SendError::NoSuchAttachment)),
        "{again:?}"
    );

    // Its own name only where the user keeps it, and no caption: the name.
    let review = three.ask(to).await.expect("it may");
    let send = three.send(&review, into, None, NameMode::Original);
    let (content, answer) = queued(&client, room, send).await;
    answer.expect("it is queued");
    assert_eq!(content["body"], "IMG_2031.jpg");
    assert_eq!(content.get("filename"), None);
    three.no_media().await;
    three.account.stop().await;
}

/// Of a video, a sound and a file too the message repeats what a receiver
/// needs and nothing its sender put beside that: no other hash, which can hold
/// any words, and no thumbnail that everybody could fetch.
#[tokio::test(flavor = "multi_thread")]
async fn no_words_of_the_sender_go_along() {
    let mut three = Three::new("same-file-words").await;
    three.turn_on(&[FROM, INTO]);
    let into = three.into;
    let to = vec![(three.acct(), into)];
    let client = three.account.client.clone();
    for (name, kind, info) in [
        (
            "film",
            "m.video",
            json!({ "size": 70, "w": 64, "h": 48, "duration": 9_000 }),
        ),
        ("song", "m.audio", json!({ "size": 70, "duration": 9_000 })),
        ("note", "m.file", json!({ "size": 70 })),
    ] {
        let review = three.ask_for(three.file(name), to.clone()).await;
        let review = review.expect("it may");
        let send = three.broadcast(&review, into);
        let (content, _) = queued(&client, room_id!("!into:hs.test"), send).await;
        let expected = json!({
            "msgtype": kind,
            "body": review.sent_name(NameMode::Neutral),
            "file": sealed(&format!("mxc://hs.test/{name}")),
            "info": info,
            "m.mentions": {},
        });
        assert_eq!(content, expected, "{name}");
    }
    three.account.stop().await;
}

/// A file that another account received is not sent by this one, whatever the
/// settings say: the two would be tied to each other.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_another_account_is_refused() {
    let mut three = Three::new("same-file-other").await;
    three.turn_on(&[FROM, INTO]);
    let (from, into) = (three.from, three.into);
    let to = vec![(three.acct(), into)];
    let mut review = three.ask(to).await.expect("it may");
    let file = Arc::new(SentFile {
        source: serde_json::from_value(json!({ "file": sealed("mxc://hs.test/pier") }))
            .expect("an encrypted file"),
        name: PICTURE.to_owned(),
        bytes: None,
        pending: false,
        own: false,
        picture: false,
        said: Some(Said::File(FileInfo::new())),
    });
    for (acct, right) in [(AcctId::new_random(), false), (three.acct(), true)] {
        review.file = SameFile::new(acct, from, Arc::clone(&file)).expect("a file");
        let sent = three.broadcast(&review, into).await;
        let refused = matches!(
            sent,
            Err(BroadcastError::Refused(SendError::NotTheSameFile))
        );
        assert_eq!(refused, !right, "{sent:?}");
    }
    three.account.stop().await;
}

/// A file whose bytes turned out not to be those that were sent is not handed
/// on as it is either: not from a review that is open, and no review opens.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_found_altered_goes_nowhere() {
    let mut three = Three::new("same-file-altered").await;
    three.turn_on(&[FROM, INTO]);
    Mock::given(path_regex("/media/download/hs.test/pier$"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"something else"))
        .mount(three.account.server.server())
        .await;
    let (from, into) = (three.from, three.into);
    let to = vec![(three.acct(), into)];
    let review = three.ask(to.clone()).await.expect("nobody looked yet");
    let (done, fetched) = oneshot::channel();
    three.account.command(Command::FetchFile {
        file: three.file(PICTURE),
        room: from,
        done,
    });
    let fetched = three.account.answer(fetched).await;
    assert!(
        matches!(fetched, Err(NotFetched::Altered)),
        "{:?}",
        fetched.err()
    );
    let sent = three.broadcast(&review, into).await;
    assert!(
        matches!(
            sent,
            Err(BroadcastError::Refused(SendError::NotTheSameFile))
        ),
        "{sent:?}"
    );
    assert!(three.ask(to).await.is_none(), "a copy is tried instead");
    three.account.stop().await;
}

/// What held when the review opened is asked again when it is sent (SF-2):
/// with the setting off by then nothing is sent, and the review keeps its
/// file. Nor does it go to another room than the review's.
#[tokio::test(flavor = "multi_thread")]
async fn the_rooms_are_asked_again_before_it_is_sent() {
    let mut three = Three::new("same-file-again").await;
    three.turn_on(&[FROM, INTO]);
    let (from, into) = (three.from, three.into);
    let to = vec![(three.acct(), into)];
    let review = three.ask(to).await.expect("it may");
    three.account.command(Command::OpenTimeline {
        room: into,
        claims: TimelineClaims::none(),
    });
    for off in [&[FROM][..], &[INTO][..]] {
        three.turn_on(off);
        let sent = three.send(&review, into, None, NameMode::Neutral).await;
        assert!(matches!(sent, Err(SendError::NotTheSameFile)), "{sent:?}");
        let sent = three.broadcast(&review, into).await;
        assert!(
            matches!(
                sent,
                Err(BroadcastError::Refused(SendError::NotTheSameFile))
            ),
            "{sent:?}"
        );
    }
    three.turn_on(&[FROM, INTO]);
    for (refuses, unread) in [
        (Some(INTO), None),
        (None, Some(attachments::UNSTRIPPABLE)),
        (None, Some(FORWARD_WITHOUT_COPYING)),
    ] {
        {
            let mut says = three.says.lock().expect("the settings");
            (says.refuses, says.unread) = (refuses, unread);
        }
        let sent = three.send(&review, into, None, NameMode::Neutral).await;
        assert!(matches!(sent, Err(SendError::NotTheSameFile)), "{sent:?}");
    }
    three.says.lock().expect("the settings").unread = None;
    let sent = three.send(&review, from, None, NameMode::Neutral).await;
    assert!(matches!(sent, Err(SendError::NoSuchAttachment)), "{sent:?}");
    let sent = three.send(&review, into, None, NameMode::Hash).await;
    assert!(matches!(sent, Err(SendError::NotSent(_))), "{sent:?}");
    assert_eq!(three.account.asked("/send/").await, 0);
    three
        .send(&review, into, None, NameMode::Neutral)
        .await
        .expect("as the review showed it");
    three.no_media().await;
    three.account.stop().await;
}

/// To several rooms it goes with a message to each, which waits for its
/// outcome as a text does.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_file_goes_to_several_rooms() {
    let mut three = Three::new("same-file-several").await;
    three.turn_on(&[FROM, INTO]);
    let acct = three.acct();
    let (from, into, clear) = (three.from, three.into, three.clear);
    let review = three.ask(vec![(acct, into), (acct, from)]).await;
    let review = review.expect("it may go to both");
    let client = three.account.client.clone();
    for (room, id) in [
        (into, room_id!("!into:hs.test")),
        (from, room_id!("!from:hs.test")),
    ] {
        let (content, answer) = queued(&client, id, three.broadcast(&review, room)).await;
        // The account has no identity, without which nothing is encrypted
        // for anybody: the room's queue took the message, and then failed.
        assert!(matches!(answer, Err(BroadcastError::NotSent)), "{answer:?}");
        assert_eq!(content["file"], sealed("mxc://hs.test/pier"));
        assert_eq!(content["body"], "image.jpg");
    }
    let sent = three.broadcast(&review, clear).await;
    assert!(
        matches!(
            sent,
            Err(BroadcastError::Refused(SendError::NotTheSameFile))
        ),
        "{sent:?}"
    );
    assert_eq!(three.account.asked("/send/").await, 0);
    three.no_media().await;
    three.account.stop().await;
}

/// The core's answer over every combination of facts (SF-1, SF-2): a permit
/// where nothing speaks against the same file and nowhere else, for that
/// account, room and file alone. Over the rooms of every pair and triple of
/// them, yes only where each has one (SF-3).
#[test]
fn a_permit_exists_exactly_where_nothing_speaks_against_it() {
    let acct = kyubi_core::key_pool::AcctId::new;
    let all: Vec<SameFileFacts> = (0..=255_u8)
        .map(|bits| {
            let bit = |at: u8| bits >> at & 1 == 1;
            SameFileFacts {
                from: acct(1),
                to: acct(if bit(0) { 2 } else { 1 }),
                room: 7,
                item: 9,
                encrypted: !bit(1),
                uploaded: !bit(2),
                allowed_from: !bit(3),
                allowed_to: !bit(4),
                room_encrypted: !bit(5),
                must_be_clean: bit(6),
                altered: bit(7),
            }
        })
        .collect();
    // Only the first has nothing against it.
    for (at, facts) in all.iter().enumerate() {
        assert_eq!(same_file_permit(*facts).is_some(), at == 0, "{at}");
        assert_eq!(same_file_for_all(&[*facts]), at == 0, "{at}");
        for (two, other) in all.iter().enumerate() {
            let both = at == 0 && two == 0;
            assert_eq!(same_file_for_all(&[*facts, *other]), both);
            assert_eq!(same_file_for_all(&[all[0], *facts, *other]), both);
        }
    }
    assert!(!same_file_for_all(&[]), "there is no room to send to");
    for (to, room, item, right) in [
        (1, 7, 9, true),
        (2, 7, 9, false),
        (1, 8, 9, false),
        (1, 7, 8, false),
    ] {
        let permit = same_file_permit(all[0]).expect("nothing against it");
        assert_eq!(permit.permits(acct(to), room, item), right);
    }
}
