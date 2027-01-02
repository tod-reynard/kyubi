// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The room timeline's forwarder and the key pool (KS-45): it reports its
//! undecryptable items to the account's asker, and reports them all again
//! when the pool asks. Its items are those of a live timeline of the mock
//! that holds an undecryptable event, built as the actor builds it; the
//! test reads the account's asks in place of its asker. Every identifier
//! is synthetic.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use matrix_sdk_ui::timeline::TimelineItem;
use tokio::sync::mpsc;

use super::{Forward, StateCell};
use crate::account::ReceiveFrom;
use crate::account::history::Loads;
use crate::account::polls::Polls;
use crate::account::readers::ReadBy;
use crate::account::rows::Keys;
use crate::account::threads::Threads;
use crate::account::typing::Typists;
use crate::key_pool::KeyPool;
use crate::key_pool::live_tests::{QUIET, first_sight, sights, undecryptable};
use crate::storage::{AcctId, FileStore, StoreKey};

/// KS-45 (review answer): when the pool asks the account's open timelines
/// to report every undecryptable item again, the room timeline's
/// forwarder reports its undecryptable row again.
#[tokio::test(flavor = "multi_thread")]
async fn the_room_timeline_reports_its_rows_again_when_asked() {
    let fixture = undecryptable().await;
    let pool = KeyPool::new();
    let acct = AcctId::new_random();
    pool.register(acct, "p", 0);
    let (seat, tasks) = pool
        .attach(acct, ReceiveFrom::CrossSignedOrLegacy, false)
        .expect("a seat");
    let mut asks = tasks.asks;

    let dir = std::env::temp_dir().join(format!("kyubi-forward-{}", AcctId::new_random()));
    let store = FileStore::new(&dir).expect("a fixture store");
    let key = Arc::new(StoreKey::create(&store, AcctId::new_random()).expect("a store key"));
    let keys = Keys::default();
    let (events, _rows) = mpsc::unbounded_channel();
    let threads = Threads::new(fixture.client.clone(), keys.clone(), events.clone(), key);
    let polls = Polls::new(
        fixture.client.clone(),
        keys.clone(),
        StateCell::starting(events.clone()),
    );
    let room = keys.room(fixture.room.room_id());
    let forward = Forward {
        room,
        typists: Arc::new(Typists::new(room, events.clone())),
        room_id: fixture.room.room_id().to_owned(),
        generation: 0,
        events,
        seat: Some(seat.clone()),
        polls: polls.watch(),
        roots: threads.roots(),
        read_by: ReadBy::new(keys.clone(), None),
        mention_marks: crate::account::everyone::MentionMarks::default(),
        sealed_changes: crate::account::sealed_changes::SealedChanges::new(keys.clone()),
        keys,
        pinned: Mutex::new(Vec::new()),
        sdk_room: fixture.room.clone(),
        loads: Loads::default(),
        timeline: Arc::downgrade(&fixture.timeline),
        fills: Mutex::default(),
        carried: Mutex::default(),
        fetched: Arc::default(),
        filling: super::Filling::new(),
    };
    let (_resend, resends) = mpsc::unbounded_channel();
    let task = tokio::spawn(forward.run(
        fixture.items.clone(),
        futures_util::stream::pending::<Vec<VectorDiff<Arc<TimelineItem>>>>(),
        resends,
    ));
    first_sight(&mut asks, &fixture.event).await;

    seat.report_again_now();
    assert!(
        sights(&mut asks, &fixture.event, QUIET).await >= 1,
        "reported again when asked"
    );
    task.abort();
    let _removed = std::fs::remove_dir_all(dir);
}
