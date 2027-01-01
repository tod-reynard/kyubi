// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Rooms that two accounts of a profile are in (D895): the old messages of an
//! open room are asked for by one of them, and both find them; a room that
//! not everybody can read is fetched by each; an account that wants more, or
//! ignores somebody the other doesn't, is served as if it were alone; and
//! what one deleted, or who no longer runs, is taken into account.

use super::*;

const DAVE: &str = "@dave:hs.test";

/// Two accounts in the room [`TEA`] of 250 messages, which `change` changes
/// for both. Each has the last five from its first sync.
async fn two(own: &'static str, other: &'static str, change: impl Fn(&mut Room)) -> [Home; 2] {
    let first = Home::new(own).await;
    let second = first.beside(other).await;
    first.room(TEA, 250);
    first.change(TEA, |room| {
        room.visible = Some("shared");
        change(room);
    });
    let room = locked(&first.world).rooms[TEA].clone();
    locked(&second.world).rooms.insert(TEA.to_owned(), room);
    first.sync(&[(TEA, 5, true)]);
    second.sync(&[(TEA, 5, true)]);
    [first, second]
}

/// Starts both, the second one first, and the other once that one has the
/// room and says what it wants of it. Waits until each can say that nothing
/// is missing: the one that leaves the room to the other has nothing to
/// fetch, so its state would not tell.
async fn both(homes: &[Home; 2]) -> [Run; 2] {
    let mut second = homes[1].start().await;
    second.until(HistoryStands::Fetches).await;
    let mut first = homes[0].start().await;
    for run in [&mut first, &mut second] {
        whole(run).await;
        run.until(HistoryStands::Done).await;
    }
    [first, second]
}

/// Searches until nothing of any room is missing.
async fn whole(run: &mut Run) {
    let began = tokio::time::Instant::now();
    loop {
        let found = run.look("tea", SearchScope::Account).await;
        let cover = found.reaches.and_then(|reaches| reaches.cover);
        if found.found > 0 && cover == Some(Cover::Whole) {
            return;
        }
        assert!(began.elapsed() < STEP, "{cover:?} after so long");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Every page of the room, from below the five that the sync brought.
fn all() -> Vec<Asked> {
    vec![page(TEA, 245), page(TEA, 145), page(TEA, 45)]
}

/// The place of the account that asked for something: the only one.
fn fetcher(homes: &[Home; 2]) -> usize {
    let asked = homes.each_ref().map(|home| !home.asked().is_empty());
    assert_ne!(asked[0], asked[1], "both of them asked, or none");
    usize::from(asked[1])
}

/// One of the two asks for the old messages, once each; both find all of
/// them, each once, and say that nothing is missing. What arrives later
/// each takes in by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_two_accounts_are_in_is_fetched_once() {
    let homes = two("everything", "everything", |_| ()).await;
    let mut runs = both(&homes).await;
    let one = fetcher(&homes);
    assert_eq!(homes[one].asked(), all());
    for run in &mut runs {
        assert_eq!(run.find("tea").await, (250, 0));
        assert_eq!(run.find("tea 17").await, (13, 0));
        assert_eq!(run.here(), (0, 0, 0));
    }
    let room = homes[one].asked().len();
    for (home, run) in homes.iter().zip(&mut runs) {
        home.grows(TEA, 3);
        home.sync(&[(TEA, 3, false)]);
        run.found("tea", 253).await;
    }
    assert_eq!(homes[one].asked().len(), room);
    assert_eq!(homes[1 - one].asked(), []);
    for run in runs {
        run.stop().await;
    }
}

/// Where the two may have been shown different things, each fetches by
/// itself, and finds what is its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_not_open_to_all_is_fetched_by_each() {
    let kinds: [fn(&mut Room); 3] = [
        |room| room.visible = Some("joined"),
        |room| room.visible = None,
        |room| room.encrypted = true,
    ];
    for change in kinds {
        let homes = two("everything", "everything", change).await;
        for (home, mut run) in homes.iter().zip(both(&homes).await) {
            assert_eq!(home.asked(), all());
            assert_eq!(run.find("tea").await, (250, 0));
            run.stop().await;
        }
    }
}

/// Once the room is seen to be closed, neither asks the other's index any
/// more, and the one that did fetches by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_is_closed_later_is_no_longer_shared() {
    let homes = two("everything", "everything", |_| ()).await;
    let mut runs = both(&homes).await;
    let other = 1 - fetcher(&homes);
    for home in &homes {
        home.change(TEA, |room| room.visible = Some("joined"));
        home.sync(&[(TEA, 0, false)]);
    }
    homes[other].asked_for(3).await;
    assert_eq!(homes[other].asked(), all());
    for run in &mut runs {
        run.found("tea", 250).await;
    }
    for run in runs {
        run.stop().await;
    }
}

/// The one that wants more fetches it, and the one that wants less finds no
/// less for it.
#[tokio::test(flavor = "multi_thread")]
async fn the_one_that_reaches_further_back_fetches() {
    let homes = two("90-days", "everything", |_| ()).await;
    let runs = both(&homes).await;
    assert_eq!(fetcher(&homes), 1);
    for mut run in runs {
        assert_eq!(run.find("tea").await, (250, 0));
        run.stop().await;
    }
}

/// Who ignores somebody that the other doesn't fetches nothing for both, as
/// its homeserver leaves them out, and does not find what they said.
#[tokio::test(flavor = "multi_thread")]
async fn the_one_that_ignores_somebody_does_not_fetch_for_both() {
    let homes = two("everything", "everything", |room| {
        for event in &mut room.events[..100] {
            event["sender"] = json!(DAVE);
        }
    })
    .await;
    homes[0].ignores(DAVE);
    let [mut first, mut second] = both(&homes).await;
    assert_eq!(fetcher(&homes), 1);
    assert_eq!(second.find("tea").await, (250, 0));
    assert_eq!(first.find("tea").await, (150, 0));
    first.stop().await;
    second.stop().await;
}

/// What the account knows to be deleted it does not find in the other's index
/// either, where that is not known yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_deleted_since_is_not_found_in_the_other_index() {
    let homes = two("everything", "everything", |_| ()).await;
    let mut runs = both(&homes).await;
    let other = 1 - fetcher(&homes);
    assert_eq!(runs[other].find("tea 17").await, (13, 0));
    homes[other].change(TEA, |room| {
        let gone = room.events[170]["event_id"].clone();
        let mut event = message(TEA, 251, now_ms(), "");
        event["type"] = json!("m.room.redaction");
        event["content"] = json!({ "redacts": gone });
        room.events.push(event);
    });
    homes[other].sync(&[(TEA, 1, false)]);
    runs[other].found("tea 17", 12).await;
    assert_eq!(runs[1 - other].find("tea 17").await, (13, 0));
    for run in runs {
        run.stop().await;
    }
}

/// Nor is the text of an edit that the account knows to be deleted, where the
/// other index has it still.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_deleted_since_is_not_found_in_the_other_index() {
    let homes = two("everything", "everything", |_| ()).await;
    let mut runs = both(&homes).await;
    let other = 1 - fetcher(&homes);
    for home in &homes {
        home.change(TEA, |room| {
            let mut event = message(TEA, 251, now_ms(), "* oolong");
            event["content"]["m.new_content"] = json!({ "msgtype": "m.text", "body": "oolong" });
            event["content"]["m.relates_to"] =
                json!({ "rel_type": "m.replace", "event_id": room.events[170]["event_id"] });
            room.events.push(event);
        });
        home.sync(&[(TEA, 1, false)]);
    }
    // One of them has the edit alone, and the other index the message too.
    for run in &mut runs {
        run.found("oolong", 1).await;
    }
    homes[other].change(TEA, |room| {
        let mut event = message(TEA, 252, now_ms(), "");
        event["type"] = json!("m.room.redaction");
        event["content"] = json!({ "redacts": room.events[250]["event_id"] });
        room.events.push(event);
    });
    homes[other].sync(&[(TEA, 1, false)]);
    runs[other].found("oolong", 0).await;
    assert_eq!(runs[1 - other].find("oolong").await, (1, 0));
    for run in runs {
        run.stop().await;
    }
}

/// One whose fetching was cancelled leaves the room to the other, though its
/// setting was never saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_account_keeps_nothing_for_others() {
    let homes = two("everything", "90-days", |room| room.slow = true).await;
    let mut first = homes[0].start().await;
    first.until(HistoryStands::Fetches).await;
    let mut second = homes[1].start().await;
    homes[0].asked_for(1).await;
    first.say(Command::History(HistoryCommand::Cancel));
    first.until(HistoryStands::Done).await;
    whole(&mut second).await;
    assert_eq!(homes[1].asked(), all());
    assert_eq!(homes[0].asked().len(), 1);
    first.stop().await;
    second.stop().await;
}

/// While the one that fetched does not run, the other finds what it has
/// itself, and says since when. Once that one is not to run any more, the
/// other fetches everything.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_is_left_alone_fetches_by_itself() {
    let homes = two("everything", "everything", |_| ()).await;
    let runs = both(&homes).await;
    let one = fetcher(&homes);
    let mut other = None;
    for (at, run) in runs.into_iter().enumerate() {
        if at == one {
            run.stop().await;
        } else {
            other = Some(run);
        }
    }
    let mut run = other.expect("one is left");
    assert_eq!(run.find("tea").await, (5, 0));
    assert!(run.here().0 > 0, "not all of it is here");
    assert_eq!(homes[1 - one].asked(), []);

    let written = homes[one].book.set_enabled(homes[one].acct, false);
    assert!(written.expect("the account is known"));
    run.say(Command::RefreshRoomSettings);
    run.found("tea", 250).await;
    assert_eq!(homes[1 - one].asked(), all());
    assert_eq!(run.here(), (0, 0, 0));
    run.stop().await;
}

/// A homeserver that refuses the room to one of them does not keep the other
/// from it.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_refused_to_one_is_fetched_by_the_other() {
    for refused in 0..2 {
        let homes = two("everything", "everything", |_| ()).await;
        homes[refused].change(TEA, |room| room.refuses = Some(403));
        let mut runs = homes.each_ref().map(|_| None);
        for (home, run) in homes.iter().zip(&mut runs) {
            *run = Some(home.start().await);
        }
        for run in runs.iter_mut().flatten() {
            run.found("tea", 250).await;
        }
        assert_eq!(homes[1 - refused].asked(), all());
        assert!(homes[refused].asked().len() <= 1);
        for run in runs.into_iter().flatten() {
            run.stop().await;
        }
    }
}
