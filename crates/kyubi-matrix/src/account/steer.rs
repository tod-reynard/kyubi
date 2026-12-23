// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pausing and cancelling work that is many requests, and the turns such
//! work takes at an account's homeserver
//! ([D681](../../../../docs/architecture.md#decision-records)).
//!
//! A view keeps the [`Stopper`], and the work asks its [`Stop`] before each
//! request: `kyubi_core::tasks::gate` answers whether it may go now, after
//! the pause the homeserver wants, once the user goes on, or not at all
//! (BT-8). What is on its way is never taken back.
//!
//! An account's requests of this kind go one at a time, over all such work:
//! each takes the account's lock for its own time and gives it back, and the
//! lock is handed on in the order it was asked for, so two commands take
//! turns and none that is paused keeps the other waiting. The pause a
//! homeserver asks for holds for all of them ([`Turns::put_off`], BT-18).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use kyubi_core::tasks::{Gate, Wish, gate, put_off};
use matrix_sdk::ruma::api::error::RetryAfter;
use tokio::sync::{Mutex, OwnedMutexGuard, mpsc, watch};
use tokio::time::Instant;

use super::moderation::Failure;

/// How long a request under way may still answer after a cancel.
pub(super) const GRACE: Duration = Duration::from_secs(3);

/// What became of a step on the way to its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The request that acts is on its way.
    Out,
    /// The homeserver wants a pause first: it did not act.
    PutOff,
}

/// The steps a piece of work reports on, each by its place in the list.
pub type Ways = mpsc::UnboundedReceiver<(usize, Way)>;

/// Pauses and cancels a piece of work. Dropping it stops nothing, except
/// work that is paused then: nobody could have it go on.
#[derive(Debug)]
pub struct Stopper {
    wish: watch::Sender<Wish>,
    waits: watch::Receiver<Option<Instant>>,
    ways: Option<Ways>,
}

impl Stopper {
    /// Nothing more is sent. The request already on its way is not taken
    /// back, and its answer still comes.
    pub fn stop(&self) {
        self.wish.send_replace(Wish::End);
    }

    /// Nothing more is sent until [`Self::go_on`].
    pub fn hold(&self) {
        self.turn(Wish::Go, Wish::Hold);
    }

    /// Goes on after [`Self::hold`].
    pub fn go_on(&self) {
        self.turn(Wish::Hold, Wish::Go);
    }

    fn turn(&self, from: Wish, to: Wish) {
        self.wish.send_if_modified(|wish| {
            let turns = *wish == from;
            if turns {
                *wish = to;
            }
            turns
        });
    }

    /// How long the work still waits because the homeserver wants a pause.
    #[must_use]
    pub fn waits(&self) -> Option<Duration> {
        let until = (*self.waits.borrow())?;
        let left = until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// What the work reports before each step's answer; once.
    pub fn ways(&mut self) -> Option<Ways> {
        self.ways.take()
    }
}

/// What the user wants of a piece of work, asked by the work itself.
#[derive(Clone, Debug)]
pub struct Stop {
    wish: watch::Receiver<Wish>,
    waits: watch::Sender<Option<Instant>>,
    ways: mpsc::UnboundedSender<(usize, Way)>,
    /// The place of the work's first step in the list it is part of.
    first: usize,
    turns: Turns,
}

/// The controls of a piece of work, and what the work asks them with.
#[must_use]
pub fn stopper() -> (Stopper, Stop) {
    let (wish, wished) = watch::channel(Wish::Go);
    let (waits, waited) = watch::channel(None);
    let (ways, reported) = mpsc::unbounded_channel();
    (
        Stopper {
            wish,
            waits: waited,
            ways: Some(reported),
        },
        Stop {
            wish: wished,
            waits,
            ways,
            first: 0,
            turns: Turns::default(),
        },
    )
}

impl Stop {
    /// Whether the user has cancelled.
    #[must_use]
    pub fn asked(&self) -> bool {
        self.wish() == Wish::End
    }

    /// The same controls for work that is one step of a list, at `place`.
    #[must_use]
    pub fn step(&self, place: usize) -> Self {
        Self {
            first: place,
            ..self.clone()
        }
    }

    /// The same controls at the account whose turns `turns` are.
    pub(super) fn at(mut self, turns: &Turns) -> Self {
        self.turns = turns.clone();
        self
    }

    /// Reports on the step at `place`.
    pub fn tell(&self, place: usize, way: Way) {
        let _gone = self.ways.send((self.first.saturating_add(place), way));
    }

    fn wish(&self) -> Wish {
        let wish = *self.wish.borrow();
        if wish == Wish::Hold && self.wish.has_changed().is_err() {
            // The controls are gone while the work is paused.
            return Wish::End;
        }
        wish
    }

    /// Waits until the user wants something else, and for ever once nobody
    /// can.
    async fn changed(&mut self) {
        if self.wish.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }

    /// Waits until the user cancels, and for ever when they do not.
    async fn ended(&mut self) {
        while !self.asked() {
            self.changed().await;
        }
    }

    /// Waits while the user has the work paused. Whether it goes on: `false`
    /// once it is cancelled. For work that is driven outside tokio, which
    /// the homeserver's pause does not concern.
    pub async fn may_go(&mut self) -> bool {
        loop {
            match self.wish() {
                Wish::Go => return true,
                Wish::End => return false,
                Wish::Hold => {
                    if self.wish.changed().await.is_err() {
                        return false;
                    }
                }
            }
        }
    }

    fn gate(&self) -> Gate {
        gate(self.wish(), self.turns.now(), self.turns.until())
    }

    /// Notes until when the work waits for the homeserver, for the view.
    fn note(&self, until: Option<Instant>) {
        self.waits.send_if_modified(|held| {
            let news = *held != until;
            *held = until;
            news
        });
    }

    /// Waits until a request may go. Whether it had to wait.
    async fn ready(&mut self) -> Result<bool, Failure> {
        let mut waited = false;
        loop {
            // What changes from here on wakes the waits below.
            self.wish.mark_unchanged();
            let gate = self.gate();
            self.note(match gate {
                Gate::Wait(ms) => Some(Instant::now() + Duration::from_millis(ms)),
                _ => None,
            });
            match gate {
                Gate::Go => return Ok(waited),
                Gate::End => return Err(Failure::Stopped),
                Gate::Hold => {
                    if self.wish.changed().await.is_err() {
                        return Err(Failure::Stopped);
                    }
                }
                Gate::Wait(ms) => {
                    let pause = Duration::from_millis(ms);
                    let _either = tokio::time::timeout(pause, self.changed()).await;
                }
            }
            waited = true;
        }
    }

    /// Waits for the account's turn, for one request. The request goes while
    /// the turn is held. Also whether the work was paused meanwhile, by the
    /// user or for the homeserver: a room may have changed since.
    pub(super) async fn turn(&mut self) -> Result<(Turn, bool), Failure> {
        let mut waited = false;
        loop {
            waited |= self.ready().await?;
            let lock = Arc::clone(&self.turns.0.lock);
            let turn = tokio::select! {
                turn = lock.lock_owned() => turn,
                () = self.ended() => return Err(Failure::Stopped),
            };
            // Another request may have been put off, or the user have
            // paused, while this one stood in line.
            if self.gate() == Gate::Go {
                return Ok((Turn(turn), waited));
            }
            waited = true;
        }
    }

    /// The homeserver put a request off: when the account's next one may go,
    /// and whether this one is tried again.
    pub(super) fn put_off(&self, asked: Option<&RetryAfter>, had: u32) -> bool {
        self.turns.put_off(asked, had)
    }

    /// Carries out `work` of the SDK's, which is several requests or sends
    /// one again by itself, for no longer than `longest`. After a cancel it
    /// has [`GRACE`] to answer, and is dropped then: what it did is not
    /// known. A pause lets it finish.
    pub(super) async fn within<T>(
        &mut self,
        longest: Duration,
        work: impl Future<Output = T>,
    ) -> Result<T, Failure> {
        let ended = async {
            self.ended().await;
            tokio::time::sleep(GRACE).await;
        };
        tokio::select! {
            done = tokio::time::timeout(longest, work) => done.map_err(|_late| Failure::Unclear),
            () = ended => Err(Failure::Unclear),
        }
    }
}

/// The right to send one request; dropping it hands the turn on.
#[derive(Debug)]
pub(super) struct Turn(#[expect(dead_code, reason = "held for its drop")] OwnedMutexGuard<()>);

/// The turns of one account's requests.
#[derive(Clone, Debug)]
pub struct Turns(Arc<Line>);

#[derive(Debug)]
struct Line {
    /// First come, first served, as tokio's lock is.
    lock: Arc<Mutex<()>>,
    /// What the times below count from.
    since: Instant,
    /// Until when the homeserver wants no request.
    until: watch::Sender<Option<u64>>,
}

impl Default for Turns {
    fn default() -> Self {
        Self(Arc::new(Line {
            lock: Arc::default(),
            since: Instant::now(),
            until: watch::Sender::new(None),
        }))
    }
}

/// A duration in whole milliseconds, rounded up so that a pause is never
/// cut short.
fn millis(time: Duration) -> u64 {
    let up = u128::from(!time.subsec_nanos().is_multiple_of(1_000_000));
    u64::try_from(time.as_millis().saturating_add(up)).unwrap_or(u64::MAX)
}

impl Turns {
    fn now(&self) -> u64 {
        u64::try_from(self.0.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn until(&self) -> Option<u64> {
        *self.0.until.borrow()
    }

    /// Whether a request the homeserver put off, `had` times before, is
    /// tried again; all wait as long as it asked either way.
    fn put_off(&self, asked: Option<&RetryAfter>, had: u32) -> bool {
        let asked = asked.map(|asked| match asked {
            RetryAfter::Delay(delay) => millis(*delay),
            // By this computer's clock, as the SDK reads it.
            RetryAfter::DateTime(at) => at.duration_since(SystemTime::now()).map_or(0, millis),
        });
        let mut again = false;
        self.0.until.send_modify(|until| {
            let put = put_off(self.now(), *until, asked, had);
            *until = Some(put.until_ms);
            again = put.again;
        });
        again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: Duration = Duration::from_millis(400);
    const MOMENT: Duration = Duration::from_millis(20);

    /// A cancel ends the homeserver's pause at once, and a view that goes
    /// away cancels nothing.
    #[tokio::test]
    async fn a_cancel_ends_a_pause() {
        let (stopper, mut stop) = stopper();
        let hour = RetryAfter::Delay(Duration::from_hours(1));
        assert!(stop.put_off(Some(&hour), 0));
        let (ready, ()) = tokio::join!(stop.ready(), async {
            tokio::time::sleep(MOMENT).await;
            let left = stopper.waits().expect("it waits");
            assert!(left > Duration::from_mins(50));
            stopper.stop();
        });
        assert_eq!(ready, Err(Failure::Stopped));
        assert_eq!(stopper.waits(), None);

        let (gone, mut goes_on) = super::stopper();
        let began = Instant::now();
        goes_on.put_off(Some(&RetryAfter::Delay(PAUSE)), 0);
        drop(gone);
        assert_eq!(goes_on.ready().await, Ok(true));
        assert!(began.elapsed() >= PAUSE);
    }

    /// Going on does not cut the homeserver's pause short, and paused work
    /// whose controls are gone ends.
    #[tokio::test]
    async fn a_pause_waits_for_the_user_and_for_the_server() {
        let (stopper, mut stop) = stopper();
        let began = Instant::now();
        stop.put_off(Some(&RetryAfter::Delay(PAUSE)), 0);
        stopper.hold();
        let (ready, ()) = tokio::join!(stop.ready(), async {
            tokio::time::sleep(MOMENT).await;
            stopper.go_on();
        });
        assert_eq!(ready, Ok(true));
        assert!(began.elapsed() >= PAUSE);
        assert_eq!(stop.ready().await, Ok(false));

        stopper.hold();
        drop(stopper);
        assert_eq!(stop.ready().await, Err(Failure::Stopped));
        assert!(!stop.may_go().await);
    }

    /// Two commands of one account take turns, request by request, and one
    /// that is paused holds nothing up.
    #[tokio::test]
    async fn an_account_takes_turns() {
        let turns = Turns::default();
        let sent = Arc::new(std::sync::Mutex::new(Vec::new()));
        let work = |name: char, mut stop: Stop| {
            let sent = Arc::clone(&sent);
            async move {
                for _ in 0..3 {
                    let (turn, _) = stop.turn().await.expect("it goes on");
                    sent.lock().expect("no panic").push(name);
                    tokio::time::sleep(MOMENT).await;
                    drop(turn);
                }
            }
        };
        let (_a, first) = stopper();
        let (_b, second) = stopper();
        let (held, third) = stopper();
        held.hold();
        let paused = tokio::spawn(work('c', third.at(&turns)));
        tokio::join!(work('a', first.at(&turns)), work('b', second.at(&turns)));
        let order: String = sent.lock().expect("no panic").iter().collect();
        assert_eq!(order, "ababab");
        held.go_on();
        paused.await.expect("no panic");
        assert_eq!(sent.lock().expect("no panic").len(), 9);
    }

    /// The pause holds for all work of the account, and a sixth one gives
    /// the step up.
    #[tokio::test]
    async fn a_pause_is_the_accounts() {
        let turns = Turns::default();
        let (_a, first) = stopper();
        let (_b, second) = stopper();
        let (first, mut second) = (first.at(&turns), second.at(&turns));
        let began = Instant::now();
        let asked = RetryAfter::Delay(PAUSE);
        assert!(first.put_off(Some(&asked), 4));
        assert!(!first.put_off(Some(&asked), 5));
        let (_turn, waited) = second.turn().await.expect("it goes on");
        assert!(waited);
        assert!(began.elapsed() >= PAUSE);
    }

    #[test]
    fn a_pause_is_rounded_up() {
        assert_eq!(millis(Duration::from_micros(1)), 1);
        assert_eq!(millis(Duration::from_millis(7)), 7);
    }
}
