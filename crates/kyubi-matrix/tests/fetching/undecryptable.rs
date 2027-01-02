// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Old messages whose key is not here (B1825): none is tried while nothing
//! came that could open it, however many pages its session goes over, and a
//! key that comes opens its own session's messages and has no other tried.
//! What the SDK tries is counted by the warning it logs each time, and kyubi
//! says once how many wait.

use std::sync::atomic::{AtomicUsize, Ordering};

use kyubi_matrix::log_events;
use tracing::field::{Field, Visit};
use tracing::span;

use super::*;

/// How many people write in turn, each with a session of their own.
const WRITERS: usize = 10;

/// How many messages a session encrypts before the next one.
const ROTATES: usize = 100;

/// How often the SDK said that it could not decrypt a message, in this
/// process: a test of this file runs in one of its own.
static TRIED: AtomicUsize = AtomicUsize::new(0);

/// How often kyubi's log said that fetched messages have no key, and how many
/// it said.
static SAID: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

/// Counts those records and drops everything else.
struct Counter;

struct Says(bool);

impl Visit for Says {
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "messages" {
            SAID[0].fetch_add(1, Ordering::AcqRel);
            let messages = usize::try_from(value).expect("a small number");
            SAID[1].fetch_add(messages, Ordering::AcqRel);
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0 |= field.name() == "message"
            && format!("{value:?}").starts_with("Failed to decrypt a room event");
    }
}

impl tracing::Subscriber for Counter {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.is_event()
            && (metadata.target() == "matrix_sdk_crypto::machine"
                || metadata.name() == log_events::HISTORY_NO_KEY)
    }

    fn new_span(&self, _span: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _span: &span::Id, _values: &span::Record<'_>) {}

    fn record_follows_from(&self, _span: &span::Id, _follows: &span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut says = Says(false);
        event.record(&mut says);
        if says.0 {
            TRIED.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn enter(&self, _span: &span::Id) {}

    fn exit(&self, _span: &span::Id) {}
}

/// Encrypts every message of [`TEA`], by [`WRITERS`] people in turn, and
/// answers the keys of all sessions, the oldest first.
fn sealed(home: &Home) -> Vec<ExportedRoomKey> {
    let mut keys = Vec::new();
    let mut sessions: Vec<(GroupSession, usize)> = Vec::new();
    home.change(TEA, |room| {
        room.encrypted = true;
        for (at, event) in room.events.iter_mut().enumerate() {
            let writer = at % WRITERS;
            if sessions
                .get(writer)
                .is_none_or(|(_, sent)| *sent == ROTATES)
            {
                let session = GroupSession::new(SessionConfig::version_1());
                keys.push(exported(&session));
                if let Some(held) = sessions.get_mut(writer) {
                    *held = (session, 0);
                } else {
                    sessions.push((session, 0));
                }
            }
            let (session, sent) = &mut sessions[writer];
            *sent += 1;
            seal(event, session);
        }
    });
    keys
}

/// Keeps `key` in the client's store, as a key that came is.
async fn import(client: &Client, key: ExportedRoomKey) {
    let machine = client.olm_machine_for_testing().await;
    let store = machine.as_ref().expect("its encryption").store();
    store
        .import_exported_room_keys(vec![key], |_, _| {})
        .await
        .expect("the key is kept");
}

/// An encrypted room of `many` messages, all of one session, and its key from
/// its first message on and from that of `later` on.
fn of_one_session(home: &Home, many: u64, later: usize) -> [ExportedRoomKey; 2] {
    home.room(TEA, many);
    let mut session = GroupSession::new(SessionConfig::version_1());
    let first = exported(&session);
    let mut from_later = None;
    home.change(TEA, |room| {
        room.encrypted = true;
        for (at, event) in room.events.iter_mut().enumerate() {
            if at == later {
                from_later = Some(exported(&session));
            }
            seal(event, &mut session);
        }
    });
    [first, from_later.expect("there are as many")]
}

/// A key that came while nobody listened, after the last run had ended in
/// order, is asked about at the next start.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_came_unheard_is_found_at_the_next_start() {
    let home = Home::new("everything").await;
    let [key, _] = of_one_session(&home, 20, 1);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    while run.find("tea").await != (0, 20) {}
    run.stop().await;
    let (client, beside) = home.restored().await;
    import(&client, key).await;
    drop((client, beside));

    let mut run = home.start().await;
    run.found("tea", 20).await;
    run.stop().await;
}

/// A key that opens later messages only opens those, and a better one that
/// comes after it the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_better_key_opens_the_rest() {
    let home = Home::new("everything").await;
    let [first, later] = of_one_session(&home, 20, 12);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    while run.find("tea").await != (0, 20) {}
    import(run.client.as_ref().expect("held"), later).await;
    run.found("tea", 8).await;
    import(run.client.as_ref().expect("held"), first).await;
    run.found("tea", 20).await;
    run.stop().await;
}

/// Old messages without a key are fetched and wait, and no try is wasted on
/// them; the key of one session has its own messages read, each once.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_without_a_key_is_not_tried() {
    tracing::subscriber::set_global_default(Counter).expect("the only one");
    let home = Home::new("everything").await;
    home.room(TEA, 3_000);
    let keys = sealed(&home);
    home.sync(&[(TEA, 5, true)]);
    let mut run = home.start().await;
    run.until(HistoryStands::Done).await;
    while run.find("tea").await != (0, 3_000) {}
    // matrix-sdk tries what the sync brought itself, and one message of each
    // session has it ask the user's other devices for the key.
    let tried = TRIED.load(Ordering::Acquire);
    assert!(tried >= keys.len(), "{tried} tries");
    assert!(tried <= keys.len() + 5 * 4, "{tried} tries");

    let key = keys.into_iter().next().expect("a key");
    import(run.client.as_ref().expect("held"), key).await;
    run.found("tea", ROTATES).await;
    assert_eq!(run.find("tea").await, (ROTATES, 3_000 - ROTATES));
    assert_eq!(TRIED.load(Ordering::Acquire), tried);
    run.stop().await;
    let [times, messages] = SAID.each_ref().map(|said| said.load(Ordering::Acquire));
    assert_eq!(times, 1, "one record for all of them");
    assert!((2_900..=3_000).contains(&messages), "{messages} messages");
}
