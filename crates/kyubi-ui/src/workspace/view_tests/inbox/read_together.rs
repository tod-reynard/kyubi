// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! One message that several accounts have (D1249): what is handed to whom,
//! what its entry shows and does, and that reading it takes its notification
//! off the desktop.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::TestAppContext;
use kyubi_core::quiet::Mute;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::notify::ReadPart;
use kyubi_matrix::account::quiet::Mutes;
use kyubi_matrix::account::read_together::ReadThere;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_matrix::storage::{AcctId, Added, NetworkPolicy};

use super::super::super::AccountStart;
use super::super::super::inbox::Line;
use super::{
    NOON, accounts, act, arrive, inbox, list, message, room, rows, shown, status, tell,
    workspace_of,
};
use crate::notify::actions::{MarkRead, MarkReadAlone, OpenAs, OpenInbox, SelectFirst, SelectLast};

/// An account that keeps how long each receipt is to wait.
struct Told {
    acct: AcctId,
    waits: Mutex<Vec<Duration>>,
}

impl Told {
    fn new() -> Self {
        Self {
            acct: AcctId::new_random(),
            waits: Mutex::default(),
        }
    }

    fn waits(&self) -> Vec<Duration> {
        let waits = self.waits.lock().unwrap_or_else(PoisonError::into_inner);
        waits.clone()
    }
}

impl AccountHandle for Told {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::ReadElsewhere(read) = command {
            let mut waits = self.waits.lock().unwrap_or_else(PoisonError::into_inner);
            waits.push(read.wait);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// What one account has read goes to each of the others once and not back to
/// it, and no two of them wait as long.
#[gpui::test]
fn the_others_are_told_one_after_another(cx: &mut TestAppContext) {
    let told: Vec<Arc<Told>> = (0..3).map(|_| Arc::new(Told::new())).collect();
    let handles = told
        .iter()
        .map(|one| Arc::<Told>::clone(one) as Arc<dyn AccountHandle>);
    let (workspace, cx) = workspace_of(cx, handles.collect());
    tell(
        &workspace,
        cx,
        1,
        AccountEvent::ReadThere(ReadThere::of_nothing()),
    );
    let waits: Vec<Vec<Duration>> = told.iter().map(|one| one.waits()).collect();
    let [first, reader, third] = <[Vec<Duration>; 3]>::try_from(waits).expect("three");
    assert_eq!(reader, Vec::<Duration>::new());
    let mut both = [first, third].concat();
    both.sort_unstable();
    let [sooner, later] = <[Duration; 2]>::try_from(both).expect("each is told once");
    let gap = |ms: u32| Duration::from_millis(u64::from(ms));
    let apart = later.checked_sub(sooner).expect("they are sorted");
    for wait in [sooner, apart] {
        assert!((gap(FAN_OUT_MIN_GAP_MS)..=gap(FAN_OUT_MAX_GAP_MS)).contains(&wait));
    }

    // One that is added later is told what was read before it came.
    let late = Arc::new(Told::new());
    let start = AccountStart {
        acct: late.acct,
        user_id: None,
        handle: Arc::<Told>::clone(&late),
        added: Added {
            label: "Account 4".to_owned(),
            order: 4,
        },
        profile: "default".to_owned(),
        homeserver: "https://example.org".to_owned(),
        network: NetworkPolicy::Direct,
        state: AccountState::Starting,
    };
    workspace.update(cx, |ws, cx| ws.account_started(start, cx));
    assert_eq!(late.waits().len(), 1);
}

/// An entry says who else has its message and opens it there, by the key and
/// by the account's number. One that nobody else has does not.
#[gpui::test]
fn an_entry_opens_in_each_account_that_has_it(cx: &mut TestAppContext) {
    let (handles, _) = accounts(3);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    for account in 0..3 {
        list(&workspace, cx, account, vec![room(1, "general", 1, 0)]);
    }
    for account in [0, 2] {
        arrive(&workspace, cx, account, message(1, 10, "for both"));
    }
    assert_eq!(rows(&workspace, cx), ["1 room general", "  for both"]);
    act(cx, SelectLast);
    let others = workspace.read_with(cx, |ws, _| {
        let line = ws.inbox.lines.last().copied().expect("a row");
        ws.others_of(line)
    });
    assert_eq!(others, [(2, RoomKey(1))]);
    act(cx, OpenAs { account: Some(2) });
    assert_eq!(shown(&workspace, cx), None);
    assert!(status(&workspace, cx).is_some_and(|said| said.starts_with("Refused")));
    cx.simulate_keystrokes("w");
    cx.run_until_parked();
    assert_eq!(shown(&workspace, cx), Some((2, 1)));

    act(cx, OpenInbox);
    arrive(&workspace, cx, 1, message(2, 11, "for one"));
    list(&workspace, cx, 1, vec![room(2, "garden", 1, 0)]);
    act(cx, SelectFirst);
    act(cx, OpenAs::default());
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: no other account has this message")
    );
}

/// "Mark read for this account only" asks the same account as "Mark read",
/// and says so.
#[gpui::test]
fn a_room_is_marked_read_for_one_account(cx: &mut TestAppContext) {
    let (handles, marks) = accounts(2);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    for account in [0, 1] {
        let rooms = vec![room(1, "general", 1, 0), room(2, "garden", 1, 0)];
        list(&workspace, cx, account, rooms);
        for (of, id) in [(1, 10), (2, 11)] {
            arrive(&workspace, cx, account, message(of, id, "for both"));
        }
    }
    act(cx, SelectFirst);
    act(cx, MarkReadAlone::default());
    act(cx, SelectLast);
    act(cx, MarkRead::default());
    let asked = |of: usize| -> Vec<bool> {
        let marks = marks[of].lock().unwrap_or_else(PoisonError::into_inner);
        marks.iter().map(|mark| mark.alone).collect()
    };
    assert_eq!(asked(0), [true, false]);
    assert_eq!(asked(1), Vec::<bool>::new());
}

/// A message that is read, or deleted, takes its notification off the desktop;
/// the others stay.
#[gpui::test]
fn what_is_read_leaves_the_desktop(cx: &mut TestAppContext) {
    let (handles, _) = accounts(1);
    let (workspace, cx) = workspace_of(cx, handles);
    list(&workspace, cx, 0, vec![room(1, "general", 3, 0)]);
    for id in [10, 11, 12] {
        let mut facts = message(1, id, "here");
        facts.settings.enabled = true;
        arrive(&workspace, cx, 0, facts);
    }
    let standing =
        |cx: &mut gpui::VisualTestContext| workspace.read_with(cx, |ws, _| ws.notifier.standing());
    assert_eq!(standing(cx), 3);
    let read = AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Main,
        at: NOON + 10,
    };
    tell(&workspace, cx, 0, read);
    assert_eq!(standing(cx), 2);
    let deleted = message(1, 12, "here").event;
    tell(&workspace, cx, 0, AccountEvent::Deleted(deleted));
    assert_eq!(standing(cx), 1);
    act(cx, OpenInbox);
    assert_eq!(inbox(&workspace, cx).waiting, 1);
}

/// What one account has read goes under one that shows it. A muted account
/// shows nothing in the inbox, so it is passed over, and what was listed under
/// it goes under another.
#[gpui::test]
fn a_muted_account_hides_nothing_of_another(cx: &mut TestAppContext) {
    let (handles, _) = accounts(3);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    let mute = |cx: &mut gpui::VisualTestContext, account, mute| {
        let mutes = Mutes {
            account: mute,
            rooms: Vec::new(),
        };
        tell(&workspace, cx, account, AccountEvent::Mutes(mutes));
    };
    for account in 0..3 {
        list(&workspace, cx, account, vec![room(1, "general", 1, 0)]);
        arrive(&workspace, cx, account, message(1, 10, "for all"));
    }
    mute(cx, 1, Some(Mute::Always));
    let read = AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Main,
        at: NOON + 10,
    };
    tell(&workspace, cx, 0, read);
    assert_eq!(rows(&workspace, cx), ["3 room general", "  for all"]);
    mute(cx, 1, None);
    mute(cx, 2, Some(Mute::Always));
    assert_eq!(rows(&workspace, cx), ["2 room general", "  for all"]);
    mute(cx, 1, Some(Mute::Always));
    assert_eq!(rows(&workspace, cx), Vec::<String>::new());
}

/// What one account has read, and another has not, is listed under the other,
/// which counts it in its numbers, and is gone once that has read it too.
#[gpui::test]
fn what_another_account_has_not_read_stays_listed(cx: &mut TestAppContext) {
    let (handles, _) = accounts(3);
    let (workspace, cx) = workspace_of(cx, handles);
    act(cx, OpenInbox);
    for account in 0..3 {
        list(&workspace, cx, account, vec![room(1, "general", 1, 0)]);
        arrive(&workspace, cx, account, message(1, 10, "for all"));
    }
    let under = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| {
            let messages = ws.inbox.lines.iter().filter_map(|line| match line {
                Line::Note { at, read, .. } => Some((at.0, *read)),
                _ => None,
            });
            messages.collect::<Vec<_>>()
        })
    };
    assert_eq!(under(cx), [(0, false)]);
    let read = || AccountEvent::ReadUpTo {
        room: RoomKey(1),
        part: ReadPart::Main,
        at: NOON + 10,
    };
    tell(&workspace, cx, 0, read());
    assert_eq!(under(cx), [(1, false)]);
    assert_eq!(inbox(&workspace, cx).waiting, 1);
    tell(&workspace, cx, 2, read());
    assert_eq!(under(cx), [(1, false)]);
    tell(&workspace, cx, 1, read());
    assert_eq!(under(cx), []);
    assert_eq!(inbox(&workspace, cx).waiting, 0);
}
