// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Marking several rooms read, as a task
//! ([D431, D680, D1082](../../../../docs/architecture.md#decision-records)).
//!
//! The rooms may be of several accounts. Those follow one another by the
//! core's `fan_out_schedule`, from a fresh seed of the operating system's for
//! each: each starts once the one before is done and its own gap is over
//! (D11, TM-1 to TM-4). Every account chooses at once, in its own store, what
//! its receipts name, so that a message which arrives while others have their
//! turn, or while the task is paused, stays unread.
//!
//! The task is listed at once where the rooms are many, and else only once it
//! has gone on for a while (`marks_listed`, IB-41). It isn't kept for the next start, since what is unread is still
//! unread then.

use std::time::Duration;

use gpui::Context;
use kyubi_core::key_pool::AcctId;
use kyubi_core::tasks::Item;
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::mark_read::{Marked, NotRead};
use kyubi_matrix::account::moderation::stopper;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::steer::{Stop, Ways};
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use tokio::sync::{mpsc, oneshot};

use super::Workspace;
use super::acting::counted;
use super::inbox::Place;
use super::room_commands::Which;
use super::status::StatusLine;
use super::tasks::{About, RESTS, What, with_ways};

/// One account's part of the rooms.
struct Share {
    account: usize,
    rooms: Vec<RoomKey>,
    /// The place of its first room among the task's steps.
    first: usize,
    /// How long it waits once the account before it is done, in
    /// milliseconds, and what lets it start then. None where it is alone.
    turn: Option<(u32, oneshot::Sender<()>)>,
    answers: mpsc::UnboundedReceiver<Marked>,
}

/// Why no other rooms are marked read meanwhile.
pub(super) const UNDER_WAY: &str = "Refused: the rooms are being marked read";

/// Why a room of the task is still unread.
const fn why(not: NotRead) -> Option<&'static str> {
    match not {
        NotRead::Failed => Some("It could not be marked read"),
        NotRead::NoAnswer => Some("The homeserver gave no answer"),
        NotRead::NotAsked => Some("Not asked for: the homeserver gave no answer before"),
        NotRead::Stopped => None,
    }
}

impl Workspace {
    /// Marks rooms read, of one account or of several. The number of the task
    /// that does it; none where nothing was sent, which the status bar says
    /// then. An account no seed can be drawn for sends nothing, and there is
    /// one such task at a time, so that no two accounts send at once.
    pub(super) fn read_rooms(
        &mut self,
        rooms: Vec<Place>,
        cx: &mut Context<'_, Self>,
    ) -> Option<u64> {
        if self.tasks.marks_rooms() {
            self.status = Some(StatusLine::refused(UNDER_WAY));
            cx.notify();
            return None;
        }
        let mut accounts: Vec<(usize, Vec<RoomKey>)> = Vec::new();
        for (account, room) in rooms {
            match accounts.iter_mut().find(|(of, _)| *of == account) {
                Some((_, rooms)) => rooms.push(room),
                None => accounts.push((account, vec![room])),
            }
        }
        let (mut stopper, stop) = stopper();
        let mut shares: Vec<Share> = Vec::new();
        let alone = accounts.len() == 1;
        for (wait, account, rooms) in self.turns_of(
            accounts,
            "No randomness to space the accounts' receipts: some rooms stay unread",
        ) {
            let first = shares.iter().map(|share| share.rooms.len()).sum();
            let (go, turn) = oneshot::channel();
            let turn = (!alone).then_some(turn);
            let Some((rooms, answers)) =
                self.send_marks(account, rooms, turn, Some(stop.step(first)), cx)
            else {
                continue;
            };
            shares.push(Share {
                account,
                rooms,
                first,
                turn: (!alone).then_some((wait, go)),
                answers,
            });
        }
        if shares.is_empty() {
            return None;
        }
        let one = match shares.as_slice() {
            [share] => Some(share.account),
            _ => None,
        };
        let steps: Vec<About> = shares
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
        let ways = stopper.ways();
        let task = self.begin_task(one, What::Read, steps, Some(stopper), cx);
        Self::follow_marks(task, shares, ways, stop, cx);
        Some(task)
    }

    /// The accounts with their work, in the order they go in, each with its
    /// wait after the one before. One no seed can be drawn for is left out,
    /// and the status bar says `without`.
    pub(super) fn turns_of<R>(
        &mut self,
        accounts: Vec<(usize, Vec<R>)>,
        without: &'static str,
    ) -> Vec<(u32, usize, Vec<R>)> {
        if accounts.len() < 2 {
            let alone = accounts.into_iter();
            return alone.map(|(account, rooms)| (0, account, rooms)).collect();
        }
        let mut draws = Vec::new();
        let mut waiting = Vec::new();
        for (account, rooms) in accounts {
            let raw = self.accounts.get(account).map(|m| m.acct.as_u128());
            let seed = kyubi_matrix::storage::keys::random_seed();
            let (Some(raw), Ok(seed)) = (raw, seed) else {
                self.status = Some(StatusLine::failed(without));
                continue;
            };
            draws.push(Draw {
                account: AcctId::new(raw),
                seed,
            });
            waiting.push((raw, account, rooms));
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        fan_out_schedule(&draws, bounds)
            .into_iter()
            .filter_map(|step| {
                let at = waiting
                    .iter()
                    .position(|(raw, ..)| *raw == step.account.raw())?;
                let (_, account, rooms) = waiting.swap_remove(at);
                Some((step.wait, account, rooms))
            })
            .collect()
    }

    /// Lets the accounts send one after another, and takes their answers.
    fn follow_marks(
        task: u64,
        shares: Vec<Share>,
        mut ways: Option<Ways>,
        mut stop: Stop,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let all: usize = shares.iter().map(|share| share.rooms.len()).sum();
            let mut done = 0;
            for mut share in shares {
                let account = share.account;
                if let Some((wait, go)) = share.turn.take() {
                    let gap = Duration::from_millis(u64::from(wait));
                    cx.background_executor().timer(gap).await;
                    let goes = stop.may_go().await;
                    let stays = this.update(cx, |ws, _| {
                        ws.accounts.get(account).is_some_and(|m| !m.removed)
                    });
                    match stays {
                        // The window is gone: what waits is called off.
                        Err(_) => return,
                        // Untold, the account answers that it was called off.
                        Ok(stays) if !goes || !stays => drop(go),
                        Ok(_) => drop(go.send(())),
                    }
                }
                loop {
                    let next = match &mut ways {
                        Some(ways) => {
                            with_ways(ways, share.answers.recv(), |new| {
                                let _told = this.update(cx, |ws, cx| ws.task_ways(task, &new, cx));
                            })
                            .await
                        }
                        None => share.answers.recv().await,
                    };
                    let Some(marked) = next else {
                        break;
                    };
                    done += usize::from(marked.read.is_ok());
                    let at = share.rooms.iter().position(|room| *room == marked.room);
                    let _told = this.update(cx, |ws, cx| {
                        ws.room_marked(account, &marked, cx);
                        if let Some(at) = at {
                            ws.mark_heard(task, share.first + at, marked.read.err(), cx);
                        }
                    });
                }
                // An actor that stopped answers nothing more.
                let _told = this.update(cx, |ws, cx| {
                    for (at, room) in share.rooms.iter().enumerate() {
                        if ws.inbox.marks_end((account, *room)) {
                            let not = Some(NotRead::Failed);
                            ws.mark_heard(task, share.first + at, not, cx);
                        }
                    }
                });
            }
            let _told = this.update(cx, |ws, cx| {
                ws.task_gone(task, cx);
                if done == all {
                    let rooms = counted(all, "room", "rooms");
                    ws.notice = Some(format!("Marked {rooms} read").into());
                } else if stop.asked() {
                    let rooms = counted(all, "room", "rooms");
                    ws.notice = Some(format!("Marked {done} of {rooms} read").into());
                } else {
                    let rooms = counted(all - done, "room", "rooms");
                    let said = format!("{rooms} could not be marked read");
                    ws.status = Some(StatusLine::failed(said));
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// What became of the room at `at` of task `task`.
    fn mark_heard(
        &mut self,
        task: u64,
        at: usize,
        not: Option<NotRead>,
        cx: &mut Context<'_, Self>,
    ) {
        let item = match not {
            None => Item::Done,
            Some(NotRead::NoAnswer) => Item::Unclear,
            Some(NotRead::Failed | NotRead::NotAsked) => Item::Failed,
            Some(NotRead::Stopped) => Item::NotSent,
        };
        let why = not.and_then(why).map(ToOwned::to_owned);
        self.task_heard(task, at, item, why, cx);
    }

    /// Marks those of `rooms` read that task `task` left unread and that
    /// still are. That takes the task's place.
    pub(super) fn read_the_rest(&mut self, task: u64, rooms: &[Place], cx: &mut Context<'_, Self>) {
        if rooms.iter().any(|(account, _)| self.rests(*account)) {
            self.status = Some(StatusLine::refused(RESTS));
            cx.notify();
            return;
        }
        let unread = self.unread_among(rooms);
        if unread.is_empty() {
            self.drop_task(task, cx);
            self.notice = Some("Those rooms have been read since".into());
            cx.notify();
        } else if self.read_rooms(unread, cx).is_some() {
            self.drop_task(task, cx);
        }
    }
}
