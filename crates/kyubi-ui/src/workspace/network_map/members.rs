// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fetching the member lists that the network map lacks, as a task
//! ([D1071, D1270](../../../../../docs/architecture.md#decision-records)).
//!
//! The map only starts it: what it is, how far it is, its pause and its end
//! are the task's (`super::super::tasks`), which goes on when the map is
//! closed or another profile is shown. It ends when the user cancels it, when
//! an account of it is removed, and with the profile's connections.
//!
//! The rooms may be of several accounts. Each room's list is fetched through
//! one of them, and the accounts follow one another as they do when rooms are
//! marked read (`super::super::read_rooms`, D11): each starts once the one
//! before is done and its own gap is over. The core says which lists and
//! through whom (`kyubi_core::member_lists`).

use std::time::Duration;

use gpui::Context;
use kyubi_core::gate::SyncPhase;
use kyubi_core::member_lists::{Coverage, Holder, Reach, Room, of_room, to_fetch};
use kyubi_core::reruns::Told;
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::stopper;
use kyubi_matrix::account::network_members::{FetchMembers, Fetched, NotFetched};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::steer::{Stop, Ways};
use tokio::sync::{mpsc, oneshot};

use super::super::Workspace;
use super::super::acting::counted;
use super::super::status::StatusLine;
use super::super::tasks::{About, RESTS, What, with_ways};
use super::RoomMeta;

/// Why no other lists are fetched meanwhile.
const UNDER_WAY: &str = "Refused: member lists are being fetched already";

/// After how many lists the map reads the account again.
const READ_AFTER: usize = 5;

/// A room whose list is fetched, by the account it is fetched through.
pub(in crate::workspace) struct Wanted {
    pub(in crate::workspace) account: usize,
    pub(in crate::workspace) room: RoomKey,
    pub(in crate::workspace) name: String,
}

/// One account's part of the rooms.
struct Share {
    account: usize,
    rooms: Vec<RoomKey>,
    /// The place of its first room among the task's steps.
    first: usize,
    /// How long it waits once the account before it is done, in
    /// milliseconds, and what lets it start then. None where it is alone.
    turn: Option<(u32, oneshot::Sender<()>)>,
    answers: mpsc::UnboundedReceiver<Fetched>,
}

/// Why a room's list was not fetched.
const fn why(not: NotFetched) -> Option<&'static str> {
    match not {
        NotFetched::Failed => Some("The homeserver did not give it"),
        NotFetched::NoAnswer => Some("The homeserver gave no answer"),
        NotFetched::Unreached => Some("The homeserver could not be reached"),
        NotFetched::Left => Some("The account is not in this room any more"),
        NotFetched::Stopped => None,
    }
}

impl Workspace {
    /// How much of a room's list is held by the accounts that are shown, and
    /// the account it would be fetched through.
    fn network_list_of(&self, room: &RoomMeta) -> (Coverage, Option<usize>) {
        let filter = self.network_map.account_filter;
        let mut accounts: Vec<(usize, Coverage)> = room
            .lists
            .iter()
            .filter(|(account, _)| filter.is_none_or(|only| only == **account))
            .map(|(account, coverage)| (*account, *coverage))
            .collect();
        accounts.sort_unstable_by_key(|(account, _)| *account);
        let holders: Vec<Holder> = accounts
            .iter()
            .map(|(account, coverage)| Holder {
                coverage: *coverage,
                reach: self.network_reach(*account),
            })
            .collect();
        let held = of_room(&holders);
        let through = held.through.and_then(|at| accounts.get(at));
        (held.coverage, through.map(|(account, _)| *account))
    }

    /// How much of the list of the room `shared` the map holds.
    pub(super) fn network_room_coverage(&self, shared: u64) -> Coverage {
        let room = self.network_map.room_meta.get(&shared);
        room.map_or(Coverage::Partial, |room| self.network_list_of(room).0)
    }

    /// Whether account `index` can fetch a list.
    fn network_reach(&self, index: usize) -> Reach {
        let account = self.accounts.get(index);
        let Some(account) = account.filter(|account| !account.removed) else {
            return Reach::Never;
        };
        if self.rests.by_hand(index) {
            return Reach::Never;
        }
        match kyubi_core::account_state::sync_phase(account.state) {
            SyncPhase::Syncing => Reach::Now,
            SyncPhase::Starting | SyncPhase::Offline | SyncPhase::Error => Reach::Later,
            SyncPhase::TokenRejected | SyncPhase::Stopped => Reach::Never,
        }
    }

    /// Whether account `index` is connected, or will be by itself.
    fn network_account_runs(&self, index: usize) -> bool {
        self.network_reach(index) != Reach::Never
    }

    /// The rooms whose lists "Fetch members" fetches, in their order, each
    /// with the account it goes through.
    pub(super) fn network_lists_wanted(&self) -> Vec<(&RoomMeta, usize)> {
        let mut known: Vec<(&u64, &RoomMeta)> = self.network_map.room_meta.iter().collect();
        known.sort_unstable_by_key(|(shared, _)| **shared);
        let known: Vec<(&RoomMeta, (Coverage, Option<usize>))> = known
            .into_iter()
            .map(|(_, room)| (room, self.network_list_of(room)))
            .collect();
        let rooms: Vec<Room> = known
            .iter()
            .map(|(room, (coverage, through))| Room {
                coverage: *coverage,
                can: through.is_some(),
                members: room.members,
            })
            .collect();
        to_fetch(&rooms)
            .into_iter()
            .filter_map(|at| known.get(at))
            .filter_map(|(room, (_, through))| Some((*room, (*through)?)))
            .collect()
    }

    /// The words of the map's button that fetches them: what it does, and
    /// what it says. None where nothing is to be fetched.
    pub(super) fn network_fetch_words(&self) -> Option<(String, String)> {
        let wanted = self.network_lists_wanted();
        let (first, _) = wanted.first()?;
        let rooms = wanted.len();
        // They are all alike (ML-5).
        Some(if self.network_list_of(first).0 == Coverage::Outdated {
            (
                format!(
                    "Fetch the member lists of {} that changed again",
                    counted(rooms, "room", "rooms")
                ),
                format!("Update members ({rooms})"),
            )
        } else {
            (
                format!(
                    "Fetch the full member lists of {}",
                    counted(rooms, "room", "rooms")
                ),
                format!("Fetch members ({rooms})"),
            )
        })
    }

    /// `network_map::SyncMembers`.
    pub(super) fn fetch_network_members(&mut self, cx: &mut Context<'_, Self>) {
        if !self.may_fetch_network_members(cx) {
            return;
        }
        let wanted = self.network_lists_wanted().into_iter();
        let wanted: Vec<Wanted> = wanted
            .filter_map(|(room, through)| room.wanted(through))
            .collect();
        if !wanted.is_empty() {
            self.fetch_member_lists(wanted, cx);
            return;
        }
        let filter = self.network_map.account_filter;
        let whole = self
            .network_map
            .room_meta
            .values()
            .filter(|room| filter.is_none_or(|only| room.seen_by_accounts.contains(&only)))
            .all(|room| self.network_list_of(room).0 == Coverage::Full);
        let unread = self
            .live_accounts()
            .iter()
            .any(|index| !self.network_map.snapshots.contains_key(index));
        self.status = Some(if whole {
            "The member lists of all rooms are here already".into()
        } else if unread {
            StatusLine::refused("Refused: the accounts' rooms are still being read")
        } else {
            StatusLine::refused("Refused: the accounts in the other rooms are not connected")
        });
        cx.notify();
    }

    /// `network_map::FetchSelectedMembers`.
    pub(super) fn fetch_selected_members(&mut self, cx: &mut Context<'_, Self>) {
        if !self.may_fetch_network_members(cx) {
            return;
        }
        let selected = self.network_map.selected.map(|selected| selected.id);
        let room = selected.and_then(|shared| self.network_map.room_meta.get(&shared));
        let Some(room) = room else {
            self.status = Some(StatusLine::refused("Refused: select a room first"));
            cx.notify();
            return;
        };
        let (coverage, through) = self.network_list_of(room);
        match through.and_then(|through| room.wanted(through)) {
            Some(wanted) => {
                self.fetch_member_lists(vec![wanted], cx);
            }
            None => {
                self.status = Some(if coverage == Coverage::Full {
                    "The member list of this room is here already".into()
                } else {
                    StatusLine::refused("Refused: no account in this room is connected")
                });
                cx.notify();
            }
        }
    }

    /// Whether the map can start fetching, and why not if it can't.
    fn may_fetch_network_members(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let refused = if !self.network_map_is_open() {
            "Refused: open the network map first"
        } else if self.tasks.fetches_members().is_some() {
            UNDER_WAY
        } else {
            return true;
        };
        self.status = Some(StatusLine::refused(refused));
        cx.notify();
        false
    }

    /// `network_map::CancelSyncMembers`.
    pub(super) fn cancel_network_members(&mut self, cx: &mut Context<'_, Self>) {
        if let Some((task, _)) = self.tasks.fetches_members() {
            self.end_task(task, cx);
        }
    }

    /// Fetches the lists of `wanted`, as a task. There is one such task at a
    /// time, so that no two accounts ask at once.
    fn fetch_member_lists(&mut self, wanted: Vec<Wanted>, cx: &mut Context<'_, Self>) -> bool {
        if self.tasks.fetches_members().is_some() {
            self.status = Some(StatusLine::refused(UNDER_WAY));
            cx.notify();
            return false;
        }
        self.status = None;
        let mut accounts: Vec<(usize, Vec<Wanted>)> = Vec::new();
        for room in wanted {
            match accounts.iter_mut().find(|(of, _)| *of == room.account) {
                Some((_, rooms)) => rooms.push(room),
                None => accounts.push((room.account, vec![room])),
            }
        }
        let (mut stopper, stop) = stopper();
        let alone = accounts.len() == 1;
        let mut shares: Vec<Share> = Vec::new();
        let mut steps: Vec<About> = Vec::new();
        for (wait, account, rooms) in self.turns_of(
            accounts,
            "No randomness to space the accounts' requests: some lists are not fetched",
        ) {
            let Some(model) = self.accounts.get(account) else {
                continue;
            };
            let first = steps.len();
            let (go, turn) = oneshot::channel();
            let (done, answers) = mpsc::unbounded_channel();
            let keys: Vec<RoomKey> = rooms.iter().map(|room| room.room).collect();
            let command = Command::FetchMembers(FetchMembers {
                rooms: keys.clone(),
                turn: (!alone).then_some(turn),
                stop: stop.step(first),
                done,
            });
            if model.handle.command(command).is_err() {
                self.status = Some(StatusLine::failed("An account could not be asked"));
                continue;
            }
            steps.extend(rooms.into_iter().map(|room| About::Sent {
                account,
                room: room.room,
                name: room.name,
            }));
            shares.push(Share {
                account,
                rooms: keys,
                first,
                turn: (!alone).then_some((wait, go)),
                answers,
            });
        }
        cx.notify();
        if shares.is_empty() {
            return false;
        }
        let ways = stopper.ways();
        let task = self.begin_task(None, What::Members, steps, Some(stopper), cx);
        Self::follow_member_lists(task, shares, ways, stop, cx);
        true
    }

    /// Lets the accounts ask one after another, and takes their answers.
    fn follow_member_lists(
        task: u64,
        shares: Vec<Share>,
        mut ways: Option<Ways>,
        mut stop: Stop,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let all: usize = shares.iter().map(|share| share.rooms.len()).sum();
            let mut got = 0;
            for mut share in shares {
                let account = share.account;
                if let Some((wait, go)) = share.turn.take() {
                    let gap = Duration::from_millis(u64::from(wait));
                    if !stop.asked() {
                        cx.background_executor().timer(gap).await;
                    }
                    let goes = stop.may_go().await;
                    let runs = this.update(cx, |ws, _| ws.network_account_runs(account));
                    match runs {
                        // The window is gone: what waits is called off.
                        Err(_) => return,
                        // Untold, the account answers that it was called off.
                        Ok(runs) if !goes || !runs => drop(go),
                        Ok(_) => drop(go.send(())),
                    }
                }
                let mut left = share.rooms.clone();
                let mut unread = 0;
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
                    let Some(Fetched { room, list }) = next else {
                        break;
                    };
                    left.retain(|other| *other != room);
                    if list.is_ok() {
                        got += 1;
                        unread += 1;
                    }
                    let reads = unread >= READ_AFTER;
                    if reads {
                        unread = 0;
                    }
                    let at = share.rooms.iter().position(|other| *other == room);
                    let _told = this.update(cx, |ws, cx| {
                        if let Some(at) = at {
                            ws.list_heard(task, share.first + at, list.err(), cx);
                        }
                        if reads {
                            ws.network_map_told(account, Told::Changed, cx);
                        }
                    });
                }
                let _told = this.update(cx, |ws, cx| {
                    // An actor that stopped answers nothing more.
                    for (at, room) in share.rooms.iter().enumerate() {
                        if left.contains(room) {
                            ws.list_heard(task, share.first + at, Some(NotFetched::Stopped), cx);
                        }
                    }
                    if unread > 0 {
                        ws.network_map_told(account, Told::Asked, cx);
                    }
                });
            }
            let _told = this.update(cx, |ws, cx| {
                ws.task_gone(task, cx);
                let lists = counted(all, "member list", "member lists");
                if got == all {
                    ws.notice = Some(format!("Fetched {lists}").into());
                } else if stop.asked() {
                    ws.notice = Some(format!("Fetched {got} of {lists}").into());
                } else {
                    let missed = counted(all - got, "member list", "member lists");
                    let said = format!("{missed} could not be fetched");
                    ws.status = Some(StatusLine::failed(said));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What became of the list at `at` of task `task`.
    fn list_heard(
        &mut self,
        task: u64,
        at: usize,
        not: Option<NotFetched>,
        cx: &mut Context<'_, Self>,
    ) {
        let item = match not {
            None => Item::Done,
            // Asking changes nothing, so no answer leaves nothing unclear.
            Some(
                NotFetched::Failed
                | NotFetched::NoAnswer
                | NotFetched::Unreached
                | NotFetched::Left,
            ) => Item::Failed,
            Some(NotFetched::Stopped) => {
                // One that was out was dropped, and did nothing either.
                self.task_heard(task, at, Item::Waiting, None, cx);
                Item::NotSent
            }
        };
        let why = not.and_then(why).map(ToOwned::to_owned);
        self.task_heard(task, at, item, why, cx);
    }

    /// Fetches those of `rooms` that task `task` left. That takes the task's
    /// place.
    pub(in crate::workspace) fn fetch_members_again(
        &mut self,
        task: u64,
        rooms: Vec<Wanted>,
        cx: &mut Context<'_, Self>,
    ) {
        if rooms.is_empty() {
            self.status = Some(StatusLine::refused(
                "Refused: the accounts of these rooms were removed",
            ));
            cx.notify();
        } else if rooms
            .iter()
            .any(|room| !self.network_account_runs(room.account))
        {
            self.status = Some(StatusLine::refused(RESTS));
            cx.notify();
        } else if self.fetch_member_lists(rooms, cx) {
            self.drop_task(task, cx);
        }
    }
}

impl RoomMeta {
    /// The room as it is fetched through `account`.
    fn wanted(&self, account: usize) -> Option<Wanted> {
        Some(Wanted {
            account,
            room: *self.keys.get(&account)?,
            name: self.name.clone(),
        })
    }
}
