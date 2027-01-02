// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Looking through the rooms that were not checked further back, as a task
//! (D1244): one room at a time, one account after another, and what a pause,
//! a cancel, a failure, and an account that stops or starts again do to it.

use std::sync::{Arc, PoisonError};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState};
use kyubi_matrix::account::look::{LookEnd, LookEvent, LookFurther};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::key_pool::FAN_OUT_MAX_GAP_MS;

use super::tabs::numbers;
use super::{
    Late, Level, LevelFrom, NOON, RoomLevel, Workspace, act, list, message, room, rows, status,
    task_actions, tasks, tell, wait, workspace_of,
};
use crate::notify::actions::{CheckRooms, LookFurther as LookIn, OpenInbox};

/// What a room's look answers.
const THROUGH: LookEnd = LookEnd {
    further: false,
    failed: false,
};

/// What `late` was asked to look through since the last time.
fn asked(late: &Late) -> Vec<LookFurther> {
    std::mem::take(&mut *late.looks.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The one room that `late` was asked about.
fn one(late: &Late) -> LookFurther {
    let [look] = <[LookFurther; 1]>::try_from(asked(late)).expect("one room at a time");
    look
}

fn answer(cx: &mut VisualTestContext, look: LookFurther, end: LookEnd) {
    let done = look.done.expect("somebody waits");
    done.send(end).expect("somebody listens");
    cx.run_until_parked();
}

/// A window whose accounts have `counts` rooms each that were not looked
/// through to their start, with the inbox open.
fn unchecked<'a>(
    cx: &'a mut TestAppContext,
    counts: &[u64],
) -> (Entity<Workspace>, Vec<Arc<Late>>, &'a mut VisualTestContext) {
    let late: Vec<Arc<Late>> = counts.iter().map(|_| Late::new()).collect();
    let handles = late
        .iter()
        .map(|one| Arc::<Late>::clone(one) as Arc<dyn AccountHandle>);
    let (workspace, cx) = workspace_of(cx, handles.collect());
    act(cx, OpenInbox);
    for (account, count) in counts.iter().enumerate() {
        let rooms = (1..=*count).map(|key| room(key, "garden", 0, 0)).collect();
        list(&workspace, cx, account, rooms);
        for key in 1..=*count {
            let looked = LookEvent::Looked {
                room: RoomKey(key),
                further: Some(NOON),
            };
            tell(&workspace, cx, account, AccountEvent::Looks(looked));
        }
    }
    (workspace, late, cx)
}

/// One room after another is asked for, and the next account only after a gap.
/// A room that fails is left and can be tried again.
#[gpui::test]
fn they_go_one_after_another(cx: &mut TestAppContext) {
    let (workspace, late, cx) = unchecked(cx, &[2, 2]);
    assert_eq!(
        rows(&workspace, cx),
        ["4 rooms were not checked further back"]
    );
    act(cx, CheckRooms);
    assert_eq!(rows(&workspace, cx), ["Looking further back\u{2026}"]);
    assert!(
        late.iter().all(|late| asked(late).is_empty()),
        "a gap is first"
    );
    act(cx, CheckRooms);
    assert!(status(&workspace, cx).is_some_and(|said| said.starts_with("Refused")));
    wait(cx, FAN_OUT_MAX_GAP_MS);
    let first = late
        .iter()
        .position(|late| {
            !late
                .looks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        })
        .expect("one has its turn");
    let (now, then) = (&late[first], &late[1 - first]);
    let look = one(now);
    answer(cx, look, THROUGH);
    let look = one(now);
    wait(cx, 3 * FAN_OUT_MAX_GAP_MS);
    assert!(asked(then).is_empty(), "the other waits for the first");
    let failed = LookEnd {
        further: true,
        failed: true,
    };
    answer(cx, look, failed);
    assert!(asked(then).is_empty(), "and for its gap");
    wait(cx, FAN_OUT_MAX_GAP_MS);
    for _ in 0..2 {
        let look = one(then);
        answer(cx, look, THROUGH);
    }
    assert_eq!(tasks(&workspace, cx), ["missed: 3, 1, 0 of 4"]);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("1 room could not be looked through")
    );
}

/// A pause holds it before the next room. A cancel lets go of the room that is
/// asked for, so that an account which could not take it up asks for nothing,
/// and another look can begin.
#[gpui::test]
fn it_can_be_paused_and_cancelled(cx: &mut TestAppContext) {
    let (workspace, late, cx) = unchecked(cx, &[3]);
    act(cx, CheckRooms);
    let look = one(&late[0]);
    act(cx, task_actions::Open);
    act(cx, task_actions::TogglePause::default());
    answer(cx, look, THROUGH);
    assert!(asked(&late[0]).is_empty(), "it is paused");
    act(cx, task_actions::TogglePause::default());
    let look = one(&late[0]);
    act(cx, task_actions::Cancel::default());
    assert!(look.done.expect("somebody waited").is_closed());
    assert!(asked(&late[0]).is_empty());
    assert_eq!(tasks(&workspace, cx), ["cancelled: 1, 0, 2 of 3"]);
    act(cx, CheckRooms);
    assert_eq!(asked(&late[0]).len(), 1, "it can begin again");
}

/// What is left of an account that was started again meanwhile is not asked of
/// its next actor (D682).
#[gpui::test]
fn an_account_that_starts_again_is_asked_for_nothing(cx: &mut TestAppContext) {
    let (workspace, late, cx) = unchecked(cx, &[3]);
    act(cx, CheckRooms);
    let look = one(&late[0]);
    workspace.update(cx, |ws, cx| {
        ws.reroutes.next_run(0);
        ws.actor_gone(0, cx);
    });
    drop(look);
    cx.run_until_parked();
    assert!(asked(&late[0]).is_empty());
    assert_eq!(tasks(&workspace, cx), ["missed: 0, 3, 0 of 3"]);
}

/// A room's own line can be asked about again once the actor that was asked is
/// gone.
#[gpui::test]
fn a_room_is_not_looked_through_for_good(cx: &mut TestAppContext) {
    let (workspace, late, cx) = unchecked(cx, &[1]);
    list(&workspace, cx, 0, vec![room(1, "garden", 3, 0)]);
    let level = RoomLevel {
        level: Level::All,
        from: LevelFrom::Room,
    };
    let told = AccountEvent::Levels(vec![(RoomKey(1), level)]);
    tell(&workspace, cx, 0, told);
    let found = AccountEvent::Unread(Box::new(message(1, 10, "waited")));
    tell(&workspace, cx, 0, found);
    let (_, key) = numbers(&workspace, cx, (0, 1));
    let room = Some(key);
    act(cx, LookIn { room });
    let first = one(&late[0]);
    act(cx, LookIn { room });
    assert!(asked(&late[0]).is_empty(), "once");
    workspace.update(cx, |ws, cx| ws.actor_gone(0, cx));
    drop(first);
    act(cx, LookIn { room });
    assert_eq!(asked(&late[0]).len(), 1, "the next actor can be asked");
}

/// An account that the user paused is left out, and alone it refuses.
#[gpui::test]
fn a_paused_account_is_left_out(cx: &mut TestAppContext) {
    let (workspace, late, cx) = unchecked(cx, &[1, 1]);
    tell(&workspace, cx, 1, AccountEvent::State(AccountState::Paused));
    act(cx, CheckRooms);
    cx.run_until_parked();
    let look = one(&late[0]);
    answer(
        cx,
        look,
        LookEnd {
            further: true,
            ..THROUGH
        },
    );
    assert!(asked(&late[1]).is_empty());
    assert_eq!(tasks(&workspace, cx), Vec::<String>::new());
    tell(&workspace, cx, 0, AccountEvent::State(AccountState::Paused));
    act(cx, CheckRooms);
    assert!(status(&workspace, cx).is_some_and(|said| said.starts_with("Refused")));
    assert!(late.iter().all(|late| asked(late).is_empty()));
}
