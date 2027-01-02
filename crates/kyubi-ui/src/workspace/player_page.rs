// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A video in the media viewer (D851;
//! [ui-and-keyboard.md, Media viewer](../../../../docs/ui-and-keyboard.md#media-viewer)):
//! its picture, the bar with its time under it, and what is said while it
//! can't go on.
//!
//! A [`Playback`] plays it, in a process that can reach nothing, from the
//! bytes the account is still fetching. This page asks it for the picture of
//! now each time the display is ready for another frame, and draws only when
//! something it shows has changed. Which picture that is, where a key leads
//! and where the picture stands are `kyubi_core::playing`'s.

use std::cell::Cell;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement as _, MouseButton, MouseDownEvent, ParentElement as _, Pixels, Point, RenderImage,
    Role, StatefulInteractiveElement as _, Styled as _, Task, Window, canvas, div,
    prelude::FluentBuilder as _, px, relative,
};
use image::{Frame, RgbaImage};
use kyubi_core::playing::view::{filled, moment_on_bar};
use kyubi_matrix::account::downloads::NotFetched;
use kyubi_matrix::account::streams::Streamed;
use kyubi_player::wire::Size;
use kyubi_player::{NotPlayed, Picture, Playback, Source as _};
use tokio::sync::Notify;

use super::Workspace;
use super::media_viewer::{MediaViewer, Shown, actions};
use super::previews::in_words;
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::picture::paint_frame;
use crate::theme::{OUTLINE, PILL, RADIUS_CONTROL, RADIUS_SMALL, Tokens, scaled, spaced};

/// How far a jump key goes, in microseconds.
const JUMP: i64 = 5_000_000;
/// How much a volume key changes, in hundredths.
const LOUDER: i8 = 10;
/// How long a video may stand before the page says that it loads. A jump to a
/// place that is here takes less.
const PATIENCE: Duration = Duration::from_millis(300);
/// From how many bytes on a video that has not begun is said to need more.
const MANY: u64 = 4_000_000;

/// Starts a file that plays: what it reads, the room for its pictures, and what
/// is called when something is there.
type Start = dyn Fn(Streamed, Size, Box<dyn Fn() + Send>) -> io::Result<Playback>;

/// How the window plays files. The binary sets it, since only it knows the
/// player's program and the speakers.
pub struct Plays(Rc<Start>);

impl Plays {
    /// Plays files by `start`.
    pub fn new(
        start: impl Fn(Streamed, Size, Box<dyn Fn() + Send>) -> io::Result<Playback> + 'static,
    ) -> Self {
        Self(Rc::new(start))
    }
}

impl Global for Plays {}

/// How loud files play, for as long as kyubi runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Volume {
    /// In hundredths.
    pub(super) level: u8,
    pub(super) muted: bool,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: 100,
            muted: false,
        }
    }
}

impl Volume {
    fn by(self, by: i8) -> Self {
        Self {
            level: self.level.saturating_add_signed(by).min(100),
            muted: false,
        }
    }

    /// The same for a sound in its message, which shows no volume: loud
    /// enough to be heard.
    pub(super) const fn audible(self) -> Self {
        Self {
            level: if self.level < 10 { 10 } else { self.level },
            muted: false,
        }
    }

    /// What the samples are multiplied by. The ear hears loudness by its
    /// logarithm, which a square comes close to.
    fn factor(self) -> f32 {
        if self.muted {
            return 0.;
        }
        let part = f32::from(self.level) / 100.;
        part * part
    }
}

/// What is drawn of a video but its picture. The page is drawn anew when it
/// changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Drawn {
    /// Tenths of a second, as fine as a short video's bar moves.
    tenths: u64,
    plays: bool,
    done: bool,
    loads: bool,
    /// How much is here, in hundred thousands of bytes.
    here: u64,
    /// Whether the rest of it doesn't come.
    lost: bool,
    failed: Option<NotPlayed>,
}

/// Which bar the mouse holds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Bar {
    Time,
    Volume,
}

/// A video that is open.
pub(super) struct Page {
    playback: Playback,
    /// How much of it is here, and its size.
    here: Rc<dyn Fn() -> u64>,
    size: Option<u64>,
    picture: Option<Arc<RenderImage>>,
    /// The size of its pictures, upright.
    of: Option<(u32, u32)>,
    length: Option<u64>,
    position: u64,
    drawn: Drawn,
    /// Since when it stands for want of what comes next.
    stands: Option<Instant>,
    /// Where it was before the jump that it waits for.
    back: Option<u64>,
    /// The room it was last told of.
    fit: Size,
    bars: [Rc<Cell<Bounds<Pixels>>>; 2],
    held: Option<Bar>,
    /// Whether the next frame looks again.
    looking: bool,
    /// Looks when something came.
    _news: Task<()>,
}

/// Why a video isn't there.
pub(super) fn not_there(why: NotFetched) -> Shown {
    match why {
        NotFetched::Held => Shown::Held,
        NotFetched::Failed => Shown::Failed,
        NotFetched::Altered => Shown::Unplayable(NotPlayed::Altered),
    }
}

/// What is said of a video that can't be played: in short, and why.
pub(super) const fn words(why: NotPlayed) -> (&'static str, &'static str) {
    match why {
        NotPlayed::Altered => (
            "This video was stopped",
            "What arrived is not what was sent: its checksum differs. The server, or something on \
             the way, changed it. Nothing of it was kept.",
        ),
        NotPlayed::Refused => (
            "Kyubi can't play this file",
            "It is damaged, or of a kind Kyubi doesn't know. You can still save it and open it \
             with another program.",
        ),
        NotPlayed::TooLarge => (
            "This file is too large to play here",
            "You can still save it and open it with another program.",
        ),
        NotPlayed::NoSpeakers => (
            "There is nothing to play this with",
            "It holds only sound, and this computer has no speakers that Kyubi can reach.",
        ),
        NotPlayed::Unavailable => (
            "The player did not start",
            "Kyubi's own program for videos is missing, or this computer keeps it from starting.",
        ),
    }
}

/// A moment as minutes and seconds, with hours where there are any.
pub(super) fn clock(moment: u64) -> String {
    let seconds = moment / 1_000_000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The room that `bounds` give a picture, in device pixels.
fn room(bounds: Bounds<Pixels>, window: &Window) -> (u32, u32) {
    let scale = window.scale_factor();
    let side = |side: Pixels| u32::from(gpui::DevicePixels::from(side.scale(scale)));
    (side(bounds.size.width), side(bounds.size.height))
}

/// Where a picture of a video of `of` pixels stands in `stage`.
fn placed(of: (u32, u32), stage: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    let (width, height) = filled(of, room(stage, window));
    let scale = window.scale_factor();
    #[expect(
        clippy::cast_precision_loss,
        reason = "no window has millions of pixels on a side"
    )]
    let side = |side: u32| px(side as f32 / scale);
    let size = gpui::size(side(width), side(height));
    let whole = |at: Pixels| px((f32::from(at) * scale).round() / scale);
    let middle = stage.center();
    Bounds {
        origin: gpui::point(
            whole(middle.x - size.width / 2.),
            whole(middle.y - size.height / 2.),
        ),
        size,
    }
}

/// `picture` as GPUI draws it. Its pixels are in GPUI's order already.
fn frame(picture: Picture) -> Option<Arc<RenderImage>> {
    let Size { width, height } = picture.size;
    let pixels = RgbaImage::from_raw(width, height, picture.pixels)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

impl Page {
    /// Plays `streamed` from its start in the media viewer, whose pictures
    /// have the room `stage` or the whole window. `None` where nothing starts.
    pub(super) fn start(
        streamed: Streamed,
        stage: Bounds<Pixels>,
        volume: Volume,
        window: &Window,
        cx: &mut Context<'_, MediaViewer>,
    ) -> Option<Self> {
        let whole = Bounds::new(Point::default(), window.viewport_size());
        let (width, height) = room(if stage.is_empty() { whole } else { stage }, window);
        let came = Arc::new(Notify::new());
        let news = Arc::clone(&came);
        let news = cx.spawn_in(window, async move |this, cx| {
            loop {
                news.notified().await;
                let looked = this.update_in(cx, MediaViewer::look);
                if looked.is_err() {
                    return;
                }
            }
        });
        Self::plays(streamed, Size { width, height }, volume, came, news, cx)
    }

    /// Plays `streamed` from its start, and tells `came` when something is
    /// there, for which `news` waits.
    pub(super) fn plays(
        streamed: Streamed,
        fit: Size,
        volume: Volume,
        came: Arc<Notify>,
        news: Task<()>,
        cx: &App,
    ) -> Option<Self> {
        let (size, here) = (streamed.size(), streamed.counter());
        let start = Rc::clone(&cx.try_global::<Plays>()?.0);
        let playback = start(streamed, fit, Box::new(move || came.notify_one())).ok()?;
        playback.volume(volume.factor());
        Some(Self {
            playback,
            here: Rc::new(here),
            size,
            picture: None,
            of: None,
            length: None,
            position: 0,
            drawn: Drawn {
                plays: true,
                ..Drawn::default()
            },
            stands: None,
            back: None,
            fit,
            bars: Default::default(),
            held: None,
            looking: false,
            _news: news,
        })
    }

    /// Takes over what there is to show now. Whether that is something else
    /// than before. Time is the executor's, which stands still in a test.
    pub(super) fn look(&mut self, window: &mut Window, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let shown = self.playback.shown();
        let mut news = false;
        if let Some(picture) = shown.picture.and_then(frame) {
            if let Some(old) = self.picture.replace(picture) {
                let _gone = window.drop_image(old);
            }
            news = true;
        }
        if let Some(NotPlayed::Altered | NotPlayed::TooLarge) = shown.failed
            && let Some(old) = self.picture.take()
        {
            // Nothing of it is to be seen any more.
            let _gone = window.drop_image(old);
        }
        if shown.waits && shown.failed.is_none() {
            self.stands.get_or_insert(now);
        } else {
            self.stands = None;
            self.back = None;
        }
        if let Some(about) = shown.about {
            self.of = about.picture.map(|size| (size.width, size.height));
            self.length = about.duration;
        }
        self.position = shown.position;
        let drawn = Drawn {
            tenths: shown.position / 100_000,
            plays: shown.plays && !shown.done,
            done: shown.done,
            loads: self
                .stands
                .is_some_and(|from| now.saturating_duration_since(from) >= PATIENCE),
            here: (self.here)() / 100_000,
            lost: shown.lost,
            failed: shown.failed,
        };
        news |= drawn != self.drawn;
        self.drawn = drawn;
        news
    }

    /// Whether something may change without a word from the player.
    pub(super) fn moves(&self) -> bool {
        let loads = !self.drawn.lost && self.size.is_some_and(|size| (self.here)() < size);
        self.drawn.failed.is_none()
            && (self.drawn.plays && !self.drawn.done || self.stands.is_some() || loads)
    }

    /// Why nothing more comes, if something went wrong.
    pub(super) const fn failed(&self) -> Option<NotPlayed> {
        self.drawn.failed
    }

    /// Where to go on once it is fetched again, if it ended before its end
    /// because the rest didn't come.
    pub(super) fn cut_short(&self) -> Option<u64> {
        (self.drawn.done && self.drawn.lost && self.drawn.failed.is_none()).then_some(self.position)
    }

    /// How much of it came, if no more does.
    pub(super) fn only_part(&self) -> Option<String> {
        let size = self.size.filter(|_| self.drawn.lost)?;
        let here = in_words((self.here)());
        Some(format!("Only {here} of {} arrived", in_words(size)))
    }

    /// Goes to a moment, where one that was cut short had ended.
    pub(super) fn resume(&self, at: u64) {
        self.playback.jump_to(at);
    }

    /// Whether it has no picture yet and may still get one.
    pub(super) const fn waits(&self) -> bool {
        self.picture.is_none() && self.drawn.failed.is_none()
    }

    /// The state's name in a snapshot.
    pub(super) const fn name(&self) -> &'static str {
        match self.drawn {
            Drawn {
                failed: Some(_), ..
            } => "failed",
            Drawn {
                done: true,
                lost: true,
                ..
            } => "cut_short",
            Drawn { done: true, .. } => "done",
            Drawn { loads: true, .. } => "waiting",
            Drawn { plays: true, .. } => "playing",
            _ => "paused",
        }
    }

    /// Where it is and how long it is, in thousandths of a second.
    pub(super) const fn time(&self) -> (u64, Option<u64>) {
        let length = match self.length {
            Some(length) => Some(length / 1000),
            None => None,
        };
        (self.position / 1000, length)
    }

    /// Where its picture is drawn in `stage`, for a press on it.
    pub(super) fn is_on(&self, at: Point<Pixels>, stage: Bounds<Pixels>, window: &Window) -> bool {
        self.of
            .is_none_or(|of| placed(of, stage, window).contains(&at))
    }

    /// Pauses it, or goes on.
    pub(super) fn toggle(&self) {
        self.playback.play(!self.drawn.plays);
    }

    /// Pauses it, for a caller that draws the window anew anyway.
    pub(super) fn pause(&mut self) {
        self.playback.play(false);
        self.drawn.plays = false;
    }

    /// Whether it is meant to go on.
    pub(super) const fn goes_on(&self) -> bool {
        self.drawn.plays
    }

    /// Jumps by so many microseconds.
    pub(super) fn jump(&mut self, by: i64) {
        self.leaves();
        self.playback.jump(by);
    }

    /// Jumps to the place on its bar where it was pressed.
    pub(super) fn jump_on_bar(&mut self, at: Point<Pixels>, window: &Window) {
        self.held = Some(Bar::Time);
        self.hold(at, window);
        self.held = None;
    }

    /// Where the bar with its time is drawn.
    pub(super) fn time_bar(&self) -> Rc<Cell<Bounds<Pixels>>> {
        Rc::clone(&self.bars[Bar::Time as usize])
    }

    /// Notes where it was, before a jump.
    fn leaves(&mut self) {
        if self.back.is_none() {
            self.back = Some(self.position);
        }
    }

    /// Moves the bar the mouse holds to `at`. The volume that means, for that
    /// one.
    fn hold(&mut self, at: Point<Pixels>, window: &Window) -> Option<u8> {
        let held = self.held?;
        let bounds = self.bars[held as usize].get();
        let (width, _) = room(bounds, window);
        let along = Bounds::from_corners(bounds.origin, gpui::point(at.x, bounds.bottom()));
        let along = if at.x <= bounds.left() {
            0
        } else {
            room(along, window).0
        };
        match held {
            Bar::Time => {
                if let Some(length) = self.length {
                    self.leaves();
                    self.playback.jump_to(moment_on_bar(along, width, length));
                }
                None
            }
            Bar::Volume => u8::try_from(moment_on_bar(along, width, 100)).ok(),
        }
    }
}

/// What a key or a button does to a video.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Play {
    /// Pauses it, or goes on.
    Toggle,
    /// Jumps back or on.
    Jump { on: bool },
    /// Jumps to so many tenths.
    Tenth(u8),
    /// Goes to the next picture, or the one before.
    Picture { next: bool },
    /// Louder or quieter.
    Volume { louder: bool },
    /// Turns the sound off or on.
    Mute,
    /// Goes back to where it was before the jump it waits for.
    Return,
}

impl MediaViewer {
    /// Looks at the video that is shown, and again with the next frame while it
    /// moves.
    pub(super) fn look(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Shown::Video(page) = &mut self.shown else {
            return;
        };
        let name = page.name();
        let news = page.look(window, cx);
        let moves = page.moves();
        let again = moves && !std::mem::replace(&mut page.looking, moves);
        let renamed = page.name() != name;
        if again {
            let this = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                let _closed = this.update(cx, |this, cx| {
                    if let Shown::Video(page) = &mut this.shown {
                        page.looking = false;
                    }
                    this.look(window, cx);
                });
            });
        }
        if renamed {
            self.tell(cx);
        } else if news {
            cx.notify();
        }
    }

    /// Does `what` to the video. One that has not been asked for yet starts.
    pub(super) fn play(&mut self, what: Play, window: &mut Window, cx: &mut Context<'_, Self>) {
        if what == Play::Toggle {
            let from = match &self.shown {
                Shown::Poster => Some(None),
                Shown::Video(page) => page.cut_short().map(Some),
                _ => None,
            };
            if let Some(from) = from {
                self.start(from, window, cx);
                return;
            }
        }
        let volume = match what {
            Play::Volume { louder: true } => Some(self.volume(cx).by(LOUDER)),
            Play::Volume { louder: false } => Some(self.volume(cx).by(-LOUDER)),
            Play::Mute => {
                let volume = self.volume(cx);
                Some(Volume {
                    muted: !volume.muted,
                    ..volume
                })
            }
            _ => None,
        };
        if let Some(volume) = volume {
            self.set_volume(volume, cx);
            return;
        }
        let Shown::Video(page) = &mut self.shown else {
            return;
        };
        match what {
            Play::Toggle => page.toggle(),
            Play::Jump { on } => page.jump(if on { JUMP } else { -JUMP }),
            Play::Tenth(tenths) => {
                page.leaves();
                page.playback.tenth(tenths);
            }
            Play::Picture { next } => page.playback.step(next),
            Play::Return => {
                if let Some(back) = page.back.take() {
                    page.playback.jump_to(back);
                }
            }
            Play::Volume { .. } | Play::Mute => {}
        }
        self.look(window, cx);
    }

    pub(super) fn volume(&self, cx: &App) -> Volume {
        self.workspace
            .upgrade()
            .map_or_default(|ws| ws.read(cx).media.volume)
    }

    fn set_volume(&self, volume: Volume, cx: &mut Context<'_, Self>) {
        let _closed = self.workspace.update(cx, |ws, _| ws.media.volume = volume);
        if let Shown::Video(page) = &self.shown {
            page.playback.volume(volume.factor());
        }
        self.tell(cx);
    }

    /// Tells the video how much room its pictures have.
    pub(super) fn fit_video(&mut self, stage: Bounds<Pixels>, window: &Window) {
        let (width, height) = room(stage, window);
        let fit = Size { width, height };
        if let Shown::Video(page) = &mut self.shown
            && page.fit != fit
            && width > 0
            && height > 0
        {
            page.fit = fit;
            page.playback.fit(fit);
        }
    }

    /// Takes a bar in hand.
    fn grab(
        &mut self,
        bar: Bar,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.focus(&self.focus, cx);
        if let Shown::Video(page) = &mut self.shown {
            page.held = Some(bar);
        }
        self.drag_bar(at, window, cx);
    }

    /// Moves the bar in hand, if there is one.
    pub(super) fn drag_bar(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Shown::Video(page) = &mut self.shown else {
            return;
        };
        if page.held.is_none() {
            return;
        }
        if let Some(level) = page.hold(at, window) {
            self.set_volume(
                Volume {
                    level,
                    muted: false,
                },
                cx,
            );
        }
        self.look(window, cx);
    }

    /// Lets go of the bar in hand.
    pub(super) const fn let_go(&mut self) {
        if let Shown::Video(page) = &mut self.shown {
            page.held = None;
        }
    }

    /// The video's part of the window: its picture, and over it what is said
    /// while it stands.
    pub(super) fn render_video(&self, t: &Tokens) -> Vec<AnyElement> {
        let Shown::Video(page) = &self.shown else {
            return Vec::new();
        };
        let mut drawn = Vec::new();
        if let (Some(picture), Some(of)) = (page.picture.clone(), page.of) {
            drawn.push(
                canvas(
                    |_, _, _| {},
                    move |stage, (), window, _| {
                        paint_frame(picture, placed(of, stage, window), window);
                    },
                )
                .absolute()
                .inset_0()
                .into_any_element(),
            );
        }
        if let Some(say) = page.render_words(t, &self.focus) {
            drawn.push(say);
        } else if !page.drawn.plays {
            drawn.push(big_play(t).into_any_element());
        }
        drawn
    }

    /// The row under the video: play or pause, the time, the bar, how much is
    /// here, and the volume.
    pub(super) fn render_bars(
        &self,
        ws: &Entity<Workspace>,
        t: &Tokens,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let Shown::Video(page) = &self.shown else {
            return None;
        };
        if page.drawn.failed.is_some() {
            return None;
        }
        let ws = ws.read(cx);
        let volume = ws.media.volume;
        let small = |id, label, which, action: Box<dyn gpui::Action>| {
            let hover = t.hover;
            Self::button(id, label, action, ws, &self.focus)
                .flex_none()
                .p(scaled(6.))
                .rounded(RADIUS_SMALL)
                .hover(move |d| d.bg(hover))
                .child(icon(which, 16.).text_color(t.text))
        };
        let play = if page.drawn.plays {
            small("play", "Pause", Icon::Pause, Box::new(actions::TogglePlay))
        } else {
            small("play", "Play", Icon::Play, Box::new(actions::TogglePlay))
        };
        let sound = if volume.muted || volume.level == 0 {
            small(
                "mute",
                "Sound on",
                Icon::SoundOff,
                Box::new(actions::ToggleMute),
            )
        } else {
            small("mute", "Mute", Icon::SoundOn, Box::new(actions::ToggleMute))
        };
        let time = said_time(page.position, page.length);
        let here = (page.here)();
        let arrived = page.size.map_or(0., |size| part(here, size));
        let at = page.length.map_or(0., |length| part(page.position, length));
        let bar = Self::bar(Bar::Time, page, (at, arrived), t, cx);
        #[expect(clippy::cast_precision_loss, reason = "seconds, for a screen reader")]
        let seconds = |moment: u64| (moment / 1_000_000) as f64;
        let bar = bar
            .flex_1()
            .min_w_0()
            .aria_label("Place in the video")
            .aria_value(time.clone())
            .aria_numeric_value(seconds(page.position))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(seconds(page.length.unwrap_or(page.position)))
            .accessibility_id("kyubi.media_viewer.time");
        let level = if volume.muted { 0 } else { volume.level };
        let loud = Self::bar(Bar::Volume, page, (f32::from(level) / 100., 0.), t, cx)
            .flex_none()
            .w(scaled(74.))
            .aria_label("Volume")
            .aria_numeric_value(f64::from(level))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .accessibility_id("kyubi.media_viewer.volume");
        let loading = page.size.filter(|size| here < *size).map(|size| {
            let coming = || format!("{} of {} here", in_words(here), in_words(size));
            div()
                .flex_none()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(page.only_part().unwrap_or_else(coming))
        });
        Some(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(10.))
                .px(scaled(12.))
                .py(spaced(5.))
                .border_t(OUTLINE)
                .border_color(t.divider)
                .bg(t.overlay)
                .child(play)
                .child(
                    div()
                        .flex_none()
                        .font_family(crate::assets::MONO)
                        .text_size(scaled(12.))
                        .child(time),
                )
                .child(bar)
                .children(loading)
                .child(sound)
                .child(loud)
                .into_any_element(),
        )
    }

    /// A bar that is filled as far as `parts` say: how far it is, and how much
    /// is here.
    fn bar(
        which: Bar,
        page: &Page,
        parts: (f32, f32),
        t: &Tokens,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = match which {
            Bar::Time => "media-viewer-time",
            Bar::Volume => "media-viewer-volume",
        };
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(Role::Slider)
            .cursor_pointer()
            // Higher than it looks, so that it is easy to hit.
            .py(spaced(8.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.grab(which, event.position, window, cx);
                }),
            )
            .child(track(Rc::clone(&page.bars[which as usize]), parts, t))
    }
}

/// How much `of` is of `all`, for a bar.
pub(super) fn part(of: u64, all: u64) -> f32 {
    if all == 0 {
        return 0.;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "a part of a bar"
    )]
    let part = (of as f64 / all as f64) as f32;
    part.clamp(0., 1.)
}

/// Where a file is and how long it is, in microseconds, as it reads.
pub(super) fn said_time(position: u64, length: Option<u64>) -> String {
    length.map_or_else(
        || clock(position),
        |length| format!("{} / {}", clock(position), clock(length)),
    )
}

/// What is seen of a bar: how far it is, and how much is here, with a knob.
/// Notes where it is drawn in `bounds`.
pub(super) fn track(
    bounds: Rc<Cell<Bounds<Pixels>>>,
    (far, here): (f32, f32),
    t: &Tokens,
) -> gpui::Div {
    let line = |part: f32, colour| {
        div()
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .w(relative(part))
            .rounded(PILL)
            .bg(colour)
    };
    div()
        .relative()
        .w_full()
        .h(scaled(4.))
        .rounded(PILL)
        .bg(t.border)
        .child(
            canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                .absolute()
                .inset_0(),
        )
        .child(line(here, t.text_muted))
        .child(line(far, t.accent))
        .child(
            div()
                .absolute()
                .top(scaled(-3.))
                .left(relative(far))
                .ml(scaled(-5.))
                .size(scaled(10.))
                .rounded(PILL)
                .bg(t.text),
        )
}

/// The large sign to play over a video that stands.
pub(super) fn big_play(t: &Tokens) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(scaled(68.))
        .rounded(PILL)
        .bg(t.overlay)
        .child(icon(Icon::Play, 30.).text_color(t.text))
}

/// A box over the video that says something.
pub(super) fn said(
    first: impl Into<gpui::SharedString>,
    then: Option<String>,
    t: &Tokens,
) -> gpui::Div {
    div()
        .max_w(scaled(460.))
        .px(scaled(18.))
        .py(spaced(14.))
        .rounded(RADIUS_CONTROL)
        .border(OUTLINE)
        .border_color(t.border)
        .bg(t.overlay)
        .flex()
        .flex_col()
        .items_center()
        .gap(scaled(6.))
        .text_center()
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(first.into()),
        )
        .children(then.map(|then| div().text_color(t.text_muted).child(then)))
}

impl Page {
    /// What is said over the video while it can't go on.
    fn render_words(&self, t: &Tokens, focus: &FocusHandle) -> Option<AnyElement> {
        if let Some(why) = self.drawn.failed {
            let (first, then) = words(why);
            return Some(said(first, Some(then.to_owned()), t).into_any_element());
        }
        if self.cut_short().is_some() {
            let then = "Press play to fetch it again and go on from here.";
            let first = "The rest of this video didn't arrive";
            return Some(said(first, Some(then.to_owned()), t).into_any_element());
        }
        if !self.drawn.loads {
            return None;
        }
        let here = (self.here)();
        let here_words = self
            .size
            .map(|size| format!("{} of {} here", in_words(here), in_words(size)));
        let begun = self.of.is_some() || self.length.is_some();
        let (first, then) = if begun {
            (
                format!("Loading up to {}", clock(self.position)),
                here_words.unwrap_or_default(),
            )
        } else {
            let more = (here >= MANY).then_some(
                "Some videos can start only once all of them is here: their table of contents \
                 stands at their end.",
            );
            let then = [here_words, more.map(str::to_owned)];
            let then = then.into_iter().flatten().collect::<Vec<_>>().join(". ");
            ("Loading".to_owned(), then)
        };
        let back = self.back.filter(|_| begun).map(|back| {
            let hover = t.hover;
            let focus = focus.clone();
            div()
                .id("media-viewer-return")
                .debug_selector(|| "media-viewer-return".to_owned())
                .role(Role::Button)
                .aria_label(format!("Go back to {}", clock(back)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .pressable("kyubi.media_viewer.return", move |_, window, cx| {
                    window.focus(&focus, cx);
                    window.dispatch_action(Box::new(actions::ReturnFromJump), cx);
                })
                .cursor_pointer()
                .px(scaled(10.))
                .py(spaced(4.))
                .rounded(RADIUS_SMALL)
                .border(OUTLINE)
                .border_color(t.border)
                .hover(move |d| d.bg(hover))
                .child(format!("Go back to {}", clock(back)))
        });
        let then = (!then.is_empty()).then_some(then);
        Some(
            said(first, then, t)
                .when_some(back, gpui::ParentElement::child)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Volume, clock};

    #[test]
    fn moments_read_as_clocks() {
        for (moment, read) in [
            (0, "0:00"),
            (999_999, "0:00"),
            (62_000_000, "1:02"),
            (3_600_000_000, "1:00:00"),
            (36_061_000_000, "10:01:01"),
        ] {
            assert_eq!(clock(moment), read);
        }
    }

    #[test]
    fn the_volume_goes_from_silence_to_the_file_as_it_is() {
        let full = Volume::default();
        assert_eq!(full.by(10), full);
        assert!((full.factor() - 1.).abs() < f32::EPSILON);
        let mut quiet = full;
        for _ in 0..12 {
            quiet = quiet.by(-10);
        }
        assert_eq!(quiet.level, 0);
        assert!(quiet.factor().abs() < f32::EPSILON);
        let muted = Volume {
            muted: true,
            ..full
        };
        assert!(muted.factor().abs() < f32::EPSILON);
        assert!(!muted.by(-10).muted, "a key for the volume is heard");
    }
}
