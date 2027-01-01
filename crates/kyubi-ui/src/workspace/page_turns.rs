// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the workspace's requests for older rows, and those for the messages
//! that replies answer (`quotes.rs`, D690), go (D332; verification.md
//! §11, *What the shell is to do*, and §36, reading 42).
//!
//! One gesture, such as a drag of the window's edge, can bring several
//! accounts' panels to the start of their rows, each in a frame of its own.
//! Requests that leave in one instant tell the homeservers that the accounts
//! belong together (D11, B55), so the workspace keeps one queue of turns
//! ([`TurnQueue`]) for all its accounts, whatever frame a request comes from.
//! The core decides every time; this module reads the clock, draws the seeds,
//! waits and sends:
//!
//! - a request made in the handler of a key press or a click itself goes at
//!   once ([`Workspace::ask_at_press`]), and the queue notes it;
//! - every other one takes a turn ([`Workspace::ask_in_turn`]): `ask` says
//!   how long to wait, and `due`, when the wait has ended, whether to send. A
//!   refused request waits as told and then asks for a new turn.
//!
//! The accounts a person view looks through take their turns here too (D442,
//! `shared_rooms.rs`), and those that ask for a device to block it (D444,
//! `device_blocks.rs`).
//!
//! A request whose watch is gone when its turn comes (the timeline closed,
//! or built again) is dropped.

use std::time::{Duration, Instant};

use gpui::Context;
use kyubi_core::key_pool::AcctId;
use kyubi_core::timing::{Draw, GapBounds, TurnQueue};
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_matrix::storage::StoreError;
use kyubi_matrix::storage::keys::random_seed;

use super::Workspace;
use super::status::StatusLine;
use super::timeline_list::Ask;

/// What made a request for older rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum AskedBy {
    /// The handler of a key press or a click itself.
    Press,
    /// Anything later: a layout, or an answer that was awaited.
    Later,
}

/// The queue of turns of a workspace's accounts. It lives as long as the
/// workspace: a layout loaded in its place asks the same homeservers.
pub(super) struct PageTurns {
    queue: TurnQueue,
    /// What the queue's clock counts milliseconds from.
    since: Instant,
    /// Draws a seed: the operating system's randomness, or a test's.
    seed: fn() -> Result<u64, StoreError>,
}

impl PageTurns {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            queue: TurnQueue::new(GapBounds {
                min: FAN_OUT_MIN_GAP_MS,
                max: FAN_OUT_MAX_GAP_MS,
            }),
            since: now,
            seed: random_seed,
        }
    }

    /// `now` on the queue's clock.
    pub(super) fn clock(&self, now: Instant) -> u64 {
        let passed = now.saturating_duration_since(self.since).as_millis();
        u64::try_from(passed).unwrap_or(u64::MAX)
    }

    /// Has every later seed come from `seed`.
    #[cfg(test)]
    pub(super) fn draw_by(&mut self, seed: fn() -> Result<u64, StoreError>) {
        self.seed = seed;
    }
}

impl Workspace {
    /// The name the queue knows `account` by.
    fn turn_name(&self, account: usize) -> Option<AcctId> {
        let model = self.accounts.get(account)?;
        Some(AcctId::new(model.acct.as_u128()))
    }

    /// Notes that `account` sends something at once, for a key press or a
    /// click, that is no request of this queue.
    pub(super) fn note_turn(&mut self, account: usize, cx: &Context<'_, Self>) {
        if let Some(name) = self.turn_name(account) {
            let now = self.page_turns.clock(cx.background_executor().now());
            self.page_turns.queue.sent(now, name);
        }
    }

    /// Sends the request a key press or a click makes in its own handler, at
    /// once and noted, so that the other accounts' keep their distance.
    pub(super) fn ask_at_press(&mut self, ask: Ask, cx: &mut Context<'_, Self>) {
        let Some(name) = self.turn_name(ask.account()) else {
            self.reader_unasked(&ask, cx);
            ask.fail();
            return;
        };
        let now = self.page_turns.clock(cx.background_executor().now());
        self.page_turns.queue.sent(now, name);
        self.send_ask(ask, cx);
    }

    /// Sends one request, if what asked for it is still there. Only
    /// this module calls it, so that no request passes the queue by.
    fn send_ask(&mut self, ask: Ask, cx: &mut Context<'_, Self>) {
        match ask {
            Ask::Timeline {
                account,
                room,
                watch,
            } => self.paginate(account, room, watch, cx),
            Ask::Event {
                account,
                focus,
                watch,
            } => self.paginate_focused(focus, account, watch, cx),
            Ask::Person {
                account,
                whom,
                cause,
                act,
            } => {
                if let Some(act) = act.upgrade() {
                    act.ends(account, false);
                }
                self.person_turn(account, whom, cause, cx);
            }
            Ask::Thread {
                account,
                room,
                thread,
                watch,
            } => self.paginate_thread((account, room, thread), watch, cx),
            Ask::Quotes { account, .. } => self.quotes_turn(account, cx),
            Ask::Pressed { account, quote } => self.quote_pressed(account, quote, cx),
            Ask::Block {
                account,
                of,
                id,
                parts,
            } => self.block_turn(account, (*of, id), &parts, cx),
        }
    }

    /// Has each of `asks` take its account's turn. All of them are asked by
    /// one reading of the clock: those of one frame, or of one answer, were
    /// made together, however long the frame takes. An account no seed can be
    /// drawn for sends nothing: its requests end as failures.
    pub(super) fn ask_in_turn(&mut self, asks: Vec<Ask>, cx: &mut Context<'_, Self>) {
        let now = cx.background_executor().now();
        for ask in asks {
            let Some(name) = self.turn_name(ask.account()) else {
                self.reader_unasked(&ask, cx);
                ask.fail();
                continue;
            };
            let Ok(seed) = (self.page_turns.seed)() else {
                self.reader_unasked(&ask, cx);
                ask.fail();
                self.status = Some(StatusLine::failed(
                    "No randomness to space the accounts' requests for older messages",
                ));
                cx.notify();
                continue;
            };
            let clock = self.page_turns.clock(now);
            let draw = Draw {
                account: name,
                seed,
            };
            let wait = self.page_turns.queue.ask(clock, draw);
            if wait == 0 {
                self.turn_came(ask, name, now, cx);
            } else {
                after(wait, cx, move |ws, cx| {
                    let now = cx.background_executor().now();
                    ws.turn_came(ask, name, now, cx);
                });
            }
        }
    }

    /// The wait of `ask`'s turn has ended, by the clock's reading `now`: the
    /// queue says whether it goes. Where another account sent just before,
    /// as after a stall that ended several timers together, it waits as told
    /// and takes a new turn.
    fn turn_came(&mut self, ask: Ask, name: AcctId, now: Instant, cx: &mut Context<'_, Self>) {
        if !ask.is_wanted() {
            return;
        }
        let clock = self.page_turns.clock(now);
        let wait = self.page_turns.queue.due(clock, name);
        if wait == 0 {
            self.send_ask(ask, cx);
        } else {
            after(wait, cx, move |ws, cx| {
                if ask.is_wanted() {
                    ws.ask_in_turn(vec![ask], cx);
                }
            });
        }
    }
}

/// Runs `then` once `wait` milliseconds are over, if the workspace is still
/// there.
fn after(
    wait: u64,
    cx: &mut Context<'_, Workspace>,
    then: impl FnOnce(&mut Workspace, &mut Context<'_, Workspace>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .timer(Duration::from_millis(wait))
            .await;
        let _gone = this.update(cx, then);
    })
    .detach();
}
