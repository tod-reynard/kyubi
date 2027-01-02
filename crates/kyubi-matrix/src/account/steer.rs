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
//! A request that acts is noted as out in the same moment the work asks a
//! last time whether it was cancelled (`Stop::send_out`). So whoever ends
//! the work ([`Stopper::end`]) knows which steps may have been done, without
//! waiting for the reports still on their way.
//!
//! An account's requests of this kind go one at a time, over all such work:
//! each step takes a place in the account's line for what it reads and what
//! it then sends (`Stop::keep`) and gives it back, so two commands take turns
//! step by step and none that is paused keeps the other waiting. Who goes
//! next is the core's: `kyubi_core::task_line` (D1361, component 229). What
//! the user asked for goes before what Kyubi does by itself
//! (`Turns::behind`), which also gives way to what the user waits for on
//! screen (`Turns::awaited`). The pause a homeserver asks for holds for all
//! of them (BT-18).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use kyubi_core::task_line::{Line, May, Rank};
use kyubi_core::tasks::{Gate, Wish, gate};
use matrix_sdk::ruma::api::error::RetryAfter;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use super::moderation::Failure;

/// How long a request under way may still answer after a cancel.
pub(super) const GRACE: Duration = Duration::from_secs(3);

/// How many requests of an account's line are under way at once (D1361).
const AT_ONCE: usize = 1;

/// How long what the user waits for on screen holds back what goes on behind:
/// a request that never ends must not stop that for good.
const AWAITED_LASTS: Duration = Duration::from_mins(1);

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
    out: Out,
}

/// The places of the steps whose request went out and that the homeserver
/// did not put off.
type Out = Arc<StdMutex<BTreeSet<usize>>>;

impl Stopper {
    /// Nothing more is sent. The request already on its way is not taken
    /// back, and its answer still comes.
    pub fn stop(&self) {
        self.wish.send_replace(Wish::End);
    }

    /// Stops the work, and says which steps may have been done: their request
    /// went out, whether or not its answer has come. No other step's will.
    #[must_use]
    pub fn end(&self) -> BTreeSet<usize> {
        self.stop();
        held(&self.out).clone()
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
    out: Out,
    /// The place of the work's first step in the list it is part of.
    first: usize,
    turns: Turns,
    /// The turn a step keeps, which every clone at one account shares.
    kept: Arc<StdMutex<Keeps>>,
}

/// Whether a step keeps the account's turn.
#[derive(Debug, Default)]
enum Keeps {
    /// Each request takes a turn of its own.
    #[default]
    Not,
    /// All of its requests go in this one.
    Turn(#[expect(dead_code, reason = "held for its drop")] Place),
    /// It was handed on when the user paused: what the step has read may be
    /// out of date.
    Lost,
}

/// The account's turn, kept for all requests of one step ([`Stop::keep`]);
/// dropping it hands the turn on.
#[derive(Debug)]
pub(super) struct Kept(Arc<StdMutex<Keeps>>);

impl Drop for Kept {
    fn drop(&mut self) {
        *held(&self.0) = Keeps::Not;
    }
}

/// The controls of a piece of work, and what the work asks them with.
#[must_use]
pub fn stopper() -> (Stopper, Stop) {
    let (wish, wished) = watch::channel(Wish::Go);
    let (waits, waited) = watch::channel(None);
    let (ways, reported) = mpsc::unbounded_channel();
    let out = Out::default();
    (
        Stopper {
            wish,
            waits: waited,
            ways: Some(reported),
            out: Arc::clone(&out),
        },
        Stop {
            wish: wished,
            waits,
            ways,
            out,
            first: 0,
            turns: Turns::default(),
            kept: Arc::default(),
        },
    )
}

impl Stop {
    /// Whether the user has cancelled.
    #[must_use]
    pub fn asked(&self) -> bool {
        self.wish() == Wish::End
    }

    /// Whether the user has cancelled in so many words. Work whose controls
    /// went while it was paused, as when the window closes, only ends.
    #[must_use]
    pub fn cancelled(&self) -> bool {
        *self.wish.borrow() == Wish::End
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
        self.kept = Arc::default();
        self
    }

    /// Reports on the step at `place`.
    pub fn tell(&self, place: usize, way: Way) {
        self.report(&mut held(&self.out), place, way);
    }

    fn report(&self, out: &mut BTreeSet<usize>, place: usize, way: Way) {
        let place = self.first.saturating_add(place);
        match way {
            Way::Out => out.insert(place),
            Way::PutOff => out.remove(&place),
        };
        let _gone = self.ways.send((place, way));
    }

    /// Reports that the request of the steps at `places` goes out, unless the
    /// work was cancelled by now: then it must not.
    pub(super) fn send_out(&self, places: &[usize]) -> Result<(), Failure> {
        // `Stopper::end` cancels first and then reads what is out: it either
        // finds these places there, or is seen here.
        let mut out = held(&self.out);
        if self.asked() {
            return Err(Failure::Stopped);
        }
        for place in places {
            self.report(&mut out, *place, Way::Out);
        }
        Ok(())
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
    pub async fn ended(&mut self) {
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
                    self.let_go();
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

    /// Waits for the account's turn and keeps it for the requests of one
    /// step: what the step reads and what it then sends. So nothing else of
    /// this account's changes the room between the two, and a change is not
    /// written over by one that was read before it. A pause of the user's
    /// hands the turn on; one the homeserver wants holds for the whole
    /// account anyway.
    pub(super) async fn keep(&mut self) -> Result<Kept, Failure> {
        let (turn, _) = self.in_line().await?;
        *held(&self.kept) = Keeps::Turn(turn);
        Ok(Kept(Arc::clone(&self.kept)))
    }

    /// Hands the turn on that the step keeps.
    fn let_go(&self) {
        let mut kept = held(&self.kept);
        if matches!(*kept, Keeps::Turn(_)) {
            *kept = Keeps::Lost;
        }
    }

    /// Whether the step's turn was handed on since it was kept; once.
    pub(super) fn lost(&self) -> bool {
        let mut kept = held(&self.kept);
        let lost = matches!(*kept, Keeps::Lost);
        if lost {
            *kept = Keeps::Not;
        }
        lost
    }

    /// Waits for the turn of one request, which goes while it is held: the
    /// one the step keeps, or its own. Also whether the work was paused
    /// meanwhile, by the user or for the homeserver, or the step's turn was
    /// handed on: a room may have changed since.
    pub(super) async fn turn(&mut self) -> Result<(Turn, bool), Failure> {
        let mut waited = false;
        if self.keeps() {
            waited = self.ready().await?;
            if self.keeps() {
                return Ok((Turn(None), waited));
            }
        }
        let (own, stood) = self.in_line().await?;
        Ok((Turn(Some(own)), waited | stood))
    }

    fn keeps(&self) -> bool {
        matches!(*held(&self.kept), Keeps::Turn(_))
    }

    /// Stands in the account's line until a request may go. Also whether
    /// there was a pause meanwhile. Work that is paused or cancelled while it
    /// stands there gives its place back: nothing may wait behind it.
    async fn in_line(&mut self) -> Result<(Place, bool), Failure> {
        let mut changes = self.turns.changes();
        let mut stands = None;
        let mut waited = false;
        loop {
            // What changes from here on wakes the waits below.
            self.wish.mark_unchanged();
            changes.mark_unchanged();
            match self.gate() {
                Gate::End => return Err(Failure::Stopped),
                Gate::Hold => {
                    drop(stands.take());
                    waited |= self.ready().await?;
                    continue;
                }
                Gate::Wait(ms) => {
                    // The homeserver wants a pause, which the view counts
                    // down.
                    self.note(Some(Instant::now() + Duration::from_millis(ms)));
                    waited = true;
                }
                Gate::Go => self.note(None),
            }
            let place = match stands.take() {
                Some(place) => place,
                // There are as many tickets as a u64 has numbers.
                None => self.turns.stand().ok_or(Failure::Unclear)?,
            };
            let quiet = match place.begin() {
                May::Go => return Ok((place, waited)),
                May::Gone => continue,
                May::Wait(ms) => Some(Duration::from_millis(ms)),
                May::Stand => None,
            };
            stands = Some(place);
            let time = async {
                match quiet {
                    Some(quiet) => tokio::time::sleep(quiet).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = self.changed() => {}
                // Never an error: `turns` holds the sender.
                _changed = changes.changed() => {}
                () = time => {}
            }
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

/// The right to send one request; dropping it hands the turn on, unless the
/// step keeps it.
#[derive(Debug)]
pub(super) struct Turn(#[expect(dead_code, reason = "held for its drop")] Option<Place>);

fn held<T>(kept: &StdMutex<T>) -> MutexGuard<'_, T> {
    kept.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The turns of one account's requests, and for whom those go out that take
/// theirs here.
#[derive(Clone, Debug)]
pub struct Turns {
    line: Arc<Shared>,
    rank: Rank,
}

/// The line of one account.
#[derive(Debug)]
struct Shared {
    line: StdMutex<Line>,
    /// What the line's times count from.
    since: Instant,
    /// Told after every change of the line: who waits asks it again.
    changed: watch::Sender<()>,
}

impl Default for Turns {
    fn default() -> Self {
        Self {
            line: Arc::new(Shared {
                line: StdMutex::new(Line::new(AT_ONCE)),
                since: Instant::now(),
                changed: watch::Sender::new(()),
            }),
            rank: Rank::Asked,
        }
    }
}

/// A place in an account's line, waiting or under way; dropping it gives it
/// back.
#[derive(Debug)]
struct Place {
    turns: Turns,
    ticket: u64,
}

impl Place {
    /// Has the request go if it may; what the line says otherwise.
    fn begin(&self) -> May {
        let (may, began) = {
            let mut line = held(&self.turns.line.line);
            let now = self.turns.now();
            let may = line.may_begin(self.ticket, now);
            (may, may == May::Go && line.begin(self.ticket, now))
        };
        // Who stands behind it has less to wait for, or something else.
        if began {
            self.turns.line.changed.send_replace(());
        }
        may
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.turns.change(|line, now| line.leave(self.ticket, now));
    }
}

/// Something the user waits for on screen; dropping it says that it ended.
#[derive(Debug)]
pub(super) struct Awaited(#[expect(dead_code, reason = "held for its drop")] oneshot::Sender<()>);

/// A duration in whole milliseconds, rounded up so that a pause is never
/// cut short.
fn millis(time: Duration) -> u64 {
    let up = u128::from(!time.subsec_nanos().is_multiple_of(1_000_000));
    u64::try_from(time.as_millis().saturating_add(up)).unwrap_or(u64::MAX)
}

impl Turns {
    /// The same turns for what Kyubi does by itself: it goes only while
    /// nothing else of the account's does or wants to (D1361).
    pub(super) fn behind(&self) -> Self {
        Self {
            rank: Rank::Behind,
            ..self.clone()
        }
    }

    /// The user waits for something on screen from now on, until what this
    /// returns is dropped. It waits for no turn itself. After
    /// [`AWAITED_LASTS`] it holds nothing back any more.
    pub(super) fn awaited(&self) -> Awaited {
        self.awaited_for(AWAITED_LASTS)
    }

    fn awaited_for(&self, longest: Duration) -> Awaited {
        let awaited = Self {
            rank: Rank::Awaited,
            ..self.clone()
        };
        let place = awaited.stand();
        let (ends, ended) = oneshot::channel();
        tokio::spawn(async move {
            let _ended = tokio::time::timeout(longest, ended).await;
            drop(place);
        });
        Awaited(ends)
    }

    /// Takes a place at the end of the line.
    fn stand(&self) -> Option<Place> {
        let ticket = self.change(|line, _now| line.stand(self.rank))?;
        Some(Place {
            turns: self.clone(),
            ticket,
        })
    }

    fn changes(&self) -> watch::Receiver<()> {
        self.line.changed.subscribe()
    }

    /// Changes the line, and has all who wait ask it again. The clock is read
    /// while the line is held, so that its times never go back.
    fn change<T>(&self, change: impl FnOnce(&mut Line, u64) -> T) -> T {
        let done = change(&mut held(&self.line.line), self.now());
        self.line.changed.send_replace(());
        done
    }

    fn now(&self) -> u64 {
        u64::try_from(self.line.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Until when the homeserver wants no request.
    fn until(&self) -> Option<u64> {
        held(&self.line.line).until_ms()
    }

    /// Whether a request the homeserver put off, `had` times before, is
    /// tried again; all wait as long as it asked either way.
    fn put_off(&self, asked: Option<&RetryAfter>, had: u32) -> bool {
        let asked = asked.map(|asked| match asked {
            RetryAfter::Delay(delay) => millis(*delay),
            // By this computer's clock, as the SDK reads it.
            RetryAfter::DateTime(at) => at.duration_since(SystemTime::now()).map_or(0, millis),
        });
        self.change(|line, now| line.put_off(now, asked, had))
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::task_line::QUIET_MS;

    use super::*;

    const PAUSE: Duration = Duration::from_millis(400);
    const MOMENT: Duration = Duration::from_millis(20);
    const QUIET: Duration = Duration::from_millis(QUIET_MS);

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

    /// A command goes before what Kyubi does by itself, also where that stood
    /// first, and that waits until the account has been quiet for a moment.
    #[tokio::test]
    async fn a_command_goes_before_what_goes_on_behind() {
        let turns = Turns::default();
        let (_a, command) = stopper();
        let (_b, other) = stopper();
        let (_c, fetch) = stopper();
        let (mut command, mut other) = (command.at(&turns), other.at(&turns));
        let mut fetch = fetch.at(&turns.behind());
        let (turn, _) = command.turn().await.expect("it goes on");
        let mut fetched = tokio::spawn(async move {
            let (_turn, waited) = fetch.turn().await.expect("it goes on");
            (Instant::now(), waited)
        });
        tokio::time::sleep(MOMENT).await;
        drop(turn);
        let (turn, _) = other.turn().await.expect("it goes on");
        tokio::time::sleep(MOMENT).await;
        assert!(
            !fetched.is_finished(),
            "a command that came later went first"
        );
        drop(turn);
        let ended = Instant::now();
        let early = tokio::time::timeout(QUIET / 2, &mut fetched).await;
        assert!(early.is_err(), "it slips in between two steps of a command");
        let (began, waited) = fetched.await.expect("no panic");
        assert!(began + MOMENT >= ended + QUIET);
        assert!(!waited, "giving way is no pause");
    }

    /// What the user waits for on screen holds no command up, and keeps back
    /// what goes on behind, but not for ever.
    #[tokio::test]
    async fn what_is_awaited_waits_for_nothing() {
        let turns = Turns::default();
        let (_a, command) = stopper();
        let (_b, fetch) = stopper();
        let (mut command, mut fetch) = (command.at(&turns), fetch.at(&turns.behind()));
        let awaited = turns.awaited();
        let (turn, waited) = command.turn().await.expect("it goes on");
        assert!(!waited);
        drop(turn);
        let early = tokio::time::timeout(QUIET * 2, fetch.turn()).await;
        assert!(early.is_err(), "the user still waits");
        drop(awaited);
        drop(fetch.turn().await.expect("it goes on"));

        // One that never ends stops nothing for good.
        let _never = turns.awaited_for(PAUSE);
        let began = Instant::now();
        drop(fetch.turn().await.expect("it goes on"));
        assert!(began.elapsed() >= PAUSE);
    }

    /// A command that is paused or dropped while it stands in the line keeps
    /// nobody waiting behind it.
    #[tokio::test]
    async fn who_is_paused_or_dropped_in_the_line_leaves_it() {
        let turns = Turns::default();
        let (_a, first) = stopper();
        let (b, second) = stopper();
        let (_c, third) = stopper();
        let (_d, fourth) = stopper();
        let (mut first, mut second) = (first.at(&turns), second.at(&turns));
        let (mut third, mut fourth) = (third.at(&turns), fourth.at(&turns));
        let (turn, _) = first.turn().await.expect("it goes on");
        let paused = tokio::spawn(async move { second.turn().await.map(|(_, waited)| waited) });
        let dropped = tokio::spawn(async move { third.turn().await.map(drop) });
        tokio::time::sleep(MOMENT).await;
        b.hold();
        dropped.abort();
        tokio::time::sleep(MOMENT).await;
        drop(turn);
        let next = tokio::time::timeout(PAUSE, fourth.turn()).await;
        drop(next.expect("nobody is before it").expect("it goes on"));
        assert!(!paused.is_finished());
        b.go_on();
        assert_eq!(paused.await.expect("no panic"), Ok(true));
    }

    /// Two accounts have two lines: neither's requests nor pauses move the
    /// other's.
    #[tokio::test]
    async fn each_account_has_its_own_line() {
        let (_a, one) = stopper();
        let (_b, other) = stopper();
        let (mut one, mut other) = (one.at(&Turns::default()), other.at(&Turns::default()));
        let _turn = one.turn().await.expect("it goes on");
        one.put_off(Some(&RetryAfter::Delay(Duration::from_hours(1))), 0);
        let turn = tokio::time::timeout(PAUSE, other.turn()).await;
        assert!(turn.is_ok_and(|turn| turn.is_ok_and(|(_, waited)| !waited)));
    }

    /// A step's reads and what it sends share one turn, a pause of the
    /// user's hands it on, and the step is told to read again.
    #[tokio::test]
    async fn a_step_keeps_its_turn_until_it_is_paused() {
        let turns = Turns::default();
        let (a, first) = stopper();
        let (_b, second) = stopper();
        let (mut first, mut second) = (first.at(&turns), second.at(&turns));
        let kept = first.keep().await.expect("it goes on");
        for _ in 0..2 {
            let (_turn, waited) = first.turn().await.expect("it goes on");
            assert!(!waited);
        }
        let early = tokio::time::timeout(MOMENT, second.turn()).await;
        assert!(early.is_err(), "the step is not over");

        a.hold();
        let (one, other) = tokio::join!(first.turn(), async {
            let other = tokio::time::timeout(PAUSE, second.turn()).await;
            a.go_on();
            other.is_ok_and(|turn| turn.is_ok())
        });
        assert!(other, "a paused step holds nothing up");
        let (turn, waited) = one.expect("it goes on");
        assert!(waited);
        assert!(first.lost());
        assert!(!first.lost(), "it is told once");
        drop((turn, kept));

        let step = first.keep().await.expect("it goes on");
        drop(step);
        let _turn = second.turn().await.expect("it goes on");
        assert!(!first.lost(), "a step that is over lost nothing");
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

    /// Who ends the work is told each step that may have been done, also one
    /// whose report nobody has read, and no request goes out after that.
    #[test]
    fn an_end_knows_what_went_out() {
        let (stopper, stop) = stopper();
        let later = stop.step(4);
        stop.send_out(&[0, 1]).expect("it goes on");
        later.send_out(&[0]).expect("it goes on");
        stop.tell(1, Way::PutOff);
        assert_eq!(stopper.end(), BTreeSet::from([0, 4]));
        assert_eq!(later.send_out(&[1]), Err(Failure::Stopped));
        assert_eq!(stopper.end(), BTreeSet::from([0, 4]));
    }

    #[test]
    fn a_pause_is_rounded_up() {
        assert_eq!(millis(Duration::from_micros(1)), 1);
        assert_eq!(millis(Duration::from_millis(7)), 7);
    }
}
