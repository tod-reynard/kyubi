// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what reading in one account does in the profile's others
//! (D1249, `kyubi_matrix::account::read_together`), each account against a
//! `MatrixMockServer` of its own. Every identifier is synthetic.

use std::collections::BTreeSet;
use std::time::Duration;

use kyubi_matrix::account::mark_read::{MarkRead, MarkReader, ReadRoom};
use kyubi_matrix::account::notify::ProfileIds;
use kyubi_matrix::account::own_reads::{KeptNews, KeptReceipt};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::read_together::{Parts, ReadElsewhere, ReadThere, read_there, run};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::account::unread::SentReceipts;
use matrix_sdk::ruma::api::client::receipt::create_receipt::v3::ReceiptType as SentType;
use matrix_sdk::ruma::events::AnySyncTimelineEvent;
use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{EventId, OwnedEventId, RoomId, room_id};
use matrix_sdk::{Client, Room, ThreadingSupport};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::json;
use tokio::sync::mpsc;

use crate::mock_server::Server;

/// The type of a receipt that is kept on this computer.
const KEPT: &str = "local.read";

fn here() -> &'static RoomId {
    room_id!("!shared:hs.test")
}

fn id(message: usize) -> OwnedEventId {
    format!("$m{message}:hs.test")
        .try_into()
        .expect("an event ID")
}

/// A message, or what a device could not decrypt.
fn message(number: usize, root: Option<usize>, sealed: bool) -> Raw<AnySyncTimelineEvent> {
    let mut content = if sealed {
        json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg2yyOwAtHaZAwyKg2w",
            "device_id": "DEVICE",
            "sender_key": "sender+key",
            "session_id": "session",
        })
    } else {
        json!({ "msgtype": "m.text", "body": "a message" })
    };
    if let Some(root) = root {
        content["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": id(root) });
    }
    serde_json::from_value(json!({
        "type": if sealed { "m.room.encrypted" } else { "m.room.message" },
        "event_id": id(number),
        "sender": "@other:hs.test",
        "origin_server_ts": 1_000 + number,
        "content": content,
    }))
    .expect("a raw event")
}

/// One account of the profile, in the room.
struct Account {
    server: Server,
    client: Client,
    tell: mpsc::UnboundedSender<ReadElsewhere>,
    kept: mpsc::UnboundedReceiver<KeptReceipt>,
    news: KeptNews,
    settings: (String, RoomSettingsLookups),
}

/// A settings route: `together`, and receipts that go out as `sends`.
fn route(together: &'static str, sends: &'static str) -> (String, RoomSettingsLookups) {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let of = |key: &String| {
                    Some(match key.as_str() {
                        READ_ONLY => json!(false),
                        "notifications.messages.read_together" => json!(together),
                        _ => json!(sends),
                    })
                };
                let answer = lookup.keys.iter().map(of).collect();
                let _answered = lookup.reply.send(answer);
            }
        }
    });
    ("account".to_owned(), route)
}

impl Account {
    async fn new(together: &'static str, sends: &'static str) -> Self {
        let server = Server::new().await;
        let client = server
            .client_builder()
            .on_builder(|builder| {
                builder.with_threading_support(ThreadingSupport::Enabled {
                    with_subscriptions: false,
                })
            })
            .build()
            .await;
        server
            .mock_send_receipt(SentType::ReadPrivate)
            .ok()
            .mount()
            .await;
        server.mock_send_receipt(SentType::Read).ok().mount().await;
        server
            .sync_room(&client, JoinedRoomBuilder::new(here()))
            .await;
        let (news, kept) = KeptNews::new();
        let (tell, heard) = mpsc::unbounded_channel();
        let settings = route(together, sends);
        let account = Self {
            server,
            client,
            tell,
            kept,
            news,
            settings,
        };
        tokio::spawn(run(account.parts(), heard));
        account
    }

    fn parts(&self) -> Parts {
        Parts {
            client: self.client.clone(),
            settings: Some(self.settings.clone()),
            threaded: true,
            news: Some(self.news.clone()),
        }
    }

    fn room(&self) -> Room {
        self.client.get_room(here()).expect("the room")
    }

    /// Brings `messages` by a sync, and waits until the account holds them.
    async fn hears(&self, messages: impl IntoIterator<Item = Raw<AnySyncTimelineEvent>>) {
        let mut room = JoinedRoomBuilder::new(here());
        let before = self.held().await;
        let mut count = 0;
        for message in messages {
            room = room.add_timeline_event(message);
            count += 1;
        }
        self.server.sync_room(&self.client, room).await;
        for _ in 0..200 {
            if self.held().await >= before + count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.held().await, before + count, "what the cache holds");
    }

    async fn held(&self) -> usize {
        let cache = self.client.event_cache().expect("an event cache");
        let (room, _keep) = cache.room(here()).await.expect("the room's cache");
        room.events().await.expect("its events").len()
    }

    /// Has the account read `thread` up to `message`, as its homeserver says.
    async fn reads(&self, thread: ReceiptThread, message: usize) {
        let own = self.client.user_id().expect("logged in");
        let receipts = EventFactory::new()
            .read_receipts()
            .add(id(message), own, ReceiptType::ReadPrivate, thread)
            .into_event();
        let room = JoinedRoomBuilder::new(here()).add_receipt(receipts);
        self.server.sync_room(&self.client, room).await;
    }

    async fn read_there(&self, thread: &ReceiptThread, message: usize) -> Option<ReadThere> {
        read_there(
            &self.room(),
            true,
            thread,
            &id(message),
            &ProfileIds::default(),
        )
        .await
    }

    fn told(&self, there: ReadThere, wait: Duration) {
        let read = ReadElsewhere { there, wait };
        self.tell.send(read).expect("the task runs");
    }

    /// The event the account counts `thread` as read up to on its own.
    async fn kept(&self, thread: &ReceiptThread) -> Option<OwnedEventId> {
        let own = self.client.user_id().expect("logged in");
        let kind = ReceiptType::from(KEPT);
        let receipt = self.room().load_user_receipt(kind, thread, own).await;
        receipt.expect("a store").map(|(event, _)| event)
    }

    /// Waits until that is `message`.
    async fn gets_to(&self, thread: &ReceiptThread, message: usize) {
        let wanted = Some(id(message));
        for _ in 0..200 {
            if self.kept(thread).await == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(self.kept(thread).await, wanted);
    }

    /// The receipts sent, by the path's end.
    async fn sent(&self) -> Vec<String> {
        let requests = self.server.server().received_requests().await;
        let of = |path: &str| Some(path.split_once("/receipt/")?.1.replace("%24", "$"));
        let requests = requests.unwrap_or_default();
        requests.iter().filter_map(|r| of(r.url.path())).collect()
    }
}

/// Time for a task to do what it must not.
async fn a_while() {
    tokio::time::sleep(Duration::from_millis(250)).await;
}

/// Another account counts as read what the first has read and it holds itself,
/// up to the first message that the first did not read. Nothing is sent. One
/// that comes later than the first one's receipt is read as it comes.
#[tokio::test(flavor = "multi_thread")]
async fn the_others_count_it_as_read_here() {
    let one = Account::new("local", "private").await;
    let mut other = Account::new("local", "private").await;
    one.hears([1, 2, 3, 5].map(|n| message(n, None, false)))
        .await;
    // Message 4 never came to the first account.
    other
        .hears([2, 3, 4].map(|n| message(n, None, false)))
        .await;
    let main = ReceiptThread::Main;
    let there = one.read_there(&main, 5).await.expect("it holds the event");
    other.told(there, Duration::ZERO);
    other.gets_to(&main, 3).await;
    assert!(
        matches!(other.kept.recv().await, Some((_, at, _)) if at == id(3)),
        "the inbox hears of it"
    );
    assert_eq!(other.room().num_unread_messages(), 1, "message 4 waits");

    let late = Account::new("local", "private").await;
    let there = one.read_there(&main, 5).await.expect("it holds the event");
    late.told(there, Duration::ZERO);
    late.hears([1, 2].map(|n| message(n, None, false))).await;
    late.gets_to(&main, 2).await;
    for account in [&one, &other, &late] {
        assert_eq!(account.sent().await, Vec::<String>::new());
    }
}

/// A call that the first account never got is not passed over in the other,
/// where it notified, though it is no message.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_is_not_passed_over() {
    let one = Account::new("local", "private").await;
    let other = Account::new("local", "private").await;
    // The push rules are applied once the account knows itself in the room.
    let own = other.client.user_id().expect("logged in");
    let factory = EventFactory::new().room(here());
    let joined = factory.sender(own).member(own).into_raw_sync_state();
    let known = JoinedRoomBuilder::new(here()).add_state_event(joined);
    other.server.sync_room(&other.client, known).await;
    let call = serde_json::from_value(json!({
        "type": "m.call.invite",
        "event_id": id(2),
        "sender": "@other:hs.test",
        "origin_server_ts": 1_002,
        "content": {
            "call_id": "call", "party_id": "party", "version": "1", "lifetime": 60_000,
            "offer": { "type": "offer", "sdp": "v=0" },
        },
    }));
    one.hears([1, 3].map(|n| message(n, None, false))).await;
    other
        .hears([
            message(1, None, false),
            call.expect("a raw event"),
            message(3, None, false),
        ])
        .await;
    let main = ReceiptThread::Main;
    let there = one.read_there(&main, 3).await.expect("it holds the event");
    other.told(there, Duration::ZERO);
    other.gets_to(&main, 1).await;
    a_while().await;
    assert_eq!(other.kept(&main).await, Some(id(1)));
}

/// Nothing is counted under `off`, and not in a room that the user marked as
/// unread.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_to_stay_unread_stays_so() {
    let one = Account::new("local", "private").await;
    let off = Account::new("off", "private").await;
    let marked = Account::new("local", "private").await;
    let flag = serde_json::from_value(json!({
        "type": "m.marked_unread", "content": { "unread": true },
    }));
    let flagged =
        JoinedRoomBuilder::new(here()).add_account_data_bulk([flag.expect("raw account data")]);
    marked.server.sync_room(&marked.client, flagged).await;
    assert!(marked.room().is_marked_unread());
    for account in [&one, &off, &marked] {
        account.hears([1, 2].map(|n| message(n, None, false))).await;
    }
    let main = ReceiptThread::Main;
    for account in [&off, &marked] {
        let there = one.read_there(&main, 2).await.expect("it holds the event");
        account.told(there, Duration::ZERO);
    }
    a_while().await;
    for account in [&off, &marked] {
        assert_eq!(account.kept(&main).await, None);
        assert_eq!(account.sent().await, Vec::<String>::new());
    }
}

/// Under `private` the other account's homeserver is told once, by a private
/// receipt, and only after the wait. An account that sends no receipts sends
/// none for this either, and counts all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_private_receipt_waits_its_time() {
    let one = Account::new("local", "private").await;
    let tells = Account::new("private", "public").await;
    let silent = Account::new("private", "none").await;
    for account in [&one, &tells, &silent] {
        account
            .hears([1, 2, 3].map(|n| message(n, None, false)))
            .await;
    }
    let main = ReceiptThread::Main;
    let wait = Duration::from_millis(900);
    for upto in [2, 3] {
        for account in [&tells, &silent] {
            let there = one.read_there(&main, upto).await.expect("it is held");
            account.told(there, wait);
            account.gets_to(&main, upto).await;
        }
    }
    assert_eq!(tells.sent().await, Vec::<String>::new(), "not yet");
    for _ in 0..200 {
        if !tells.sent().await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    a_while().await;
    assert_eq!(tells.sent().await, ["m.read.private/$m3:hs.test"]);
    assert_eq!(silent.sent().await, Vec::<String>::new());
}

/// A thread is read by its own receipt, and the room without its replies. What
/// the first account could not decrypt it has not read.
#[tokio::test(flavor = "multi_thread")]
async fn threads_and_sealed_messages_are_apart() {
    let one = Account::new("local", "private").await;
    let other = Account::new("local", "private").await;
    let events = || {
        [
            message(1, None, false),
            message(2, Some(1), false),
            message(3, None, false),
            message(4, Some(1), false),
        ]
    };
    for account in [&one, &other] {
        account.hears(events()).await;
    }
    let main = ReceiptThread::Main;
    let thread = ReceiptThread::Thread(id(1));
    let there = one.read_there(&main, 3).await.expect("it is held");
    other.told(there, Duration::ZERO);
    other.gets_to(&main, 3).await;
    a_while().await;
    assert_eq!(other.kept(&thread).await, None);
    let there = one.read_there(&thread, 2).await.expect("it is held");
    other.told(there, Duration::ZERO);
    other.gets_to(&thread, 2).await;

    one.hears([message(5, None, true), message(6, None, false)])
        .await;
    other.hears([5, 6].map(|n| message(n, None, false))).await;
    let there = one.read_there(&main, 6).await.expect("it is held");
    other.told(there, Duration::ZERO);
    a_while().await;
    assert_eq!(other.kept(&main).await, Some(id(3)));
}

/// "Mark read for this account only" is known before the receipt is heard: the
/// others stop before what it reads, also where the account reads on, and
/// messages before it that are loaded later are not named either.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_read_alone_is_kept_from_the_others() {
    let mut one = Account::new("local", "none").await;
    let other = Account::new("local", "none").await;
    for account in [&one, &other] {
        account
            .hears([1, 2, 3].map(|n| message(n, None, false)))
            .await;
    }
    let main = ReceiptThread::Main;
    one.reads(main.clone(), 1).await;
    let there = one.read_there(&main, 1).await;
    other.told(there.expect("it is held"), Duration::ZERO);
    other.gets_to(&main, 1).await;
    let ids = ProfileIds::default();
    let keys = Keys::default();
    let reader = MarkReader {
        client: one.client.clone(),
        keys: keys.clone(),
        ids: Some(ids.clone()),
        settings: Some(one.settings.clone()),
        threaded: true,
        news: Some(one.news.clone()),
        sent: SentReceipts::default(),
    };
    let (done, mut marked) = mpsc::unbounded_channel();
    let rooms = vec![ReadRoom {
        room: keys.room(here()),
        threads: Vec::new(),
    }];
    reader
        .run(MarkRead {
            rooms,
            turn: None,
            stop: None,
            alone: true,
            done,
        })
        .await;
    assert!(
        marked
            .recv()
            .await
            .is_some_and(|marked| marked.read.is_ok())
    );
    let (room, event, _) = one.kept.recv().await.expect("the receipt is heard");
    assert_eq!(event, id(3));
    let there = read_there(&room, true, &main, &event, &ids).await;
    assert!(there.is_none(), "it is for this account");
    for account in [&one, &other] {
        account.hears([message(4, None, false)]).await;
    }
    // Another actor of the account has the same numbers of its profile.
    let there = read_there(&one.room(), true, &main, &id(4), &ids).await;
    other.told(there.expect("it is held"), Duration::ZERO);
    a_while().await;
    assert_eq!(other.kept(&main).await, Some(id(1)));
}

/// What an account owed its homeserver when it stopped, or could not tell it,
/// is told once it follows the others again: it goes by what the homeserver
/// knows, and not by what is read here already.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_owed_is_told_after_a_restart() {
    let one = Account::new("local", "private").await;
    let mut other = Account::new("private", "private").await;
    for account in [&one, &other] {
        account.hears([1, 2].map(|n| message(n, None, false))).await;
    }
    let main = ReceiptThread::Main;
    let there = one.read_there(&main, 2).await.expect("it is held");
    other.told(there.clone(), Duration::from_secs(60));
    other.gets_to(&main, 2).await;
    let (tell, heard) = mpsc::unbounded_channel();
    tokio::spawn(run(other.parts(), heard));
    // The first one stops with what it owed.
    other.tell = tell;
    other.told(there, Duration::ZERO);
    for _ in 0..200 {
        if !other.sent().await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(other.sent().await, ["m.read.private/$m2:hs.test"]);
}

/// Draws numbers below a bound, the same ones for a seed.
struct Draws(u64);

impl Draws {
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap_or(0) % bound.max(1)
    }
}

/// An account in the plain model that the accounts are held against.
#[derive(Default)]
struct Model {
    /// The messages it holds, in order.
    holds: Vec<usize>,
    /// The last one it has read, by its own receipt or as the others did.
    upto: Option<usize>,
    /// Those its own receipts read.
    itself: BTreeSet<usize>,
}

/// Random accounts hold random messages and read on at random. None reads a
/// message that no account has read by itself, none goes back, and each gets
/// as far as a plain model says. Nothing is sent.
#[tokio::test(flavor = "multi_thread")]
async fn random_accounts_read_together() {
    const MESSAGES: usize = 9;
    for seed in 1..=6 {
        let mut draws = Draws(seed);
        let mut accounts = Vec::new();
        let mut models: Vec<Model> = Vec::new();
        for _ in 0..3 {
            let holds: Vec<usize> = (0..MESSAGES).filter(|_| draws.below(4) > 0).collect();
            let account = Account::new("local", "private").await;
            account
                .hears(holds.iter().map(|n| message(*n, None, false)))
                .await;
            accounts.push(account);
            models.push(Model {
                holds,
                ..Model::default()
            });
        }
        let main = ReceiptThread::Main;
        for _ in 0..8 {
            let who = draws.below(accounts.len());
            let model = &mut models[who];
            let Some(at) = model.holds.get(draws.below(model.holds.len())).copied() else {
                continue;
            };
            // A receipt never goes back.
            if model.upto.is_some_and(|upto| upto >= at) {
                continue;
            }
            model.upto = Some(at);
            model
                .itself
                .extend(model.holds.iter().filter(|held| **held <= at));
            accounts[who].reads(main.clone(), at).await;
            let there = accounts[who]
                .read_there(&main, at)
                .await
                .expect("it is held");
            for (other, account) in accounts.iter().enumerate() {
                if other != who {
                    account.told(there.clone(), Duration::ZERO);
                }
            }
            let all: BTreeSet<usize> = models.iter().flat_map(|m| m.itself.clone()).collect();
            for (other, account) in accounts.iter().enumerate() {
                let model = &mut models[other];
                let next = |upto: Option<usize>| {
                    let after = |held: &&usize| upto.is_none_or(|upto| **held > upto);
                    model.holds.iter().find(after).copied()
                };
                let (mut upto, before) = (model.upto, model.upto);
                while let Some(read) = next(upto).filter(|next| all.contains(next)) {
                    upto = Some(read);
                }
                if other != who && upto != before {
                    account.gets_to(&main, upto.expect("it moved")).await;
                }
                model.upto = upto;
            }
        }
        a_while().await;
        for (account, model) in accounts.iter().zip(&models) {
            let kept = account.kept(&main).await;
            let at = |event: &EventId| model.holds.iter().position(|held| id(*held) == event);
            let place = model.upto.and_then(|upto| at(&id(upto)));
            assert!(
                kept.as_deref().and_then(at) <= place,
                "seed {seed}: too far"
            );
            assert_eq!(account.sent().await, Vec::<String>::new(), "seed {seed}");
        }
    }
}
