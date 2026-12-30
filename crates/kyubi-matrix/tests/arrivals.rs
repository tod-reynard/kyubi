// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 test of when messages came in (D709), through a started actor and
//! against matrix-sdk's `MatrixMockServer`: the rows of an open room are told
//! the time of what a sync brings, and of nothing that was there before.
//! What the task makes of every other answer is tested beside it
//! (`account/arrivals.rs`), and the rules are proved in
//! `kyubi_core::message_arrivals`. Every identifier is synthetic.

use std::time::{SystemTime, UNIX_EPOCH};

use kyubi_matrix::account::actor::Options;
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::rows::{RowContent, RowKey};

use crate::actor_timelines::Account;
use crate::quotes::{Queue, sync, text};

/// The time now, in milliseconds since the epoch.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let ms = since.expect("a clock").as_millis();
    ms.try_into().expect("this age")
}

fn row(account: &Account, said: &str) -> Option<RowKey> {
    let shows =
        |content: &RowContent| matches!(content, RowContent::Message { body, .. } if body == said);
    let row = account.rows.iter().find(|row| shows(&row.content));
    row.map(|row| row.key)
}

/// D709: the first messages of a room have no time. One that a later sync
/// brings has the time this device had then, and is late by it only if it
/// was sent since the sync goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_is_told_when_its_message_came() {
    const SENDER: &str = "@carol:hs.test";
    let syncs = Queue::default();
    let first = text("$first:hs.test", SENDER, "first");
    syncs.push(sync(&[first], Some("t500")));
    let options = Options::default();
    let mut account = Account::start_over("arrivals", syncs.clone(), options, async |_| {}).await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    assert!(row(&account, "first").is_some());
    assert_eq!(account.came, []);
    let before = now();
    let old = text("$old:hs.test", SENDER, "old");
    let mut new = text("$new:hs.test", SENDER, "new");
    new["origin_server_ts"] = before.into();
    syncs.push(sync(&[old, new], None));
    account.until(|account| account.came.len() == 2).await;
    account.settle().await;
    let after = now();
    for (said, live) in [("old", false), ("new", true)] {
        let row = row(&account, said).expect("the row");
        let of_row = account.came.iter().filter(|(of, _)| *of == row);
        let [(_, came)] = of_row.collect::<Vec<_>>()[..] else {
            panic!("told once of {said:?}");
        };
        assert!((before..=after).contains(&came.at), "{said:?}");
        assert_eq!(came.live, live, "{said:?}");
    }
    account.stop().await;
}
