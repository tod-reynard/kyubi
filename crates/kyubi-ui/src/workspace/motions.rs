// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Animated pictures as they play (D750, D751;
//! [ui-and-keyboard.md, Animated pictures](../../../../docs/ui-and-keyboard.md#animated-pictures)).
//!
//! A picture that may move is drawn through a [`Scene`]: which picture it is,
//! where it is drawn and what is said of its moving. While the frame is
//! painted the scene tells [`Motions`] what holds there, the core says
//! whether the picture plays, holds its frame or stands still
//! (`kyubi_core::animation::motion`), and the frame it has is painted in the
//! place of the still picture.
//!
//! What plays has one task on GPUI's thread. It waits until the pointer or
//! the selection has rested, asks the account's actor for the file
//! (`Command::PlayImage`), and then asks the [`Player`] for one frame after
//! another, each only once the one before it was painted and its time is
//! over. So a picture that nobody sees decodes nothing. One that was not
//! painted in the last frame is forgotten, its task and its file with it.
//!
//! No frame is written anywhere, and no name of a picture or a room is in
//! what is said here.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Action, AnyElement, App, AsyncWindowContext, Bounds, Canvas, Context, EntityId, FocusHandle,
    GlobalElementId, Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement as _,
    MouseButton, MouseMoveEvent, ParentElement as _, Pixels, RenderImage, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, WeakEntity, Window, canvas, div,
    prelude::FluentBuilder as _, relative,
};
use image::Frame;
use kyubi_core::animation::{
    self as rules, AnimatedImages, ImageKind, Motion, MoveFacts, PicturePart, PlayFacts,
};
use kyubi_decoder::film::{Answer, Player, Which};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::previews::{PlayAnswer, PlayWant, PreviewKey};
use kyubi_matrix::account::rows::{RoomKey, RowImage, RowKey, TimelineRow};
use tokio::sync::{Notify, oneshot};

use super::Workspace;
use super::key_tip::Words;
use super::previews::{Place, image_of};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::picture::{Cut, Picture, covered, paint_later, paint_made, paint_now};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled};

pub mod actions {
    //! The action that plays and pauses, as the keymap and the palette name
    //! it.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Play a message's animated image or sticker, or pause it while it
    /// plays. With no arguments, the selected message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct PlayImage {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }
}

/// How long the pointer or the selection rests on a picture before its file
/// is asked for (D751).
const REST: Duration = Duration::from_millis(150);

/// Frames are shown at multiples of this, so that pictures that play side by
/// side are drawn together and not each in a redraw of its own.
const BEAT: Duration = Duration::from_millis(20);

/// Where a picture that may move is drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Spot {
    /// The image or the sticker of a message in a panel.
    Row(u64, RowKey),
    /// A custom emoji in the text of a message in a panel: the text's block,
    /// and which of its pictures.
    Text(u64, RowKey, usize, usize),
    /// A panel's attachment review.
    Review(u64),
    /// The media viewer.
    Viewer,
    /// Anywhere else: the element that draws it, and the picture.
    Element(GlobalElementId, PreviewKey),
}

impl Spot {
    /// The message it belongs to, whose selection plays it.
    const fn message(&self) -> Option<(u64, RowKey)> {
        match self {
            Self::Row(panel, row) | Self::Text(panel, row, ..) => Some((*panel, *row)),
            Self::Review(_) | Self::Viewer | Self::Element(..) => None,
        }
    }
}

/// A picture that may move, as it is drawn in one place.
#[derive(Clone)]
pub(crate) struct Scene {
    motions: Rc<Motions>,
    source: Source,
    facts: MoveFacts,
    /// The place, or none for the element that draws it.
    spot: Option<Spot>,
}

/// Where a picture's frames come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// An image an account can fetch.
    Image(Place),
    /// The attachment that a panel reviews, by its item, which the account
    /// holds.
    Attachment(usize, RoomKey, u64),
}

impl Source {
    const fn account(self) -> usize {
        match self {
            Self::Image((account, ..)) | Self::Attachment(account, ..) => account,
        }
    }

    const fn room(self) -> RoomKey {
        match self {
            Self::Image((_, room, _)) | Self::Attachment(_, room, _) => room,
        }
    }
}

/// What the event of a message says of its image's moving.
pub(super) const fn facts_of(image: &RowImage) -> MoveFacts {
    MoveFacts {
        stated: image.moves,
        learned: None,
        part: if image.sticker {
            PicturePart::Sticker
        } else {
            PicturePart::Image
        },
        kind: image.kind,
    }
}

/// The same of an image without a message.
pub(super) const UNSAID: MoveFacts = MoveFacts {
    stated: None,
    learned: None,
    part: PicturePart::Image,
    kind: ImageKind::Other,
};

/// The same of a custom emoji, of which nothing is said.
const EMOJI: MoveFacts = MoveFacts {
    part: PicturePart::Emoji,
    ..UNSAID
};

/// Why a picture that was to play does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// Its file stands still.
    Still,
    /// Its file waits for a press.
    Held,
    /// It is too large.
    TooLarge,
    /// The window has no room for one more of these pixels a side.
    Full(u32, u32),
    /// Its file could not be fetched or decoded.
    Failed,
}

impl Refusal {
    /// What the status line says after a press.
    const fn words(self) -> &'static str {
        match self {
            Self::Still => "This picture does not move",
            Self::Held => "The settings hold this animation back",
            Self::TooLarge => "This animation is too large to play",
            Self::Full(..) => "Too many animations are open. Scroll some of them away first",
            Self::Failed => "The animation could not be loaded",
        }
    }
}

/// A picture on the screen that may move.
struct Entry {
    source: Source,
    /// The frame of the window that last painted it.
    seen: u64,
    /// The last press on it.
    pressed: Option<bool>,
    /// What it did when a press on its button began.
    began: Option<(Motion, bool)>,
    /// What the core was told and answered when it was last painted.
    facts: Option<PlayFacts>,
    motion: Motion,
    /// What it did on the screen then.
    now: Motion,
    /// Whether it showed every round its file asks for.
    ended: bool,
    /// The device pixels it covers.
    size: (u32, u32),
    /// The frame it shows, the size that was asked for, and its own.
    frame: Option<Shown>,
    /// The number of frames that came, and of the one last painted.
    came: u64,
    painted: u64,
    refused: Option<Refusal>,
    /// The bytes its open animation is counted at.
    holds: Option<u64>,
    /// Whether its task has not come to its end. The task itself is dropped
    /// with the entry, or replaced by the next.
    running: bool,
    task: Option<Task<()>>,
    /// Tells the task that it was painted.
    paint: Rc<Notify>,
}

struct Shown {
    asked: (u32, u32),
    image: Arc<RenderImage>,
}

impl Entry {
    fn new(source: Source, seen: u64) -> Self {
        Self {
            source,
            seen,
            pressed: None,
            began: None,
            facts: None,
            motion: Motion::Still,
            now: Motion::Still,
            ended: false,
            size: (0, 0),
            frame: None,
            came: 0,
            painted: 0,
            refused: None,
            holds: None,
            running: false,
            task: None,
            paint: Rc::default(),
        }
    }

    /// Whether its task is at work on it.
    const fn runs(&self) -> bool {
        self.running && self.task.is_some()
    }

    /// Goes back to the still picture: what plays next starts anew.
    fn rest(&mut self) {
        self.ended = false;
        self.refused = None;
        self.close();
        self.frame = None;
    }

    /// Ends its task and closes its file.
    fn close(&mut self) {
        self.task = None;
        self.running = false;
        self.holds = None;
    }
}

/// What a picture's place draws beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Marks {
    /// The badge, which plays it.
    pub(super) badge: bool,
    /// The button that pauses it.
    pub(super) pause: bool,
    /// Whether it moves.
    pub(super) moving: bool,
}

#[derive(Default)]
struct Inner {
    /// The number of the window's frame at hand.
    frame: u64,
    spots: HashMap<Spot, Entry>,
    /// Whether a picture's file proved to move, by the account that read it:
    /// one account's reading says nothing to another.
    learned: HashMap<(usize, PreviewKey), bool>,
    /// The time the beats are counted from.
    since: Option<Instant>,
}

/// The pictures of a window that may move.
pub(super) struct Motions {
    workspace: WeakEntity<Workspace>,
    inner: RefCell<Inner>,
}

impl Motions {
    pub(super) fn new(cx: &Context<'_, Workspace>) -> Rc<Self> {
        Rc::new(Self {
            workspace: cx.weak_entity(),
            inner: RefCell::default(),
        })
    }

    /// Begins the window's next frame: what the last one did not paint is
    /// closed, and forgotten with what was pressed on it.
    pub(super) fn begin(&self) {
        let mut inner = self.inner.borrow_mut();
        let last = inner.frame;
        inner.spots.retain(|_, entry| entry.seen >= last);
        inner.frame = last.wrapping_add(1);
    }

    /// Closes whatever plays: the window shows another workspace, and this one
    /// is not drawn again until it comes back.
    pub(super) fn close(&self) {
        self.inner.borrow_mut().spots.clear();
    }

    /// Remembers whether a picture's file proved to move.
    pub(super) fn learn(&self, (account, _, preview): Place, moves: bool) {
        let mut inner = self.inner.borrow_mut();
        inner.learned.insert((account, preview), moves);
    }

    /// Drops what is known and what plays of a removed account.
    pub(super) fn forget_account(&self, account: usize) {
        let mut inner = self.inner.borrow_mut();
        inner.learned.retain(|(of, _), _| *of != account);
        inner
            .spots
            .retain(|_, entry| entry.source.account() != account);
    }

    /// Forgets what the picture at `spot` did, for another in its place.
    pub(super) fn forget(&self, spot: &Spot) {
        self.inner.borrow_mut().spots.remove(spot);
    }

    /// `facts` with what the file proved to be.
    fn known(&self, source: Source, facts: MoveFacts) -> MoveFacts {
        let Source::Image((account, _, preview)) = source else {
            return facts;
        };
        let learned = self
            .inner
            .borrow()
            .learned
            .get(&(account, preview))
            .copied();
        MoveFacts {
            learned: learned.or(facts.learned),
            ..facts
        }
    }

    /// Whether a press would try to play a picture.
    pub(super) fn playable(&self, source: Source, facts: MoveFacts) -> bool {
        rules::worth_trying(self.known(source, facts), true)
    }

    /// What is drawn beside the picture at `spot`.
    pub(super) fn marks(&self, spot: &Spot, source: Source, facts: MoveFacts) -> Marks {
        let known = self.known(source, facts);
        let inner = self.inner.borrow();
        let entry = inner.spots.get(spot).filter(|entry| entry.source == source);
        let (now, ended) = entry.map_or((Motion::Still, false), |e| (e.now, e.ended));
        let pause = entry
            .and_then(|entry| entry.facts)
            .is_some_and(|facts| rules::shows_pause(facts, now, ended));
        Marks {
            badge: rules::shows_badge(known, now, ended),
            pause,
            moving: now == Motion::Plays && !ended,
        }
    }

    /// What the picture at `spot` does, for a snapshot: `plays`, `holds`,
    /// `ended` or `still`.
    pub(super) fn state(&self, spot: &Spot) -> &'static str {
        let inner = self.inner.borrow();
        match inner.spots.get(spot).map(|entry| (entry.now, entry.ended)) {
            Some((Motion::Plays, true)) => "ended",
            Some((Motion::Plays, false)) => "plays",
            Some((Motion::Holds, _)) => "holds",
            Some((Motion::Still, _)) | None => "still",
        }
    }

    /// Notes what the picture at `spot` does as a press on its button begins:
    /// the press may make its window the active one, and the picture play,
    /// before it ends.
    pub(super) fn press_begins(&self, spot: &Spot) {
        if let Some(entry) = self.inner.borrow_mut().spots.get_mut(spot) {
            entry.began = Some((entry.now, entry.ended));
        }
    }

    /// Plays or pauses the picture at `spot`, as the core answers the press.
    /// `false` where it is not on the screen.
    pub(super) fn press(&self, spot: &Spot) -> bool {
        let mut inner = self.inner.borrow_mut();
        let Some(entry) = inner.spots.get_mut(spot) else {
            return false;
        };
        let (now, ended) = entry.began.take().unwrap_or((entry.now, entry.ended));
        let play = rules::press(now, ended);
        entry.pressed = Some(play);
        if play && (entry.ended || !entry.runs()) {
            entry.close();
            entry.ended = false;
        }
        entry.refused = None;
        true
    }

    /// Paints the frame the picture of `scene` shows over `bounds`, and has it
    /// go on as the core says. `None` leaves the place to its still picture.
    fn frame(
        self: &Rc<Self>,
        scene: &Scene,
        spot: &Spot,
        (bounds, size): (Bounds<Pixels>, (u32, u32)),
        pointed: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let workspace = self.workspace.upgrade()?;
        let ws = workspace.read(cx);
        let source = scene.source;
        let viewer = matches!(spot, Spot::Viewer);
        let seen = window.content_mask().bounds.intersect(&bounds);
        let facts = PlayFacts {
            viewer,
            setting: ws.animated_images_in(source.account(), source.room()),
            pressed: None,
            pointed,
            selected: spot
                .message()
                .is_some_and(|(panel, row)| ws.selects(panel, row)),
            active: window.is_window_active(),
            covered: ws.viewer.is_some(),
            on_screen: !seen.is_empty(),
            reduced_motion: cx.reduce_motion(),
        };
        if !facts.on_screen {
            return None;
        }
        let known = self.known(source, scene.facts);
        let view = window.current_view();
        let mut inner = self.inner.borrow_mut();
        let frame = inner.frame;
        let (playing, held) = open(&inner.spots, spot);
        let entry = inner
            .spots
            .entry(spot.clone())
            .or_insert_with(|| Entry::new(source, frame));
        if entry.source != source {
            *entry = Entry::new(source, frame);
        }
        entry.seen = frame;
        entry.size = size;
        let facts = PlayFacts {
            pressed: entry.pressed,
            ..facts
        };
        let motion = rules::motion(facts);
        let before = (entry.now, entry.facts);
        entry.facts = Some(facts);
        entry.motion = motion;
        if motion == Motion::Still {
            entry.rest();
        }
        if let Some(Refusal::Full(width, height)) = entry.refused
            && rules::admitted(playing, held, width, height)
        {
            entry.refused = None;
        }
        let pressed = entry.pressed == Some(true);
        if motion == Motion::Plays
            && !entry.runs()
            && !entry.ended
            && entry.refused.is_none()
            && rules::worth_trying(known, pressed)
        {
            let asked = Asked {
                want: PlayWant {
                    // An attachment has none, and is not asked for by it.
                    preview: match source {
                        Source::Image((_, _, preview)) => preview,
                        Source::Attachment(..) => PreviewKey(0),
                    },
                    room: source.room(),
                    facts: known,
                    pressed: pressed || viewer,
                    by_itself: !pressed && !viewer && !facts.pointed && !facts.selected,
                },
                source,
                pressed,
                viewer,
                rests: !viewer && !pressed && facts.setting != AnimatedImages::Always,
            };
            let playing = Playing {
                motions: Rc::downgrade(self),
                spot: spot.clone(),
                asked,
            };
            entry.running = true;
            entry.task = Some(window.spawn(cx, async move |cx| playing.play(cx).await));
        }
        let shown = entry.frame.as_ref().map(|shown| Arc::clone(&shown.image));
        entry.now = match (&shown, motion) {
            (None, _) => Motion::Still,
            (Some(_), motion) => motion,
        };
        if shown.is_some() {
            entry.painted = entry.came;
        }
        entry.paint.notify_one();
        // The badge and the pause button were drawn by what held before.
        let changed = before.0 != entry.now
            || before
                .1
                .is_none_or(|before| before.pointed != facts.pointed);
        drop(inner);
        if changed {
            cx.defer(move |cx| cx.notify(view));
        }
        shown
    }

    /// Notes how the picture at `spot` came to its end. What to say of it, if
    /// a press asked for it.
    fn over(
        &self,
        spot: &Spot,
        asked: Asked,
        outcome: Result<(), Refusal>,
    ) -> Option<&'static str> {
        let mut inner = self.inner.borrow_mut();
        let entry = inner.spots.get_mut(spot)?;
        entry.running = false;
        entry.holds = None;
        // The press may have come while it was asked for without one.
        let pressed = asked.pressed || entry.pressed == Some(true);
        let refused = match outcome {
            // What it showed stays, and a press begins anew.
            Err(why) if entry.frame.is_none() => why,
            Ok(()) | Err(_) => {
                entry.ended = true;
                return None;
            }
        };
        if matches!(refused, Refusal::Held) && pressed && !asked.pressed {
            // The next frame asks again, for the press.
            return None;
        }
        entry.refused = Some(refused);
        pressed.then(|| refused.words())
    }

    /// Takes in `player` for the picture at `spot`, if the window has room for
    /// it.
    fn admit(&self, spot: &Spot, asked: Asked, player: &Player) -> Result<(), Refusal> {
        let (width, height) = player.size();
        let mut inner = self.inner.borrow_mut();
        let (playing, held) = if asked.viewer {
            (0, 0)
        } else {
            open(&inner.spots, spot)
        };
        if !rules::admitted(playing, held, width, height) {
            return Err(Refusal::Full(width, height));
        }
        if let Some(entry) = inner.spots.get_mut(spot) {
            entry.holds = Some(player.holds());
        }
        Ok(())
    }

    fn proved(&self, source: Source, moves: bool) {
        if let Source::Image(place) = source {
            self.learn(place, moves);
        }
    }

    /// The size the picture at `spot` is drawn at, and what tells that it was
    /// painted.
    fn asks_for(&self, spot: &Spot) -> Option<((u32, u32), Rc<Notify>)> {
        let inner = self.inner.borrow();
        let entry = inner.spots.get(spot)?;
        Some((entry.size, Rc::clone(&entry.paint)))
    }

    /// The first beat from `at` on.
    fn beat(&self, at: Instant) -> Instant {
        let since = *self.inner.borrow_mut().since.get_or_insert(at);
        let past = at.saturating_duration_since(since).as_nanos();
        let over = past.checked_rem(BEAT.as_nanos()).unwrap_or(0);
        if over == 0 {
            return at;
        }
        let rest = BEAT.as_nanos().saturating_sub(over);
        at + Duration::from_nanos(u64::try_from(rest).unwrap_or(0))
    }

    /// Takes a frame for the picture at `spot`. `false` where it is gone.
    fn came(&self, spot: &Spot, asked: (u32, u32), image: Arc<RenderImage>) -> bool {
        let mut inner = self.inner.borrow_mut();
        let Some(entry) = inner.spots.get_mut(spot) else {
            return false;
        };
        entry.frame = Some(Shown { asked, image });
        entry.came = entry.came.wrapping_add(1);
        true
    }

    /// Which frame to ask for now that the picture at `spot` was painted: the
    /// next where it plays; the same again where it holds one that was made
    /// for another size; none yet otherwise. `own` is the file's size, which
    /// nothing is made larger than.
    fn goes_on(&self, spot: &Spot, own: (u32, u32)) -> Option<Which> {
        let inner = self.inner.borrow();
        let entry = inner.spots.get(spot)?;
        let made = |(width, height): (u32, u32)| (width.min(own.0), height.min(own.1));
        let shown = entry.frame.as_ref().map(|shown| made(shown.asked));
        if entry.painted != entry.came {
            None
        } else if entry.motion == Motion::Plays {
            Some(Which::Next)
        } else if shown != Some(made(entry.size)) {
            Some(Which::Again)
        } else {
            None
        }
    }
}

/// Why and how a picture's file is asked for.
#[derive(Clone, Copy)]
struct Asked {
    want: PlayWant,
    source: Source,
    pressed: bool,
    viewer: bool,
    rests: bool,
}

/// One picture's task. It holds the pictures weakly, since they hold the task:
/// a workspace that goes takes its animations with it.
struct Playing {
    motions: Weak<Motions>,
    spot: Spot,
    asked: Asked,
}

impl Playing {
    /// Plays the picture until it ends or its entry is dropped, and this with
    /// it.
    async fn play(&self, cx: &mut AsyncWindowContext) {
        if self.asked.rests {
            cx.background_executor().timer(REST).await;
        }
        let outcome = match self.open(cx).await {
            Ok(player) => self.roll(&player, cx).await,
            Err(why) => Err(why),
        };
        let Some(motions) = self.motions.upgrade() else {
            return;
        };
        let words = motions.over(&self.spot, self.asked, outcome);
        let _closed = cx.update(|window, cx| {
            if let Some(words) = words {
                let _gone = motions.workspace.update(cx, |ws, cx| ws.say(words, cx));
            }
            window.refresh();
        });
    }

    /// Asks the account for the picture's file, and opens it.
    async fn open(&self, cx: &mut AsyncWindowContext) -> Result<Player, Refusal> {
        let asked = self.asked;
        let answer = {
            let motions = self.motions.upgrade().ok_or(Refusal::Failed)?;
            let (done, answer) = oneshot::channel();
            let sent = motions.workspace.update(cx, |ws, _| {
                let account = asked.source.account();
                let model = ws.accounts.get(account).filter(|m| !m.removed)?;
                let command = match asked.source {
                    Source::Image(_) => Command::PlayImage {
                        want: asked.want,
                        done,
                    },
                    Source::Attachment(_, _, item) => Command::PlayAttachment { item, done },
                };
                model.handle.command(command).ok()
            });
            if !matches!(sent, Ok(Some(()))) {
                return Err(Refusal::Failed);
            }
            answer
        };
        let answer = answer.await;
        let motions = self.motions.upgrade().ok_or(Refusal::Failed)?;
        let player = match answer {
            Ok(PlayAnswer::Playing(player)) => player,
            Ok(PlayAnswer::Still) => {
                motions.proved(asked.source, false);
                return Err(Refusal::Still);
            }
            Ok(PlayAnswer::Held) => return Err(Refusal::Held),
            Ok(PlayAnswer::TooLarge) => return Err(Refusal::TooLarge),
            Ok(PlayAnswer::Failed) | Err(_) => return Err(Refusal::Failed),
        };
        motions.proved(asked.source, true);
        motions.admit(&self.spot, asked, &player).map(|()| player)
    }

    /// Shows one frame after another, each once the one before was painted
    /// and its time is over.
    async fn roll(&self, player: &Player, cx: &mut AsyncWindowContext) -> Result<(), Refusal> {
        let clock = cx.background_executor().clone();
        let mut which = Which::Next;
        // When the frame that is shown has been long enough, by the file's own
        // times: the beats that frames are shown at do not add up to a delay.
        let mut until: Option<Instant> = None;
        while let Some((size, paint)) = self.motions.upgrade().and_then(|m| m.asks_for(&self.spot))
        {
            let (done, answer) = oneshot::channel();
            player.ask(which, size, move |answer| {
                let _given_up = done.send(answer);
            });
            let shown = match answer.await {
                Ok(Answer::Frame(shown)) => shown,
                Ok(Answer::Ended) => return Ok(()),
                Ok(Answer::Failed) | Err(_) => return Err(Refusal::Failed),
            };
            if which == Which::Next {
                let now = clock.now();
                // One that is late by more than a beat is not caught up with.
                let due = until.filter(|until| now <= *until + BEAT).unwrap_or(now);
                let at = self.motions.upgrade().map(|m| m.beat(due.max(now)));
                if let Some(at) = at.filter(|at| *at > now) {
                    clock.timer(at.saturating_duration_since(now)).await;
                }
                until = Some(due + Duration::from_millis(shown.lasts.into()));
            }
            let image = Arc::new(RenderImage::new(vec![Frame::new(shown.bgra)]));
            let motions = self.motions.upgrade();
            if !motions.is_some_and(|m| m.came(&self.spot, size, image)) {
                return Ok(());
            }
            let _closed = cx.update(|window, _| window.refresh());
            loop {
                paint.notified().await;
                let Some(motions) = self.motions.upgrade() else {
                    return Ok(());
                };
                if let Some(next) = motions.goes_on(&self.spot, player.size()) {
                    which = next;
                    break;
                }
            }
        }
        Ok(())
    }
}

/// How many animations the window has open beside the one at `spot`, and the
/// bytes they are counted at. The media viewer's is not among them (D751).
fn open(spots: &HashMap<Spot, Entry>, spot: &Spot) -> (u32, u64) {
    let others = spots
        .iter()
        .filter(|(at, _)| !matches!(at, Spot::Viewer) && *at != spot);
    others
        .filter_map(|(_, entry)| entry.holds)
        .fold((0, 0), |(count, held), holds| {
            (count.saturating_add(1), held.saturating_add(holds))
        })
}

impl Scene {
    /// The image of a message in panel `p`.
    pub(super) fn row(
        motions: &Rc<Motions>,
        p: u64,
        key: RowKey,
        at: Place,
        image: &RowImage,
    ) -> Self {
        Self {
            motions: Rc::clone(motions),
            source: Source::Image(at),
            facts: facts_of(image),
            spot: Some(Spot::Row(p, key)),
        }
    }

    /// The custom emoji at `at`, wherever it is drawn.
    pub(super) fn emoji(motions: &Rc<Motions>, at: Place) -> Self {
        Self {
            motions: Rc::clone(motions),
            source: Source::Image(at),
            facts: EMOJI,
            spot: None,
        }
    }

    /// The same picture as it is drawn at `spot`.
    pub(super) fn at(&self, spot: Spot) -> Self {
        Self {
            spot: Some(spot),
            ..self.clone()
        }
    }

    /// The picture of `source` in the attachment review or the media viewer.
    pub(super) fn of(motions: &Rc<Motions>, source: Source, facts: MoveFacts, spot: Spot) -> Self {
        Self {
            motions: Rc::clone(motions),
            source,
            facts,
            spot: Some(spot),
        }
    }

    /// What is drawn beside it.
    pub(super) fn marks(&self) -> Marks {
        self.spot.as_ref().map_or_else(Marks::default, |spot| {
            self.motions.marks(spot, self.source, self.facts)
        })
    }

    /// Remembers whether its file proved to move.
    pub(super) fn learn(&self, moves: bool) {
        self.motions.proved(self.source, moves);
    }

    /// Plays or pauses it; or why it does neither.
    pub(super) fn press(&self) -> Result<(), &'static str> {
        if !self.motions.playable(self.source, self.facts) {
            return Err("Refused: this picture does not move");
        }
        let pressed = self
            .spot
            .as_ref()
            .is_some_and(|spot| self.motions.press(spot));
        pressed
            .then_some(())
            .ok_or("Refused: the picture is not on the screen")
    }

    /// The frame to paint over `bounds` in the place of the still picture,
    /// where there is one. `pointed` says whether the pointer is on it.
    pub(super) fn frame(
        &self,
        bounds: Bounds<Pixels>,
        pointed: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let size = covered(bounds, window)?;
        let spot = match (&self.spot, self.source) {
            (Some(spot), _) => spot.clone(),
            (None, Source::Image((_, _, preview))) => {
                window.with_global_id("motion".into(), |id, _| Spot::Element(id.clone(), preview))
            }
            (None, Source::Attachment(..)) => return None,
        };
        let motions = Rc::clone(&self.motions);
        motions.frame(self, &spot, (bounds, size), pointed, window, cx)
    }
}

/// How the still picture of one that may move is made at the size it is drawn
/// at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Made {
    /// While the frame waits, for a small picture.
    Now,
    /// Off the main thread, for one too large for that.
    Later,
}

/// A canvas that paints `picture` as `crate::picture::pictured` does, or the
/// frame it shows while it plays.
pub(super) fn moving(picture: Rc<Picture>, scene: Scene, cut: Cut, made: Made) -> Canvas<Hitbox> {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox: Hitbox, window, cx| {
            let pointed = watched(&hitbox, window);
            if let Some(image) = scene.frame(bounds, pointed, window, cx) {
                paint_made(image, cut, bounds, window);
            } else if made == Made::Now {
                paint_now(&picture, cut, bounds, window);
            } else if let Some(size) = covered(bounds, window) {
                paint_later(&picture, size, cut, bounds, window, cx);
            }
        },
    )
}

/// Whether the pointer is on `hitbox`, having the view drawn again once that
/// is no longer so.
pub(super) fn watched(hitbox: &Hitbox, window: &mut Window) -> bool {
    let on = |hitbox: &Hitbox, window: &Window| {
        hitbox.is_hovered(window) && (cfg!(test) || window.is_window_hovered())
    };
    let was = on(hitbox, window);
    let hitbox = hitbox.clone();
    let view: EntityId = window.current_view();
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase.capture() && on(&hitbox, window) != was {
            cx.notify(view);
        }
    });
    was
}

impl Workspace {
    /// The `messages.media.animated_images` that holds in `room` of account
    /// `account`, as its actor resolved it for the panel that is open. While
    /// it has not, nothing moves there that was not pressed (AM-8).
    pub(super) fn animated_images_in(&self, account: usize, room: RoomKey) -> AnimatedImages {
        rules::animated_images(true, self.features.animated_images(account, room), None)
    }

    /// The button over a picture `width` by `height` design pixels large that
    /// may move: the badge, which plays it, or while it plays unasked and the
    /// pointer is on it, one that pauses it. `keys` is where its key is
    /// looked for.
    pub(super) fn play_button(
        &self,
        id: &str,
        scene: &Scene,
        (width, height): (f32, f32),
        action: Box<dyn Action>,
        keys: Vec<FocusHandle>,
    ) -> Option<AnyElement> {
        let marks = scene.marks();
        let (name, label, which) = match marks {
            Marks { badge: true, .. } => ("play", "Play animation", Icon::Play),
            Marks { pause: true, .. } => ("pause", "Pause animation", Icon::Pause),
            _ => return None,
        };
        let t = &self.tokens;
        let named = action.boxed_clone();
        let tip = self.key_tip_in(Words::say(label), keys, move |_| vec![named.boxed_clone()]);
        let begins = scene.clone();
        let hover = t.border;
        let id = format!("{id}.{name}");
        let selector = id.clone();
        // A small picture has room for the sign and not for the word.
        let roomy = width >= 80. && height >= 48.;
        let inset = if roomy { 6. } else { 1. };
        Some(
            div()
                .id(SharedString::from(id.clone()))
                .debug_selector(move || selector)
                .role(Role::Button)
                .aria_label(label)
                .tooltip(tip)
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    // The press is the button's, and not the picture's too.
                    cx.stop_propagation();
                    if let Some(spot) = &begins.spot {
                        begins.motions.press_begins(spot);
                    }
                })
                .pressable(id, move |_, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    window.dispatch_action(action.boxed_clone(), cx);
                })
                .cursor_pointer()
                .absolute()
                .left(scaled(inset))
                .bottom(scaled(inset))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(4.))
                .px(scaled(5.))
                .py(scaled(2.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.divider)
                .hover(move |d| d.border_color(hover))
                .bg(t.surface_raised)
                .text_color(t.text)
                .text_size(scaled(10.5))
                .line_height(relative(1.3))
                .child(icon(which, 11.).text_color(t.text))
                // What people call any moving picture, whatever its format.
                .when(roomy && marks.badge, |d| d.child("GIF"))
                .into_any_element(),
        )
    }

    /// The image of the message `panel` and `row` name, or of the selected
    /// one, as it is drawn there.
    fn scene_of(&self, panel: Option<u64>, row: Option<u64>) -> Result<Scene, &'static str> {
        let (panel, account, room, row) = self.find_message(panel, row)?;
        let image = image_of(row).ok_or("Refused: the message has no image")?;
        let place = (account, room, image.preview);
        if self.preview_picture(place).is_none() {
            return Err("Refused: the image is not loaded");
        }
        Ok(Scene::row(
            &self.motions,
            panel.raw(),
            row.key,
            place,
            &image,
        ))
    }

    /// `timeline::PlayImage`: plays a message's animated image, or pauses it.
    pub(super) fn play_image(&mut self, action: &actions::PlayImage, cx: &mut Context<'_, Self>) {
        let done = self
            .scene_of(action.panel, action.row)
            .and_then(|scene| scene.press());
        self.status = done.err().map(Into::into);
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether [`actions::PlayImage`] would do something with the selected
    /// message.
    pub(super) fn may_play_selected(&self) -> bool {
        self.scene_of(None, None)
            .is_ok_and(|scene| scene.motions.playable(scene.source, scene.facts))
    }

    /// What the menu of message `row` in `panel` calls the action, where the
    /// message has an image that may move.
    pub(super) fn play_offered(&self, panel: u64, row: RowKey) -> Option<&'static str> {
        let scene = self.scene_of(Some(panel), Some(row.0)).ok()?;
        let playable = scene.motions.playable(scene.source, scene.facts);
        // An image that nobody says moves is offered it only once its file
        // proved to, or every photograph's menu would have it.
        let likely = rules::worth_trying(scene.motions.known(scene.source, scene.facts), false);
        let moving = scene.marks().moving;
        (playable && likely).then_some(if moving {
            "Pause animation"
        } else {
            "Play animation"
        })
    }

    /// What the image of message `row` in panel `p` does, for a snapshot;
    /// none for one that nothing says moves.
    pub(super) fn motion_state(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<&'static str> {
        let image = image_of(row)?;
        let scene = Scene::row(
            &self.motions,
            p,
            row.key,
            (account, room, image.preview),
            &image,
        );
        rules::worth_trying(self.motions.known(scene.source, scene.facts), false)
            .then(|| self.motions.state(&Spot::Row(p, row.key)))
    }

    /// Whether message `row` is the selected one of panel `p`, while its list
    /// has the keys.
    fn selects(&self, p: u64, row: RowKey) -> bool {
        self.selection_shown(p)
            && self
                .panel_numbered(p)
                .and_then(|panel| self.message_panel(panel))
                .and_then(|at| self.selected_row_in(at))
                == Some(row)
    }
}
