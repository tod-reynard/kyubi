// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Looking further back in all rooms that were not looked through, as a task
//! ([D434, D1244](../../../../docs/architecture.md#decision-records);
//! [verification.md §110](../../../../docs/verification.md#110-the-inbox),
//! IB-44).
//!
//! An account looks through one room after another, each as far as the user
//! could ask for it on its own row (`kyubi_matrix::account::look`): the
//! request that scrolling up makes, to the account's own homeserver. The next
//! one is asked for once the one before has ended, so that the task can pause
//! and stop between any two. The rooms may be of several accounts. Those
//! follow one another as they do for marking rooms read (`read_rooms.rs`,
//! D11).
//!
//! It isn't kept for the next start, which looks through rooms itself.

use std::time::Duration;

use gpui::{
    AnyElement, AsyncApp, Context, IntoElement as _, ParentElement as _, Styled as _, WeakEntity,
    div,
};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::look::LookEnd;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::steer::Stop;
use tokio::sync::oneshot;

use super::Workspace;
use super::acting::counted;
use super::inbox::{Line, Place};
use super::room_commands::Which;
use super::status::StatusLine;
use super::tasks::job::{Doing, Job, Ready};
use super::tasks::{About, RESTS, What};
use crate::assets::{Icon, icon};
use crate::notify::actions::{CheckRooms, RowArg, Select};
use crate::theme::scaled;

/// Why no other rooms are looked through meanwhile.
const UNDER_WAY: &str = "Refused: rooms are being looked through";

/// What the line of the rooms that were not looked through says.
pub(super) fn unchecked_words(count: usize, checking: bool) -> String {
    if checking {
        return "Looking further back\u{2026}".to_owned();
    }
    let were = if count == 1 { "was" } else { "were" };
    format!(
        "{} {were} not checked further back",
        counted(count, "room", "rooms")
    )
}

/// How the look through one room ended.
#[derive(Clone, Copy)]
enum Ended {
    Looked(LookEnd),
    /// The account stopped before.
    Gone,
    /// It was not asked for, or nobody waits for it any more.
    NotAsked,
}

/// One account's part of the rooms.
struct Share {
    account: usize,
    /// Which of its actors is asked: what is left is not asked of the next
    /// (D682).
    run: u64,
    rooms: Vec<RoomKey>,
    /// How long it waits once the account before it is done, in milliseconds.
    /// None where it is alone.
    wait: Option<u32>,
}

/// How many rooms were looked through, and in how many of them older messages
/// may still be unread.
#[derive(Default)]
struct Ends {
    done: usize,
    further: usize,
}

impl Workspace {
    /// Whether the inbox names rooms to look through, and none are.
    pub(super) fn can_check_rooms(&self) -> bool {
        !self.inbox.unchecked.is_empty() && !self.tasks.checks_rooms()
    }

    /// `notifications::CheckRooms`: looks further back in the rooms that the
    /// last line of the inbox is about.
    pub(super) fn look_through_rooms(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_inbox();
        if self.inbox.unchecked.is_empty() {
            self.refuse_in_inbox("Refused: the inbox names no rooms to look through", cx);
            return;
        }
        // An account that the user paused keeps its rooms on the line.
        let mut rooms = self.inbox.unchecked.clone();
        rooms.retain(|(account, _)| !self.rests(*account));
        if rooms.is_empty() {
            self.refuse_in_inbox(RESTS, cx);
            return;
        }
        self.status = None;
        let _task = self.look_through(rooms, cx);
    }

    /// Looks further back in `rooms`, of one account or of several. The
    /// number of the task that does it; none where it was refused, which the
    /// status bar says then. There is one such task at a time, so that no two
    /// accounts ask at once.
    fn look_through(&mut self, rooms: Vec<Place>, cx: &mut Context<'_, Self>) -> Option<u64> {
        if self.tasks.checks_rooms() {
            self.refuse_in_inbox(UNDER_WAY, cx);
            return None;
        }
        let mut accounts: Vec<(usize, Vec<RoomKey>)> = Vec::new();
        for (account, room) in rooms {
            match accounts.iter_mut().find(|(of, _)| *of == account) {
                Some((_, rooms)) => rooms.push(room),
                None => accounts.push((account, vec![room])),
            }
        }
        let alone = accounts.len() == 1;
        let shares: Vec<Share> = self
            .turns_of(
                accounts,
                "No randomness to space the accounts' requests: some rooms are left out",
            )
            .into_iter()
            .map(|(wait, account, rooms)| Share {
                account,
                run: self.reroutes.run_of(account),
                rooms,
                wait: (!alone).then_some(wait),
            })
            .collect();
        let one = match shares.as_slice() {
            [] => return None,
            [share] => Some(share.account),
            _ => None,
        };
        let steps = shares
            .iter()
            .flat_map(|share| share.rooms.iter().map(|room| (share.account, *room)))
            .map(|(account, room)| match one {
                Some(_) => About::Room(Which::Room(room)),
                None => About::Sent {
                    account,
                    room,
                    name: self.inbox_entry((account, room)).map_or_else(
                        || "A room without a name".to_owned(),
                        |entry| entry.name.clone(),
                    ),
                },
            })
            .collect();
        let (ready, stop) = Ready::new();
        let job = Job {
            account: one,
            what: What::Look,
            steps,
            ready,
        };
        let task = self.run_job(job, cx, async move |doing, this, cx| {
            Self::follow_looks(doing, this, shares, stop, cx).await;
        });
        self.inbox_is_stale();
        self.inbox_acted(cx);
        Some(task)
    }

    /// Asks for one room after another, and takes the answers.
    async fn follow_looks(
        doing: &mut Doing,
        this: WeakEntity<Self>,
        shares: Vec<Share>,
        mut stop: Stop,
        cx: &mut AsyncApp,
    ) {
        let all: usize = shares.iter().map(|share| share.rooms.len()).sum();
        let mut ends = Ends::default();
        let mut step = 0;
        for share in shares {
            if let Some(wait) = share.wait {
                let gap = Duration::from_millis(u64::from(wait));
                cx.background_executor().timer(gap).await;
            }
            for room in share.rooms {
                let at = (share.account, room);
                let end = if stop.may_go().await {
                    let (done, end) = oneshot::channel();
                    let asked = this.update(cx, |ws, cx| {
                        let same = ws.reroutes.run_of(at.0) == share.run;
                        let _asked = same && ws.ask_to_look(at, Some(done));
                        ws.inbox_acted(cx);
                    });
                    if asked.is_err() {
                        // The window is gone.
                        return;
                    }
                    // Who cancels waits no longer: the account may not be
                    // connected, and sees that nobody listens.
                    let answer = async {
                        tokio::select! {
                            biased;
                            end = end => end.map_or(Ended::Gone, Ended::Looked),
                            () = stop.ended() => Ended::NotAsked,
                        }
                    };
                    doing.wait(answer, cx).await
                } else {
                    Ended::NotAsked
                };
                let _told = this.update(cx, |ws, cx| ws.look_ended(doing, step, at, end, cx));
                if let Ended::Looked(LookEnd {
                    further,
                    failed: false,
                }) = end
                {
                    ends.done += 1;
                    ends.further += usize::from(further);
                }
                step += 1;
            }
        }
        let _told = this.update(cx, |ws, cx| {
            doing.over(ws, cx);
            ws.say_looked(&ends, all, stop.asked());
            ws.inbox_is_stale();
            ws.inbox_acted(cx);
        });
    }

    /// What became of the room at `step` of the task `doing`.
    fn look_ended(
        &mut self,
        doing: &Doing,
        step: usize,
        at: Place,
        end: Ended,
        cx: &mut Context<'_, Self>,
    ) {
        let (item, why) = match end {
            Ended::NotAsked => {
                self.look_given_up(at);
                (Item::NotSent, None)
            }
            Ended::Gone => {
                self.look_given_up(at);
                (Item::Failed, Some("The account has stopped"))
            }
            Ended::Looked(LookEnd { failed: true, .. }) => {
                (Item::Failed, Some("Its older messages could not be loaded"))
            }
            Ended::Looked(LookEnd { failed: false, .. }) => (Item::Done, None),
        };
        doing.heard(self, step, (item, why.map(ToOwned::to_owned)), cx);
        self.inbox_acted(cx);
    }

    /// Says how looking through `all` rooms ended.
    fn say_looked(&mut self, ends: &Ends, all: usize, stopped: bool) {
        let rooms = counted(all, "room", "rooms");
        if ends.done < all && !stopped {
            let left = counted(all - ends.done, "room", "rooms");
            self.status = Some(StatusLine::failed(format!(
                "{left} could not be looked through"
            )));
            return;
        }
        let said = if ends.done == all {
            format!("Looked further back in {rooms}")
        } else {
            format!("Looked further back in {} of {rooms}", ends.done)
        };
        let said = match ends.further {
            0 => said,
            more => format!("{said}. In {more} unread messages may be older still"),
        };
        self.notice = Some(said.into());
    }

    /// Looks through those of `rooms` that task `task` left and that were not
    /// looked through since. That takes the task's place.
    pub(super) fn look_through_the_rest(
        &mut self,
        task: u64,
        rooms: &[Place],
        cx: &mut Context<'_, Self>,
    ) {
        if rooms.iter().any(|(account, _)| self.rests(*account)) {
            self.status = Some(StatusLine::refused(RESTS));
            cx.notify();
            return;
        }
        let left = self.inbox.short_of(rooms);
        if left.is_empty() {
            self.drop_task(task, cx);
            self.notice = Some("Those rooms have been looked through since".into());
            cx.notify();
        } else if self.look_through(left, cx).is_some() {
            self.drop_task(task, cx);
        }
    }

    /// What the line of these rooms says to a screen reader, and what it
    /// draws.
    pub(super) fn unchecked_row(&self, p: u64, line: Line) -> Option<(String, Vec<AnyElement>)> {
        let Line::Unchecked { count, checking } = line else {
            return None;
        };
        let t = &self.tokens;
        let words = unchecked_words(count, checking);
        let mut body = vec![
            icon(Icon::Clock, 12.)
                .flex_none()
                .text_color(t.text_muted)
                .into_any_element(),
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .child(words.clone())
                .into_any_element(),
        ];
        if !checking {
            let select = Select {
                row: Some(RowArg::Unchecked),
                ..Select::default()
            };
            body.push(self.inbox_row_button(
                p,
                format!("kyubi.panel.notifications.{p}.unchecked.check"),
                if count == 1 { "Check it" } else { "Check them" },
                select,
                Box::new(CheckRooms),
            ));
        }
        Some((words, body))
    }
}
