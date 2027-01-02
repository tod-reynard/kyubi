// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A file that plays: a thread that asks the confined process for one thing
//! after another, what waits to be seen and heard, and where it is.
//!
//! The file arrives through a [`Source`], which may still be fetching it. A
//! [`Playback`] is what the interface holds: it asks for the picture of now,
//! and pauses and jumps. A sound card asks [`Feed::fill`] for samples from a
//! thread of its own. When what is shown, heard or asked for is
//! `kyubi_core::playing::clock`'s to say, and which bytes the process gets
//! `kyubi_core::playing::arriving`'s, behind the source.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kyubi_core::playing::clock::{
    Clock, Piece, Played, Waiting, WayBack, asks, due, goes_silent, is_done, is_short, jump,
    picture_before, plays, silent_until, sound_at, tenth, time_of, way_back,
};

use crate::client::{
    Bytes, Ender, Given, Jumped, Next, NotPlayed, Picture, Player, Players, Sound,
};
use crate::wire::{About, CHANNELS, Size};

/// How long a wait for bytes lasts before it is looked at whether anybody
/// still wants them.
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// How long the speakers may take to open. After that the file plays without
/// them, since a sound server that hangs must not keep its pictures back.
const SPEAKERS_OPEN: Duration = Duration::from_secs(3);

/// What has become of a file that is fetched while it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// More of it may come.
    Coming,
    /// All of it is there, and nothing changes about it any more.
    Whole,
    /// No more of it comes, though there would be more. What is there goes on.
    Lost,
    /// Nothing of it is given any more, and what waits to be seen of it is not
    /// shown either.
    Refused(NotPlayed),
}

/// A file, of which more may arrive.
pub trait Source: Send + Sync {
    /// Its size in bytes, as far as anybody said.
    fn size(&self) -> Option<u64>;
    /// The bytes from `at`, at most `most`, as
    /// `kyubi_core::playing::arriving::Arriving::share` has it.
    fn part(&self, at: u64, most: u32) -> Part;
    /// What has become of it.
    fn standing(&self) -> Standing;
    /// Returns once more arrived, or after `most`.
    fn wait(&self, most: Duration);
}

/// What a [`Source`] gives.
#[derive(Debug)]
pub enum Part {
    /// These, never none.
    Bytes(Vec<u8>),
    /// The file ends before.
    NoMore,
    /// They are not there yet.
    Later,
    /// Nothing, now or later: the file is not to be played.
    Never,
}

/// How many moments of pictures are remembered, to step back to.
const SEEN: usize = 256;

/// Opens the way to the speakers for a [`Feed`], and keeps it open while it
/// lives. `None` where there is none, and the file plays without sound.
pub type Speakers = Box<dyn FnOnce(Feed) -> Option<Box<dyn std::any::Any + Send>> + Send>;

/// What there is to show of a file now.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown {
    /// The picture to be on screen from now on, if it is another than when this
    /// was last asked.
    pub picture: Option<Picture>,
    /// Where the file is, in microseconds.
    pub position: u64,
    /// Whether it is meant to go on, though it may wait for its bytes.
    pub plays: bool,
    /// Whether it is over. To go on, it starts anew.
    pub done: bool,
    /// Whether it lacks what is to be seen or heard next, and waits for it.
    pub waits: bool,
    /// What is known of the file, once it is open.
    pub about: Option<About>,
    /// Whether the rest of the file doesn't come, so that it ends early.
    pub lost: bool,
    /// Why nothing more comes, if something went wrong.
    pub failed: Option<NotPlayed>,
}

struct State {
    clock: Clock,
    fit: Size,
    about: Option<About>,
    /// The moment of the picture on screen.
    on_screen: Option<u64>,
    /// That picture, until it is taken.
    fresh: Option<Picture>,
    /// Whether `on_screen` is of the place the file is at.
    shown: bool,
    pictures: VecDeque<Picture>,
    /// The moments of the last pictures on screen and of those skipped, the
    /// latest last.
    seen: VecDeque<u64>,
    /// The picture from which a step back was made last, and how often in a
    /// row that led nowhere.
    stuck: (u64, u32),
    picture_bytes: u64,
    sounds: VecDeque<Heard>,
    /// How much of all sound waits, in moments of sound.
    waiting_sound: u64,
    /// Up to which moment of sound the card was given everything.
    given: u64,
    /// Whether the file went on in silence, and no sound came since.
    silent: bool,
    /// Whether there is a card.
    card: bool,
    volume: f32,
    /// The process said that no more comes.
    over: bool,
    /// Where to go on.
    jump: Option<u64>,
    /// The place is the one the next thing comes from.
    lost: bool,
    /// The moment of the last thing that came.
    last: u64,
    failed: Option<NotPlayed>,
    closed: bool,
}

/// A piece of sound of which the first moments may be gone.
struct Heard {
    sound: Sound,
    from: u64,
    gone: u64,
}

impl Heard {
    fn len(&self) -> u64 {
        (self.sound.samples.len() / CHANNELS) as u64
    }

    fn left(&self) -> u64 {
        self.len().saturating_sub(self.gone)
    }

    fn piece(&self) -> Piece {
        let from = self.from.saturating_add(self.gone);
        Piece {
            from,
            end: from.saturating_add(self.left()),
        }
    }
}

impl State {
    /// A file at its start that plays, of which nothing is known yet.
    fn new(fit: Size) -> Self {
        let mut clock = Clock::at_start();
        clock.run(0);
        Self {
            clock,
            fit,
            about: None,
            on_screen: None,
            fresh: None,
            shown: false,
            pictures: VecDeque::new(),
            seen: VecDeque::new(),
            stuck: (0, 0),
            picture_bytes: 0,
            sounds: VecDeque::new(),
            waiting_sound: 0,
            given: 0,
            silent: false,
            card: false,
            volume: 1.0,
            over: false,
            jump: None,
            lost: false,
            last: 0,
            failed: None,
            closed: false,
        }
    }

    fn waiting(&self) -> Waiting {
        Waiting {
            over: self.over,
            video: self.about.is_some_and(|a| a.picture.is_some()),
            pictures: self.pictures.len(),
            picture_bytes: self.picture_bytes,
            audio: self.hears(),
            sound: time_of(self.waiting_sound),
            silent: self.silent,
        }
    }

    /// Whether the sound card leads.
    fn hears(&self) -> bool {
        self.card && self.about.is_some_and(|a| a.sound)
    }

    /// Goes to the next picture, if it is there.
    fn step(&mut self, now: u64) {
        let Some(at) = self.pictures.front().map(|p| moment(p.at)) else {
            return;
        };
        self.placed(at, now);
        self.show(now);
    }

    /// Where the picture before the one on screen is.
    fn step_back(&mut self, now: u64) -> u64 {
        let at = self.on_screen.unwrap_or_else(|| self.clock.position(now));
        while self.seen.back().is_some_and(|seen| *seen >= at) {
            self.seen.pop_back();
        }
        self.stuck = match self.stuck {
            (from, tries) if from == at => (at, tries.saturating_add(1)),
            _ => (at, 0),
        };
        let after = self.pictures.front().map(|p| moment(p.at));
        picture_before(at, self.seen.back().copied(), after, self.stuck.1)
    }

    /// The moment of the last picture that waits.
    fn until(&self) -> u64 {
        self.pictures.back().map_or(0, |p| moment(p.at))
    }

    /// Nothing more comes of the file. One that is not what was sent, or is too
    /// large, is not seen or heard any more either.
    fn fail(&mut self, why: NotPlayed) {
        if self.failed.is_some() {
            return;
        }
        self.failed = Some(why);
        if matches!(why, NotPlayed::Altered | NotPlayed::TooLarge) {
            self.fresh = None;
            self.forget();
        }
        self.over = true;
    }

    fn forget(&mut self) {
        self.pictures.clear();
        self.picture_bytes = 0;
        self.sounds.clear();
        self.waiting_sound = 0;
        self.silent = false;
        self.shown = false;
        self.over = false;
    }

    /// The file is at `to` now, with nothing there yet.
    fn placed(&mut self, to: u64, now: u64) {
        self.clock.jumped(to, now);
        self.given = sound_at(i64::try_from(to).unwrap_or(i64::MAX));
    }

    fn came(&mut self, next: Next, now: u64) {
        let at = match &next {
            Next::Picture(picture) => picture.at,
            Next::Sound(sound) => sound.at,
            Next::End | Next::Interrupted => 0,
        };
        match next {
            Next::Picture(picture) => {
                self.picture_bytes += picture.pixels.len() as u64;
                self.pictures.push_back(picture);
            }
            // Nobody will ever take it.
            Next::Sound(_) if !self.hears() => {}
            Next::Sound(sound) => {
                let heard = Heard {
                    from: sound_at(sound.at),
                    gone: 0,
                    sound,
                };
                self.waiting_sound += heard.left();
                self.silent = false;
                self.sounds.push_back(heard);
            }
            Next::End => {
                self.over = true;
                self.lost = false;
            }
            // Only a jump makes that, which comes next.
            Next::Interrupted => return,
        }
        if !self.over {
            self.last = moment(at);
        }
        if std::mem::take(&mut self.lost) {
            self.placed(moment(at), now);
        }
        if !self.hears() {
            self.clock.there(self.until(), now);
        }
    }

    /// Puts the picture of now on screen, and drops those before it.
    fn show(&mut self, now: u64) {
        let position = self.clock.position(now);
        let times: Vec<i64> = self.pictures.iter().map(|p| p.at).collect();
        let Some(index) = due(&times, position, self.shown) else {
            return;
        };
        for picture in self.pictures.drain(..=index) {
            self.picture_bytes -= picture.pixels.len() as u64;
            if self.seen.len() == SEEN {
                self.seen.pop_front();
            }
            self.seen.push_back(moment(picture.at));
            self.on_screen = Some(moment(picture.at));
            self.fresh = Some(picture);
        }
        self.shown = true;
    }

    /// Fills `out`, which the card plays `behind` microseconds from now.
    fn fill(&mut self, out: &mut [f32], behind: u64, now: u64) {
        out.fill(0.0);
        if !self.clock.runs() || !self.hears() {
            return;
        }
        let before = self.given;
        let channels = CHANNELS;
        let mut rest = out;
        loop {
            let room = (rest.len() / channels) as u64;
            if room == 0 {
                break;
            }
            let next = self.sounds.front().map(Heard::piece);
            let silent = goes_silent(&self.waiting());
            self.silent |= silent;
            let until = silent_until(self.until(), behind);
            match plays(self.given, next, silent, until, room) {
                Played::Late => {
                    if let Some(late) = self.sounds.pop_front() {
                        self.waiting_sound -= late.left();
                    }
                }
                Played::Sound { skip, len } => {
                    let Some(first) = self.sounds.front_mut() else {
                        break;
                    };
                    let from = index(first.gone + skip) * channels;
                    let count = index(len) * channels;
                    let (to, after) = rest.split_at_mut(count);
                    if let Some(samples) = first.sound.samples.get(from..from + count) {
                        for (to, sample) in to.iter_mut().zip(samples) {
                            *to = sample * self.volume;
                        }
                    }
                    rest = after;
                    first.gone += skip + len;
                    self.waiting_sound -= skip + len;
                    self.given = self.given.saturating_add(len);
                    if first.left() == 0 {
                        self.sounds.pop_front();
                    }
                }
                Played::Silence { len } => {
                    rest = rest.split_at_mut(index(len) * channels).1;
                    self.given = self.given.saturating_add(len);
                }
                Played::Nothing => break,
            }
        }
        let from = time_of(before).saturating_sub(behind);
        self.clock.heard(from, time_of(self.given), now);
    }
}

/// A picture's moment. A damaged file has some before its start.
fn moment(at: i64) -> u64 {
    u64::try_from(at).unwrap_or(0)
}

/// A count that fits a buffer in memory.
fn index(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

struct Shared {
    source: Arc<dyn Source>,
    /// Ends the process.
    ender: Ender,
    state: Mutex<State>,
    /// Something changed that the thread waits for.
    wake: Condvar,
    since: Instant,
}

impl Shared {
    fn new(source: Arc<dyn Source>, state: State) -> Arc<Self> {
        Arc::new(Self {
            source,
            ender: Ender::default(),
            state: Mutex::new(state),
            wake: Condvar::new(),
            since: Instant::now(),
        })
    }

    /// What there is of the file, for one who takes from it. It can turn out
    /// altered while its process works, and nothing more is taken then.
    fn checked(&self) -> MutexGuard<'_, State> {
        let mut state = self.state();
        if let Standing::Refused(why) = self.source.standing() {
            state.fail(why);
        }
        state
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The system's time, in microseconds.
    fn now(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    /// Whether the thread's question has nobody waiting any more. A jump waits
    /// until the file is open.
    fn called_off(&self) -> bool {
        let state = self.state();
        state.closed || (state.about.is_some() && state.jump.is_some())
    }
}

/// What a sound card asks for samples.
#[derive(Clone)]
pub struct Feed(Arc<Shared>);

impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feed").finish_non_exhaustive()
    }
}

impl Feed {
    /// Fills `out` with left and right in turn, [`crate::wire::RATE`] times a
    /// second. It is heard `behind` from now.
    pub fn fill(&self, out: &mut [f32], behind: Duration) {
        let behind = u64::try_from(behind.as_micros()).unwrap_or(u64::MAX);
        let now = self.0.now();
        let mut state = self.0.checked();
        state.fill(out, behind, now);
        // Nobody may look, as at a window that is hidden, and pictures that
        // pile up would leave no room for sound.
        state.show(now);
        drop(state);
        self.0.wake.notify_all();
    }

    /// The card is gone: the file goes on without it. A system can say so long
    /// after the file ended, and nothing changes then.
    pub fn gone(&self) {
        let now = self.0.now();
        let mut state = self.0.checked();
        if state.closed || state.failed.is_some() {
            return;
        }
        state.card = false;
        state.sounds.clear();
        state.waiting_sound = 0;
        if state.about.is_some_and(|a| a.picture.is_none()) {
            state.fail(NotPlayed::NoSpeakers);
        }
        let until = state.until();
        state.clock.there(until, now);
        drop(state);
        self.0.wake.notify_all();
    }
}

/// The bytes of a source for the process, until nobody waits for them.
struct Reading(Arc<Shared>);

impl Bytes for Reading {
    fn give(&mut self, at: u64, most: u32) -> Given {
        let Self(shared) = self;
        loop {
            if shared.state().closed {
                return Given::Interrupted;
            }
            match shared.source.part(at, most) {
                Part::Bytes(bytes) => return Given::Bytes(bytes),
                Part::NoMore => return Given::NoMore,
                Part::Never => return Given::Interrupted,
                Part::Later if shared.called_off() => return Given::Interrupted,
                Part::Later => shared.source.wait(LOOK_AGAIN),
            }
        }
    }
}

/// A file that plays. Dropping it ends its process.
pub struct Playback(Arc<Shared>);

impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playback").finish_non_exhaustive()
    }
}

impl Playback {
    /// Plays `source` from its start, with pictures no larger than `fit`, and
    /// calls `changed` when something is there that was not.
    ///
    /// # Errors
    ///
    /// When there is no thread for it.
    pub fn start(
        players: Players,
        source: Arc<dyn Source>,
        fit: Size,
        speakers: Speakers,
        changed: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Shared::new(source, State::new(fit));
        let playback = Self(Arc::clone(&shared));
        std::thread::Builder::new()
            .name("playing".to_owned())
            .spawn(move || {
                play(&players, &shared, speakers, &changed);
                changed();
            })?;
        Ok(playback)
    }

    /// A file without a process, of which everything is there: what is seen
    /// of it is `pictures`, in the order of their moments. For tests of what
    /// draws one.
    #[cfg(feature = "scripted")]
    #[must_use]
    pub fn scripted(about: About, pictures: Vec<Picture>) -> Self {
        Self::scripted_part(about, pictures, Standing::Whole)
    }

    /// The same of a file of which `standing` says whether it is whole.
    #[cfg(feature = "scripted")]
    #[must_use]
    pub fn scripted_part(about: About, pictures: Vec<Picture>, standing: Standing) -> Self {
        let mut state = State::new(about.picture.unwrap_or(Size {
            width: 2,
            height: 2,
        }));
        state.about = Some(about);
        for picture in pictures {
            state.came(Next::Picture(picture), 0);
        }
        state.came(Next::End, 0);
        Self(Shared::new(Arc::new(Nothing(standing)), state))
    }

    /// The same of one that ended with `why`.
    #[cfg(feature = "scripted")]
    #[must_use]
    pub fn scripted_failure(why: NotPlayed) -> Self {
        let mut state = State::new(Size {
            width: 2,
            height: 2,
        });
        state.fail(why);
        Self(Shared::new(Arc::new(Nothing(Standing::Whole)), state))
    }

    /// What there is to show now.
    #[must_use]
    pub fn shown(&self) -> Shown {
        let now = self.0.now();
        let mut state = self.0.checked();
        state.show(now);
        let shown = Shown {
            picture: state.fresh.take(),
            position: state.clock.position(now),
            plays: state.clock.runs(),
            done: is_done(&state.waiting()),
            waits: state.failed.is_none()
                && (state.about.is_none() || is_short(&state.waiting(), state.shown)),
            about: state.about,
            lost: self.0.source.standing() == Standing::Lost,
            failed: state.failed,
        };
        drop(state);
        self.0.wake.notify_all();
        shown
    }

    /// Goes on, or stops where it is. A file that is over starts anew.
    pub fn play(&self, plays: bool) {
        let now = self.0.now();
        let mut state = self.0.state();
        if plays {
            state.clock.run(now);
        } else {
            state.clock.pause(now);
        }
        let done = is_done(&state.waiting());
        drop(state);
        if plays && done {
            self.jump_to(0);
        }
    }

    /// Jumps so many microseconds forward or back.
    pub fn jump(&self, by: i64) {
        let now = self.0.now();
        let state = self.0.state();
        let from = state.clock.position(now);
        let length = state.about.and_then(|a| a.duration);
        drop(state);
        self.jump_to(jump(from, by, length));
    }

    /// Jumps to so many tenths of the file, if its length is known.
    pub fn tenth(&self, tenths: u8) {
        let length = self.0.state().about.and_then(|a| a.duration);
        if let Some(length) = length {
            self.jump_to(tenth(length, tenths));
        }
    }

    /// Stops, and shows the next picture or the one before.
    pub fn step(&self, forward: bool) {
        let now = self.0.now();
        let mut state = self.0.state();
        if state.failed.is_some() {
            return;
        }
        state.clock.pause(now);
        if forward {
            state.step(now);
        } else {
            let to = state.step_back(now);
            state.forget();
            state.placed(to, now);
            state.jump = Some(to);
        }
        drop(state);
        self.0.wake.notify_all();
    }

    /// Jumps to a moment, in microseconds.
    pub fn jump_to(&self, to: u64) {
        let now = self.0.now();
        let mut state = self.0.state();
        if state.failed.is_some() {
            return;
        }
        state.seen.clear();
        state.forget();
        state.placed(to, now);
        state.jump = Some(to);
        drop(state);
        self.0.wake.notify_all();
    }

    /// How loud it is, from 0 to 1.
    pub fn volume(&self, volume: f32) {
        self.0.state().volume = volume.clamp(0.0, 1.0);
    }

    /// The room for its pictures, from the next one on.
    pub fn fit(&self, fit: Size) {
        self.0.state().fit = fit;
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.0.state().closed = true;
        self.0.wake.notify_all();
        self.0.ender.end();
    }
}

/// The bytes of a file without a process.
#[cfg(feature = "scripted")]
struct Nothing(Standing);

#[cfg(feature = "scripted")]
impl Source for Nothing {
    fn size(&self) -> Option<u64> {
        None
    }

    fn part(&self, _at: u64, _most: u32) -> Part {
        Part::Never
    }

    fn standing(&self) -> Standing {
        self.0
    }

    fn wait(&self, _most: Duration) {}
}

/// What the thread does next.
enum Turn {
    Jump(u64),
    Next(Size),
    Stop,
    Refused(NotPlayed),
}

/// Waits until there is something to do.
fn turn(shared: &Shared) -> Turn {
    let mut state = shared.state();
    loop {
        if state.closed {
            return Turn::Stop;
        }
        // It can turn out altered while the process wants nothing of it.
        let standing = shared.source.standing();
        if let Standing::Refused(why) = standing {
            return Turn::Refused(why);
        }
        if state.failed.is_some() {
            return Turn::Stop;
        }
        if let Some(to) = state.jump.take() {
            return Turn::Jump(to);
        }
        if asks(&state.waiting()) {
            return Turn::Next(state.fit);
        }
        state = if standing == Standing::Coming {
            let woken = shared.wake.wait_timeout(state, LOOK_AGAIN);
            woken.unwrap_or_else(PoisonError::into_inner).0
        } else {
            let woken = shared.wake.wait(state);
            woken.unwrap_or_else(PoisonError::into_inner)
        };
    }
}

/// Plays the file until nobody wants it any more.
fn play(players: &Players, shared: &Arc<Shared>, speakers: Speakers, changed: &dyn Fn()) {
    let mut card = None;
    if let Err(why) = plays_on(players, shared, speakers, &mut card, changed) {
        // The process knows less of the file than what fetches it.
        let why = match shared.source.standing() {
            Standing::Refused(why) => why,
            Standing::Coming | Standing::Whole | Standing::Lost => why,
        };
        shared.state().fail(why);
    }
    // Only now, since a card that is gone says so.
    drop(card);
}

/// What the speakers' opening gives, to be kept while the file plays.
type Card = Option<Box<dyn std::any::Any + Send>>;

/// Opens the speakers, as long as somebody waits for the file and they take no
/// longer than they may. Those that open too late close again.
fn open_speakers(shared: &Arc<Shared>, speakers: Speakers) -> Card {
    let feed = Feed(Arc::clone(shared));
    let (opened, card) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("speakers".to_owned())
        .spawn(move || {
            let _nobody_waits = opened.send(speakers(feed));
        })
        .ok()?;
    let from = Instant::now();
    while from.elapsed() < SPEAKERS_OPEN && !shared.state().closed {
        match card.recv_timeout(LOOK_AGAIN) {
            Ok(card) => return card,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

fn plays_on(
    players: &Players,
    shared: &Arc<Shared>,
    speakers: Speakers,
    card: &mut Card,
    changed: &dyn Fn(),
) -> Result<(), NotPlayed> {
    let reading = Box::new(Reading(Arc::clone(shared)));
    let (mut player, about) = players.open_until(&shared.ender, reading, shared.source.size())?;
    if about.sound {
        *card = open_speakers(shared, speakers);
    }
    if card.is_none() && about.picture.is_none() {
        return Err(NotPlayed::NoSpeakers);
    }
    // The card plays nothing before it is told that there is something.
    let mut state = shared.state();
    state.card = card.is_some();
    state.about = Some(about);
    drop(state);
    changed();
    // Whether the process knows where it is in the file.
    let mut placed = true;
    loop {
        match turn(shared) {
            Turn::Stop => return Ok(()),
            Turn::Refused(why) => return Err(why),
            Turn::Jump(to) => {
                let jumped = go(&mut player, to, &mut placed, shared)?;
                let mut state = shared.state();
                if state.jump.is_none() && !state.closed {
                    match jumped {
                        // Its bytes are not given any more.
                        Jumped::Interrupted => return Err(NotPlayed::Refused),
                        Jumped::Nowhere => state.lost = true,
                        Jumped::There => {}
                    }
                }
            }
            Turn::Next(fit) => {
                let next = player.next(fit)?;
                placed &= next != Next::Interrupted;
                let now = shared.now();
                let mut state = shared.state();
                if state.jump.is_none() && !state.closed {
                    if next == Next::Interrupted {
                        return Err(NotPlayed::Refused);
                    }
                    // What it sent is not taken from one that was given up
                    // meanwhile.
                    if state.failed.is_none() {
                        state.came(next, now);
                    }
                }
            }
        }
        changed();
    }
}

/// Goes to a moment, or back to a place that the process can go on from.
/// `Nowhere` says that the file is not where it was asked for.
fn go(
    player: &mut Player,
    to: u64,
    placed: &mut bool,
    shared: &Shared,
) -> Result<Jumped, NotPlayed> {
    let last = shared.state().last;
    let (mut at, mut asked) = (to, true);
    loop {
        match player.seek(at)? {
            Jumped::Interrupted => {
                *placed = false;
                return Ok(Jumped::Interrupted);
            }
            Jumped::There => {
                *placed = true;
                return Ok(if asked {
                    Jumped::There
                } else {
                    Jumped::Nowhere
                });
            }
            Jumped::Nowhere => match way_back(*placed, at, asked, last) {
                WayBack::GoesOn => return Ok(Jumped::Nowhere),
                WayBack::To { at: back } => (at, asked) = (back, false),
                WayBack::Ends => return Err(NotPlayed::Refused),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000;

    fn state(card: bool) -> State {
        let size = Size {
            width: 2,
            height: 2,
        };
        State {
            about: Some(About {
                duration: None,
                picture: Some(size),
                sound: true,
            }),
            card,
            ..State::new(size)
        }
    }

    fn picture(at: u64) -> Next {
        Next::Picture(Picture {
            at: i64::try_from(at).expect("small"),
            size: Size {
                width: 2,
                height: 2,
            },
            pixels: vec![0; 16],
        })
    }

    /// Sound of `ms` milliseconds from `at` on, each sample `value`.
    fn sound(at: u64, ms: usize, value: f32) -> Next {
        Next::Sound(Sound {
            at: i64::try_from(at).expect("small"),
            samples: vec![value; ms * 48 * CHANNELS],
        })
    }

    /// Plays 10 milliseconds at a time until `end`, and gives what was heard
    /// and the moments of the pictures seen, each with the time.
    fn run(state: &mut State, end: u64) -> (Vec<f32>, Vec<(u64, i64)>) {
        let (mut heard, mut seen) = (Vec::new(), Vec::new());
        let mut now = 0;
        while now < end {
            let mut out = [9.0; 480 * CHANNELS];
            state.fill(&mut out, 0, now);
            heard.push(out[0]);
            state.show(now);
            if let Some(picture) = state.fresh.take() {
                seen.push((now, picture.at));
            }
            now += 10_000;
        }
        (heard, seen)
    }

    /// Sound that begins half a second after the pictures, and one that ends
    /// before them, leave no picture out: each is seen at its moment.
    #[test]
    fn pictures_go_on_before_and_after_the_sound() {
        let mut state = state(true);
        for step in 0..15 {
            state.came(picture(step * SECOND / 10), 0);
        }
        state.came(sound(SECOND / 2, 500, 0.5), 0);
        state.came(Next::End, 0);
        let (heard, seen) = run(&mut state, 2 * SECOND);
        // It is heard within 20 milliseconds of its moment (VP-19).
        assert!(heard[..48].iter().all(|s| *s == 0.0));
        assert!(
            heard[50..98]
                .iter()
                .all(|s| s.to_bits() == 0.5_f32.to_bits())
        );
        assert!(heard[100..].iter().all(|s| *s == 0.0));
        let moments: Vec<i64> = seen.iter().map(|(_, at)| *at).collect();
        assert_eq!(moments, (0..15).map(|n| n * 100_000).collect::<Vec<_>>());
        for (now, at) in seen {
            assert!(now.abs_diff(u64::try_from(at).expect("positive")) <= 20_000);
        }
        assert!(is_done(&state.waiting()));
    }

    /// A file whose sound ends before its last picture ends too, however far the
    /// card is behind and wherever that picture is between two moments of sound,
    /// as in every film with 24 pictures a second (B1681).
    #[test]
    fn a_file_ends_whose_sound_ends_before_its_pictures() {
        for behind in [0, 7_000, 30_000, 200_000] {
            for rate in [24_000, 25_000, 29_970, 30_000, 60_000] {
                let mut state = state(true);
                for step in 0..30 {
                    state.came(picture(step * 1_000 * SECOND / rate), 0);
                }
                let last = state.until();
                state.came(sound(0, 300, 0.5), 0);
                state.came(Next::End, 0);
                let mut now = 0;
                while !is_done(&state.waiting()) {
                    assert!(now < 2 * SECOND, "{behind} behind, {rate}: it stands");
                    let mut out = [0.0; 480 * CHANNELS];
                    state.fill(&mut out, behind, now);
                    state.show(now);
                    now += 10_000;
                }
                assert_eq!(state.on_screen, Some(last));
            }
        }
    }

    /// A video of 3840 by 2160 with 60 pictures a second plays through at its
    /// speed, though only five of its pictures may wait and a card is behind for
    /// longer than they last (B1683): with sound to its end, where it ends
    /// early, and where it pauses. None of it is left out as long as the
    /// process gives it that far ahead, as `SOUND_AHEAD` in `c/player.c` has it.
    /// Nor does the process have to answer at once: a picture comes only once
    /// the card has asked again (B1870).
    #[test]
    fn large_pictures_never_stand_before_a_slow_card() {
        const AHEAD: u64 = 500_000;
        const LENGTH: u64 = SECOND;
        let large = |at: u64| {
            Next::Picture(Picture {
                at: i64::try_from(at).expect("small"),
                size: Size {
                    width: 3840,
                    height: 2160,
                },
                pixels: vec![0; 3840 * 2160 * 4],
            })
        };
        for (name, silent) in [
            ("sound to its end", LENGTH..LENGTH),
            ("sound that ends early", SECOND / 5..LENGTH),
            ("sound that pauses", SECOND / 5..SECOND * 4 / 5),
        ] {
            for behind in [0, 90_000, 200_000, 500_000] {
                let mut state = state(true);
                // What the process gives next: pieces of 20 milliseconds of
                // sound, so far ahead of the pictures.
                let (mut pictures, mut sounds) = (0_u64, 0_u64);
                let (mut now, mut heard, mut seen) = (0, 0, 0);
                let mut asked = true;
                while !is_done(&state.waiting()) {
                    while asked && asks(&state.waiting()) {
                        let at = pictures * SECOND / 60;
                        let next = if sounds < LENGTH && (sounds <= at + AHEAD || at >= LENGTH) {
                            let from = sounds;
                            sounds += 20_000;
                            if silent.contains(&from) {
                                continue;
                            }
                            sound(from, 20, 0.5)
                        } else if at < LENGTH {
                            pictures += 1;
                            large(at)
                        } else {
                            Next::End
                        };
                        let is_picture = matches!(next, Next::Picture(_));
                        state.came(next, now);
                        if is_picture {
                            break;
                        }
                    }
                    asked = asks(&state.waiting());
                    let mut out = [0.0; 480 * CHANNELS];
                    state.fill(&mut out, behind, now);
                    heard += out.iter().filter(|s| **s != 0.0).count() / CHANNELS;
                    state.show(now);
                    seen += usize::from(state.fresh.take().is_some());
                    now += 10_000;
                    assert!(
                        now <= LENGTH + behind + 100_000,
                        "{name}, {behind} behind: at {} of {LENGTH}",
                        state.clock.position(now)
                    );
                }
                let sound = index((LENGTH - (silent.end - silent.start)) * 48 / 1000);
                assert_eq!(heard, sound, "{name}, {behind} behind");
                assert!(seen >= 55, "{name}, {behind} behind: {seen} pictures");
            }
        }
    }

    /// While sound may still come, the file waits for it, and does not make up
    /// for that afterwards.
    #[test]
    fn it_stands_while_its_sound_loads() {
        let mut state = state(true);
        state.came(picture(0), 0);
        state.came(picture(SECOND / 10), 0);
        state.came(sound(0, 50, 0.5), 0);
        run(&mut state, SECOND);
        assert_eq!(state.clock.position(SECOND), 50_000);
        state.came(sound(50_000, 100, 0.25), SECOND);
        let mut out = [0.0; 480 * CHANNELS];
        state.fill(&mut out, 0, SECOND);
        assert_eq!(out[0].to_bits(), 0.25_f32.to_bits());
        assert_eq!(state.clock.position(SECOND + 5_000), 55_000);
    }

    /// Sound that comes for a moment that is over is not heard, and the file
    /// doesn't go back.
    #[test]
    fn late_sound_does_not_take_the_file_back() {
        let mut state = state(true);
        state.placed(SECOND, 0);
        state.came(sound(0, 500, 0.1), 0);
        state.came(sound(SECOND / 2, 1000, 0.2), 0);
        let mut out = [0.0; 480 * CHANNELS];
        state.fill(&mut out, 0, 0);
        assert_eq!(out[0].to_bits(), 0.2_f32.to_bits());
        assert_eq!(state.clock.position(10_000), SECOND + 10_000);
        assert_eq!(state.waiting_sound, 490 * 48);
    }

    /// However small its pictures are, no more than so many wait of a file whose
    /// sound never comes, which then goes on without it.
    #[test]
    fn only_so_many_pictures_wait() {
        let mut state = state(true);
        let mut taken = 0;
        while asks(&state.waiting()) {
            state.came(picture(taken * 1000), 0);
            taken += 1;
            assert!(taken <= 1024);
        }
        assert_eq!(taken, 1024);
        let mut out = [0.0; 480 * CHANNELS];
        state.fill(&mut out, 0, 0);
        assert_eq!(state.clock.position(5_000), 5_000);
    }

    /// The card says how far it is behind, and the pictures follow what is
    /// heard, not what it was given.
    #[test]
    fn a_picture_waits_for_the_speakers() {
        let mut state = state(true);
        state.came(sound(0, 1000, 0.5), 0);
        let mut out = [0.0; 480 * CHANNELS];
        for step in 0..20 {
            state.fill(&mut out, 40_000, step * 10_000);
        }
        assert_eq!(state.clock.position(190_000), 150_000);
        assert_eq!(state.clock.position(190_000 + 60_000), 200_000);
    }

    /// Without a card the pictures say how far the file goes, and its sound is
    /// not kept.
    #[test]
    fn a_file_plays_without_a_card() {
        let mut state = state(false);
        for step in 0..4 {
            state.came(picture(step * 100_000), 0);
        }
        state.came(sound(0, 1000, 0.5), 0);
        assert_eq!(state.waiting_sound, 0);
        assert_eq!(state.clock.position(SECOND), 300_000);
        state.show(SECOND);
        assert_eq!(state.on_screen, Some(300_000));
        assert!(asks(&state.waiting()));
    }

    /// A pause keeps the place, and the card gets silence.
    #[test]
    fn a_pause_is_silent_and_stands() {
        let mut state = state(true);
        state.came(sound(0, 1000, 0.5), 0);
        let mut out = [0.0; 480 * CHANNELS];
        state.fill(&mut out, 0, 0);
        state.clock.pause(5_000);
        state.fill(&mut out, 0, 10_000);
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(state.clock.position(SECOND), 5_000);
        state.clock.run(SECOND);
        state.fill(&mut out, 0, SECOND);
        assert_eq!(out[0].to_bits(), 0.5_f32.to_bits());
    }

    /// A step goes on by one picture and stands there, and one back leads to
    /// where the picture before was, or as far back as the next is ahead.
    #[test]
    fn a_step_is_one_picture() {
        let mut state = state(false);
        for at in [0, 40_000, 90_000, 120_000, 160_000] {
            state.came(picture(at), 0);
        }
        state.show(0);
        state.clock.pause(0);
        for at in [40_000, 90_000, 120_000] {
            state.step(5);
            assert_eq!(state.on_screen, Some(at));
            assert_eq!(state.clock.position(SECOND), at);
        }
        assert_eq!(state.step_back(5), 90_000);
        // Nothing is known of what was before.
        state.seen.clear();
        assert_eq!(state.step_back(5), 120_000 - 80_000);
        assert_eq!(state.step_back(5), 0, "twice as far, as that led nowhere");
        state.stuck = (0, 0);
        assert_eq!(state.step_back(5), 120_000 - 40_000);
    }
}
