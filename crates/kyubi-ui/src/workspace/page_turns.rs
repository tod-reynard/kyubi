// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the workspace's requests for the rows of timelines, and those for the
//! messages that replies answer (`quotes.rs`, D690), go (D332;
//! verification.md §11, *What the shell is to do*, and §36, reading 42).
//!
//! One gesture, such as a drag of the window's edge, can bring several
//! accounts' panels to the start of their rows, each in a frame of its own.
//! A layout that is opened opens and closes timelines of several (B472).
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
//!
//! A timeline that opens shows what its account's store holds at once, and
//! one that closes ends at once: neither asks a homeserver. What they need
//! of it (first screens, members, room subscriptions) is one request for
//! each account, `Command::FetchTimelines`. A press that opens a room makes
//! it in its handler ([`Workspace::fetch_at_press`]); for every other
//! opening and closing it takes the account's turn, the accounts the user
//! looks at first ([`Workspace::timelines_changed`]).

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use gpui::Context;
use kyubi_core::key_pool::AcctId;
use kyubi_core::timing::{Draw, GapBounds, TurnQueue};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_matrix::storage::StoreError;
use kyubi_matrix::storage::keys::random_seed;

use super::status::StatusLine;
use super::timeline_list::Ask;
use super::{PanelKind, Workspace};

/// How long the accounts whose timelines changed wait for those that have
/// yet to say which rooms their restored panels show, to go in the order the
/// user looks at them.
const LOOK_FIRST: Duration = Duration::from_millis(500);

/// What made a request for the rows of a timeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum AskedBy {
    /// The handler of a key press or a click itself.
    Press,
    /// Anything else: a frame's layout, a workspace that was loaded, or an
    /// answer that was awaited.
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
    /// The accounts whose timelines opened or closed, for which no request
    /// was made yet.
    changed: BTreeSet<usize>,
    /// Whether [`Workspace::ask_for_changed`] is to run.
    check_due: bool,
    /// Whether it waits for the focused panel's account.
    waiting: bool,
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
            changed: BTreeSet::new(),
            check_due: false,
            waiting: false,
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

    /// Asks `account`'s homeserver at once for what its timelines need: the
    /// handler of a key press or a click itself opened one.
    pub(super) fn fetch_at_press(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.page_turns.changed.remove(&account);
        self.ask_at_press(Ask::Fetch { account }, cx);
    }

    /// Has `account` ask, in its turn, for what its timelines need: some
    /// opened or closed. The turns are given once the event at hand is
    /// done, since it may change those of other accounts.
    pub(super) fn timelines_changed(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.page_turns.changed.insert(account);
        if !std::mem::replace(&mut self.page_turns.check_due, true) {
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _asked = this.update(cx, |this, cx| {
                    this.page_turns.check_due = false;
                    this.ask_for_changed(true, cx);
                });
            });
        }
    }

    /// Gives a turn to each account whose timelines changed: the focused
    /// panel's first, then those with a room on screen. While accounts have
    /// yet to say which rooms their restored panels show, only the focused
    /// panel's goes, once it has said so; the others wait for those answers,
    /// for [`LOOK_FIRST`] at most, if `may_wait`.
    fn ask_for_changed(&mut self, may_wait: bool, cx: &mut Context<'_, Self>) {
        let first = self.panel_account(self.layout.focused_panel());
        let mut changed = std::mem::take(&mut self.page_turns.changed);
        if may_wait && !self.session.asking.is_empty() {
            let mut later = std::mem::take(&mut changed);
            let goes = first.filter(|a| !self.session.asking.contains(a) && later.remove(a));
            changed.extend(goes);
            if !later.is_empty() && !std::mem::replace(&mut self.page_turns.waiting, true) {
                after(LOOK_FIRST, cx, |this, cx| {
                    this.page_turns.waiting = false;
                    this.ask_for_changed(false, cx);
                });
            }
            self.page_turns.changed = later;
        }
        let shown: BTreeSet<usize> = self
            .layout
            .panels()
            .into_iter()
            .filter(|panel| self.on_screen(*panel))
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, _) => Some(account),
                _ => None,
            })
            .collect();
        let mut accounts: Vec<usize> = changed.into_iter().collect();
        accounts.sort_by_key(|a| Reverse((Some(*a) == first, shown.contains(a))));
        let asks = accounts
            .into_iter()
            .map(|account| Ask::Fetch { account })
            .collect();
        self.ask_in_turn(asks, cx);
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
            Ask::Fetch { account } => {
                if let Some(model) = self.accounts.get(account).filter(|m| !m.removed) {
                    // A stopped actor has no timelines.
                    let _stopped = model.handle.command(Command::FetchTimelines);
                }
            }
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
                // Asked for again when a timeline next opens or closes.
                if let Ask::Fetch { account } = ask {
                    self.page_turns.changed.insert(account);
                }
                self.status = Some(StatusLine::failed(
                    "No randomness to space the accounts' requests for messages",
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
                after(Duration::from_millis(wait), cx, move |ws, cx| {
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
            after(Duration::from_millis(wait), cx, move |ws, cx| {
                if ask.is_wanted() {
                    ws.ask_in_turn(vec![ask], cx);
                }
            });
        }
    }
}

/// Runs `then` once `wait` is over, if the workspace is still
/// there.
fn after(
    wait: Duration,
    cx: &mut Context<'_, Workspace>,
    then: impl FnOnce(&mut Workspace, &mut Context<'_, Workspace>) + 'static,
) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(wait).await;
        let _gone = this.update(cx, then);
    })
    .detach();
}
