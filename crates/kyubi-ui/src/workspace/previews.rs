// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The previews of images in messages (D190;
//! [ui-and-keyboard.md, Image previews](../../../../docs/ui-and-keyboard.md#image-previews)).
//!
//! Drawing a row whose preview is not here asks for it, as an avatar is
//! asked for (`avatars.rs`): the row sends a [`PreviewWant`] down a channel,
//! and one foreground task gives each account's actor its own
//! (`Command::LoadPreviews`), never another account's. The actor decides
//! through the core whether the preview may be fetched and answers with
//! pixels, or with why there are none, which the row then says in the
//! image's place. `timeline::ShowImage`, or a click there, asks once more as
//! the user's own wish.
//!
//! A preview is shrunk to the device pixels it covers off the main thread
//! (`picture::pictured_later`; D143). One that may move plays in its place
//! (`motions.rs`; D750).
//!
//! A code block that is drawn (D932, `drawings.rs`) is kept here too, under a
//! key that its text gives it, and asked for with `Command::DrawCode`. Every
//! ask takes the theme's colours along, and a drawing that uses them is asked
//! for again once they are others, while the old one stands (D933).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};

use gpui::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, relative,
};
use image::RgbaImage;
use kyubi_core::account_state::AccountState;
use kyubi_core::decoding::code_block::{
    BlockFacts, BlockState, asks_by_itself, asks_for_colours, drawing_place,
};
use kyubi_decoder::Palette;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::drawings::{CodeText, CodeWant, DrawnAs};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewWant};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowImage, RowKey, TimelineRow};
use tokio::sync::mpsc;

use super::motions::{self, Made, Motions, Scene, moving};
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::device_px::preview_size;
use crate::picture::{Cut, Picture, pictured_later};
use crate::theme::{OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, scaled};

/// The longest a preview is drawn on either side, in design pixels, until
/// `messages.media.picture_size` is read, whose default it is.
pub(super) const MOST: f32 = 320.;

/// The same for a sticker (D510).
const STICKER_MOST: f32 = 160.;

/// The least width and height of the tile that says why no image is shown,
/// so that its words fit whatever size the image declares.
const TILE_LEAST: (f32, f32) = (220., 56.);

/// How many bytes of decoded previews a window keeps. Beyond it the ones
/// drawn longest ago go, and are asked for again when drawn again, which
/// the account's media cache answers.
const KEPT_BYTES: usize = 128 * 1024 * 1024;

/// What is said once an update has put another version of the decoding
/// program beside this kyubi (D1130).
const UPDATED: &str = "Kyubi was updated while it ran. Start it again to see new pictures";

pub mod actions {
    //! The previews' action, as the keymap and the palette name it.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Load the preview of an image that is not shown: one held back until
    /// it is asked for, or one that could not be loaded. With no arguments,
    /// the selected message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct ShowImage {
        /// The timeline panel's ID, as the snapshot gives it; the focused
        /// panel when absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }
}

/// A preview as one room of one account shows it: whether it loads depends
/// on the room, so what came of it in one says nothing of another.
pub(super) type Place = (usize, RoomKey, PreviewKey);

/// What a row shows for its image, and a person view for a picture.
#[derive(Clone)]
pub(super) enum Shown {
    /// Asked for, and not answered yet.
    Loading,
    /// The image.
    Picture(Rc<Picture>),
    /// It waits for the user.
    Held,
    /// It is larger than any preview may be.
    TooLarge,
    /// It could not be fetched or decoded.
    Failed,
    /// Nothing is decoded until kyubi is started again: an update put
    /// another version of the decoding program in its place (D1130).
    Updated,
}

impl Shown {
    /// The state's name in a snapshot.
    const fn name(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Picture(_) => "shown",
            Self::Held => "held",
            Self::TooLarge => "too_large",
            Self::Failed => "failed",
            Self::Updated => "updated",
        }
    }
}

/// An answer, and the frame that last drew it.
struct Entry {
    shown: Shown,
    /// How it is shown, where it is a drawing.
    drawn_as: Option<DrawnAs>,
    /// Whether it is a code block that no drawing can be made of, whoever asks
    /// and whenever.
    refused: bool,
    bytes: usize,
    drawn: Cell<u64>,
}

impl Entry {
    /// How far a drawing is that stands here (DS-9).
    const fn state(&self) -> BlockState {
        match self.shown {
            Shown::Loading => BlockState::Asked,
            Shown::Picture(_) => BlockState::Ready,
            Shown::Held => BlockState::Held,
            Shown::TooLarge | Shown::Failed | Shown::Updated => BlockState::Failed,
        }
    }
}

/// What was asked for at a place, last.
struct Asked {
    /// The theme's colours it was asked in; none where they may have been lost
    /// with an ask that nobody answered.
    colours: Option<Palette>,
    /// Whether the answer is still to come. The account takes no second ask
    /// until then.
    waits: bool,
    /// The message of a drawing that another account's key opened: the drawing
    /// goes when the message does, as its text does (D46).
    pooled: Option<Weak<str>>,
}

/// Whose wish an ask is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wish {
    /// A row is drawn.
    Nobodys,
    /// What is shown already is wanted in the theme's new colours.
    NewColours,
    /// The reader pressed.
    Readers,
}

/// What the task that carries the asks to the actors is given.
enum Ask {
    Preview(PreviewWant),
    Code(CodeWant),
}

/// One account's asks.
#[derive(Default)]
struct Batch {
    previews: Vec<PreviewWant>,
    codes: Vec<CodeWant>,
}

/// The window's image previews.
pub(super) struct PreviewsUi {
    answers: HashMap<Place, Entry>,
    /// What of them moves.
    motions: Rc<Motions>,
    /// What was asked for and is not asked for again. Drawing only reads
    /// the workspace, so it is behind a cell.
    asked: Rc<RefCell<HashMap<Place, Asked>>>,
    /// What each room of a connected account waits for, and whether one of
    /// those that came meanwhile could not be loaded.
    on_way: HashMap<(usize, RoomKey), (HashSet<PreviewKey>, bool)>,
    /// The theme's colours now.
    palette: Palette,
    wants: mpsc::UnboundedSender<(usize, Ask)>,
}

/// Asks for previews that are drawn ([`PreviewsUi::asker`]).
pub(super) struct Asker {
    asked: Rc<RefCell<HashMap<Place, Asked>>>,
    palette: Palette,
    wants: mpsc::UnboundedSender<(usize, Ask)>,
}

impl Asker {
    /// Asks for the preview at `place`, if nothing did yet.
    pub(super) fn ask(&self, place: Place) {
        let asked = self.asked.borrow().contains_key(&place);
        if !asked {
            self.want(place, None, Wish::Nobodys);
        }
    }

    /// Asks as [`PreviewsUi::ask`] does.
    fn want(&self, place: Place, code: Option<(&Arc<str>, Option<Weak<str>>)>, wish: Wish) {
        let (account, room, preview) = place;
        let want = PreviewWant {
            preview,
            room,
            clicked: wish == Wish::Readers,
            shown: wish == Wish::NewColours,
            palette: self.palette,
        };
        let (ask, pooled) = match code {
            Some((text, pooled)) => {
                let code = CodeWant {
                    want,
                    text: CodeText(Arc::clone(text)),
                    pooled: pooled.clone(),
                };
                (Ask::Code(code), pooled)
            }
            None => (Ask::Preview(want), None),
        };
        let asked = Asked {
            colours: Some(self.palette),
            waits: true,
            pooled,
        };
        self.asked.borrow_mut().insert(place, asked);
        // The task ends only with the workspace.
        let _closed = self.wants.send((account, ask));
    }
}

impl PreviewsUi {
    /// No previews yet, with the task that carries the asks to the actors.
    pub(super) fn new(motions: Rc<Motions>, cx: &mut Context<'_, Workspace>) -> Self {
        let (wants, mut asked) = mpsc::unbounded_channel::<(usize, Ask)>();
        cx.spawn(async move |this, cx| {
            while let Some(first) = asked.recv().await {
                let mut batches: HashMap<usize, Batch> = HashMap::new();
                let mut next = Some(first);
                while let Some((account, ask)) = next {
                    let batch = batches.entry(account).or_default();
                    match ask {
                        Ask::Preview(want) => batch.previews.push(want),
                        Ask::Code(want) => batch.codes.push(want),
                    }
                    next = asked.try_recv().ok();
                }
                let told = this.update(cx, |this, cx| {
                    for (account, batch) in batches {
                        let Some(model) = this.accounts.get(account).filter(|m| !m.removed) else {
                            continue;
                        };
                        let Batch { previews, codes } = batch;
                        if !codes.is_empty() {
                            let wants = codes;
                            let draw = Command::DrawCode { wants };
                            let _stopped = model.handle.command(draw);
                        }
                        if previews.is_empty() {
                            continue;
                        }
                        // One that is only drawn again in new colours is here
                        // already.
                        let places: Vec<(RoomKey, PreviewKey)> = previews
                            .iter()
                            .filter(|want| !want.shown)
                            .map(|want| (want.room, want.preview))
                            .collect();
                        // A stopped account's images stay "loading" until it
                        // syncs again.
                        let wants = previews;
                        let load = Command::LoadPreviews { wants };
                        let sent = model.handle.command(load);
                        if sent.is_ok() && model.state == AccountState::Syncing {
                            this.previews_on_way(account, places, cx);
                        }
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            answers: HashMap::new(),
            motions,
            asked: Rc::default(),
            on_way: HashMap::new(),
            palette: Palette::PAPER,
            wants,
        }
    }

    /// Takes the theme's colours. What is drawn in others is asked for again
    /// as it is next drawn.
    pub(super) const fn colour(&mut self, palette: Palette) {
        self.palette = palette;
    }

    /// The theme's colours, for a drawing.
    pub(super) const fn palette(&self) -> Palette {
        self.palette
    }

    /// What a row shows for the preview at `place`, having asked for it if
    /// nothing did yet. `frame` counts the window's frames.
    pub(super) fn draw(&self, place: Place, frame: u64) -> Shown {
        let shown = self.known(place, frame);
        if !self.answers.contains_key(&place) {
            self.asker().ask(place);
        }
        shown
    }

    /// As [`Self::draw`], but one that nothing asked for yet is not asked for:
    /// for a preview that may turn out to have no room, and is asked for by
    /// [`Self::asker`] once it has.
    pub(super) fn known(&self, place: Place, frame: u64) -> Shown {
        let Some(entry) = self.answers.get(&place) else {
            return Shown::Loading;
        };
        entry.drawn.set(frame);
        let facts = BlockFacts {
            masked: false,
            state: entry.state(),
            code_asked: false,
        };
        if entry.drawn_as.is_some() && asks_for_colours(facts, self.asked_in_these(place)) {
            self.ask(place, None, Wish::NewColours);
        }
        entry.shown.clone()
    }

    /// What asks for previews while the window is painted.
    pub(super) fn asker(&self) -> Asker {
        Asker {
            asked: Rc::clone(&self.asked),
            palette: self.palette,
            wants: self.wants.clone(),
        }
    }

    /// Whether nothing is gained by asking for the drawing at `place` in the
    /// theme's colours as they are now: it uses none, it was asked for in
    /// these, or an answer is still to come, after which this is looked at
    /// again.
    fn asked_in_these(&self, place: Place) -> bool {
        let follows = self
            .drawn_as(place)
            .is_some_and(|drawn| drawn.follows_theme);
        let asked = self.asked.borrow();
        let asked = asked.get(&place);
        !follows || asked.is_some_and(|a| a.waits || a.colours == Some(self.palette))
    }

    /// How the drawing at `place` is shown; none where there is none.
    pub(super) fn drawn_as(&self, place: Place) -> Option<DrawnAs> {
        self.answers.get(&place)?.drawn_as
    }

    /// How far the drawing of the code block at `place` is (DS-9).
    pub(super) fn code_state(&self, place: Place) -> BlockState {
        match self.answers.get(&place) {
            Some(entry) => entry.state(),
            None if self.asked.borrow().contains_key(&place) => BlockState::Asked,
            None => BlockState::Unasked,
        }
    }

    /// A frame shows the code block at `place`, whose text is `text`, as
    /// `facts` say. It is asked for where the core says so, and `facts` are
    /// what they are from then on. `pooled` is its message, where another
    /// account's key opened that.
    pub(super) fn draw_code(
        &self,
        place: Place,
        text: &Arc<str>,
        mut facts: BlockFacts,
        pooled: Option<Weak<str>>,
        frame: u64,
    ) -> BlockFacts {
        if let Some(entry) = self.answers.get(&place) {
            entry.drawn.set(frame);
        }
        let code = || Some((text, pooled.clone()));
        if asks_by_itself(facts) {
            self.ask(place, code(), Wish::Nobodys);
            facts.state = BlockState::Asked;
        } else if asks_for_colours(facts, self.asked_in_these(place)) {
            self.ask(place, code(), Wish::NewColours);
        }
        if let Some(asked) = self.asked.borrow_mut().get_mut(&place) {
            asked.pooled = pooled;
        }
        facts
    }

    /// Asks for the drawing of the code block at `place` as the reader's own
    /// wish, for which no setting has it wait. `pooled` is as in
    /// [`Self::draw_code`]: the row need not be drawn again.
    pub(super) fn press_code(&mut self, place: Place, text: &Arc<str>, pooled: Option<Weak<str>>) {
        self.answers.remove(&place);
        self.ask(place, Some((text, pooled)), Wish::Readers);
    }

    /// Drops the drawings of messages that another account's key opened and
    /// that are gone (D46). Run once a frame, after `rich_rows::forget_gone`.
    pub(super) fn forget_gone(&mut self) {
        let answers = &mut self.answers;
        self.asked.borrow_mut().retain(|place, asked| {
            let gone = asked
                .pooled
                .as_ref()
                .is_some_and(|message| message.strong_count() == 0);
            if gone {
                answers.remove(place);
            }
            !gone
        });
    }

    /// What a row shows for the preview at `place`, asking for nothing.
    pub(super) fn peek(&self, place: Place) -> &'static str {
        self.answers
            .get(&place)
            .map_or(Shown::Loading.name(), |entry| entry.shown.name())
    }

    /// Asks for the preview at `place`, or for the drawing of the code block
    /// there: its text, and its message where another account's key opened
    /// that.
    fn ask(&self, place: Place, code: Option<(&Arc<str>, Option<Weak<str>>)>, wish: Wish) {
        self.asker().want(place, code, wish);
    }

    /// Whether [`Self::insist`] would ask for the preview at `place`.
    pub(super) fn waits(&self, place: Place) -> bool {
        let shown = self.answers.get(&place).map(|entry| &entry.shown);
        matches!(shown, Some(Shown::Held | Shown::Failed))
    }

    /// Whether an answer kept here waits for kyubi to be started again.
    fn knows_of_update(&self) -> bool {
        self.answers
            .values()
            .any(|entry| matches!(entry.shown, Shown::Updated))
    }

    /// Asks for the preview at `place` as the user's own wish. `false` when
    /// it is shown, on its way, too large whoever asks, or waits for kyubi to
    /// be started again.
    pub(super) fn insist(&mut self, place: Place) -> bool {
        let waits = self.waits(place);
        if waits {
            self.answers.remove(&place);
            self.ask(place, None, Wish::Readers);
        }
        waits
    }

    /// Takes the answer for `place`, and drops the pictures drawn longest
    /// ago while there are too many: never one the last frame drew, which
    /// the next would ask for again.
    /// `updated` says that the program that decodes is of another version.
    pub(super) fn answered(
        &mut self,
        place: Place,
        answer: PreviewAnswer,
        updated: bool,
        frame: u64,
    ) {
        let drawn_as = match &answer {
            PreviewAnswer::Drawn(_, drawn) => Some(*drawn),
            _ => None,
        };
        if let Some(asked) = self.asked.borrow_mut().get_mut(&place) {
            asked.waits = false;
            // The account answers the first of two asks alone, so these need
            // not be the colours of the last.
            if let Some(drawn) = drawn_as {
                asked.colours = Some(drawn.palette);
            }
        } else if place.2.is_code() {
            // Its message is gone, and with it what would drop this (D46). A
            // block that is still there is asked for again as it is drawn.
            return;
        }
        let refused = place.2.is_code() && matches!(answer, PreviewAnswer::Refused);
        let (shown, bytes) = match answer {
            PreviewAnswer::Loaded(pixels) | PreviewAnswer::Drawn(pixels, _) => {
                let bytes = pixels.rgba.len();
                if let Some(moves) = pixels.moves {
                    self.motions.learn(place, moves);
                }
                let scene = Scene::emoji(&self.motions, place);
                RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba).map_or(
                    (Shown::Failed, 0),
                    |image| {
                        let picture = Picture::new(image).with_scene(scene);
                        (Shown::Picture(Rc::new(picture)), bytes)
                    },
                )
            }
            PreviewAnswer::Held => (Shown::Held, 0),
            PreviewAnswer::TooLarge => (Shown::TooLarge, 0),
            PreviewAnswer::Failed if updated => (Shown::Updated, 0),
            PreviewAnswer::Failed | PreviewAnswer::Refused => (Shown::Failed, 0),
        };
        // A slower answer that would take an image away changes nothing, but
        // for a drawing in the colours of another theme: those may not be
        // readable on the ground of this one (section 161).
        let known = self.answers.get(&place);
        let good = known.is_some_and(|entry| {
            matches!(entry.shown, Shown::Picture(_))
                && entry
                    .drawn_as
                    .is_none_or(|drawn| !drawn.follows_theme || drawn.palette == self.palette)
        });
        if good && !matches!(shown, Shown::Picture(_)) {
            return;
        }
        let entry = Entry {
            shown,
            drawn_as,
            refused,
            bytes,
            drawn: Cell::new(frame),
        };
        self.answers.insert(place, entry);
        let mut kept: usize = self.answers.values().map(|entry| entry.bytes).sum();
        while kept > KEPT_BYTES {
            let oldest = self
                .answers
                .iter()
                .filter(|(_, entry)| entry.bytes > 0 && entry.drawn.get().wrapping_add(1) < frame)
                .min_by_key(|(_, entry)| entry.drawn.get())
                .map(|(place, entry)| (*place, entry.bytes));
            let Some((oldest, bytes)) = oldest else {
                break;
            };
            self.answers.remove(&oldest);
            self.asked.borrow_mut().remove(&oldest);
            kept = kept.saturating_sub(bytes);
        }
    }

    /// Lets what did not load for account `of`, or for any where `of` is
    /// `None`, be asked for again: the account's state or a setting
    /// changed, and either may be why it did not. One account's state never
    /// makes another ask (D11).
    pub(super) fn ask_again(&mut self, of: Option<usize>) {
        let stays = |(account, ..): &Place, entry: Option<&Entry>| {
            of.is_some_and(|of| of != *account)
                || entry.is_some_and(|entry| {
                    // A code block that was refused is drawn again only when
                    // the user asks: no server has a part in it. What was too
                    // large may not be by another setting (D1202), and no
                    // account's state changes that.
                    entry.refused
                        || matches!(entry.shown, Shown::Picture(_))
                        || (matches!(entry.shown, Shown::TooLarge) && of.is_some())
                })
        };
        self.asked.borrow_mut().retain(|place, asked| {
            let stays = stays(place, self.answers.get(place));
            if stays && asked.waits && of.is_none_or(|of| of == place.0) {
                // The answer may never come.
                asked.waits = false;
                asked.colours = None;
            }
            stays
        });
        self.answers
            .retain(|place, entry| stays(place, Some(entry)));
    }

    /// Waits for nothing more of account `account`.
    fn let_go(&mut self, account: usize) {
        self.on_way.retain(|(of, _), _| *of != account);
    }

    /// Drops a removed account's previews and what was asked for it.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.answers.retain(|(of, ..), _| *of != account);
        self.asked.borrow_mut().retain(|(of, ..), _| *of != account);
        self.motions.forget_account(account);
        self.let_go(account);
    }
}

/// A declared size in bytes in words, in the units a file manager uses.
pub(super) fn in_words(bytes: u64) -> String {
    const KB: u64 = 1000;
    const MB: u64 = 1000 * KB;
    if bytes >= MB {
        let tenths = bytes / (MB / 10);
        format!("{}.{} MB", tenths / 10, tenths % 10)
    } else if bytes >= KB {
        format!("{} kB", bytes / KB)
    } else {
        format!("{bytes} B")
    }
}

/// What the tile of an image, or a `sticker`, that is not shown says.
fn tile_words(shown: &Shown, sticker: bool, bytes: Option<u64>, asks: bool) -> String {
    let (name, named) = if sticker {
        ("Sticker", "sticker")
    } else {
        ("Image", "image")
    };
    let words = match shown {
        Shown::Loading => return format!("Loading {named}"),
        Shown::Picture(_) => return name.to_owned(),
        Shown::Held if asks => format!("Show {named}"),
        Shown::Held => format!("{name} not loaded"),
        Shown::TooLarge => format!("{name} too large to preview"),
        Shown::Failed if asks => format!("{name} could not be loaded. Try again"),
        Shown::Failed => format!("{name} could not be loaded"),
        Shown::Updated => {
            return format!("Kyubi was updated. Start it again to see this {named}");
        }
    };
    match bytes {
        Some(bytes) => format!("{words} ({})", in_words(bytes)),
        None => words,
    }
}

/// Whether a row's text is drawn under its image: a caption always, and a
/// file's name only where no image is shown or on its way.
const fn shows_text(captioned: bool, shown: &Shown) -> bool {
    captioned || !matches!(shown, Shown::Picture(_) | Shown::Loading)
}

impl Workspace {
    /// Lists the images at `places` of `account` as on their way.
    fn previews_on_way(
        &mut self,
        account: usize,
        places: Vec<(RoomKey, PreviewKey)>,
        cx: &mut Context<'_, Self>,
    ) {
        let rooms: HashSet<RoomKey> = places.iter().map(|(room, _)| *room).collect();
        for (room, preview) in places {
            let (left, _) = self.previews.on_way.entry((account, room)).or_default();
            left.insert(preview);
        }
        for room in rooms {
            let on_way = self.previews.on_way.get(&(account, room));
            let left = on_way.map_or(0, |(left, _)| left.len());
            self.images_load(account, room, left, false, cx);
        }
    }

    /// Account `account` is not connected, or asks anew: its images are not
    /// on their way any more.
    pub(super) fn previews_let_go(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        self.previews.let_go(account);
        self.images_let_go(account, cx);
    }

    /// Takes what came of a preview `account`'s actor was asked for, unless
    /// the account has been removed since, and measures the rows that show
    /// it again.
    pub(super) fn preview_answered(
        &mut self,
        account: usize,
        room: RoomKey,
        preview: PreviewKey,
        answer: PreviewAnswer,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        let missed = matches!(answer, PreviewAnswer::Failed | PreviewAnswer::Refused);
        let updated = matches!(answer, PreviewAnswer::Failed)
            && crate::picture::decoder(cx).is_of_another_version();
        if updated && !self.previews.knows_of_update() {
            self.say_updated(cx);
        }
        let loaded = matches!(answer, PreviewAnswer::Loaded(_) | PreviewAnswer::Drawn(..));
        self.previews
            .answered((account, room, preview), answer, updated, self.frames);
        if let Some((left, any_missed)) = self.previews.on_way.get_mut(&(account, room))
            && left.remove(&preview)
        {
            *any_missed |= missed;
            let (left, missed) = (left.len(), *any_missed);
            if left == 0 {
                self.previews.on_way.remove(&(account, room));
            }
            self.images_load(account, room, left, missed, cx);
        }
        if loaded {
            self.preview_came(account, room, preview);
        }
        self.remeasure_rows(account, room, &|row| {
            image_of(row).is_some_and(|image| image.preview == preview)
                || super::media::file_of(row).is_some_and(|file| file.drawing == Some(preview))
                || emoji_of(row).any(|emoji| emoji == preview)
                || (preview.is_code() && self.draws(row, preview))
        });
        self.data_revision += 1;
    }

    /// Says that kyubi was updated while it ran, so that no picture is
    /// decoded until it is started again (D1130).
    pub(super) fn say_updated(&mut self, cx: &mut Context<'_, Self>) {
        self.say(StatusLine::failed(UPDATED), cx);
    }

    /// What `row` shows for its image, or for the drawing its file is (D1376),
    /// for the snapshot; `None` for a row without either.
    pub(super) fn preview_state(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<&'static str> {
        let preview = image_of(row)
            .map(|image| image.preview)
            .or_else(|| super::media::file_of(row)?.drawing)?;
        Some(self.previews.peek((account, room, preview)))
    }

    /// The picture the preview at `place` shows, if it is here.
    pub(super) fn preview_picture(&self, place: Place) -> Option<Rc<Picture>> {
        match &self.previews.answers.get(&place)?.shown {
            Shown::Picture(picture) => Some(Rc::clone(picture)),
            _ => None,
        }
    }

    /// A row's image over its text in panel `p`: `text` is drawn where it
    /// is a caption, and, being the file's name otherwise, only while the
    /// image is not shown. With `asks`, the tile in the place of an image
    /// that is not shown takes a click. One that is shown opens the media
    /// viewer in any panel (D301).
    pub(super) fn with_preview(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
        asks: bool,
        text: AnyElement,
    ) -> AnyElement {
        let Some(image) = image_of(row) else {
            return text;
        };
        let place = (account, room, image.preview);
        let shown = self.previews.draw(place, self.frames);
        let drawn = self.previews.drawn_as(place);
        let misses = drawn.is_some_and(|drawn| drawn.missing_text);
        let texted = shows_text(image.captioned, &shown);
        let video = super::media::file_of(row).filter(|file| file.kind == FileKind::Video);
        let foot = video.map(|video| {
            let size = video.bytes.map(|bytes| format!(", {}", in_words(bytes)));
            div()
                .max_w_full()
                .truncate()
                .text_size(scaled(11.5))
                .text_color(self.tokens.text_muted)
                .child(crate::emoji::text(format!(
                    "{}{}",
                    video.name,
                    size.unwrap_or_default()
                )))
        });
        if !texted {
            self.body_ends((p, row.key), None);
        }
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(4.))
            .min_w_0()
            .child(
                // Across which it is stretched.
                div().w_full().flex().flex_col().child(self.render_preview(
                    p,
                    row.key,
                    (account, room),
                    (image, video),
                    (shown, drawn),
                    asks,
                )),
            )
            .when(misses, |d| d.child(self.drawing_misses_text()))
            .children(foot)
            .when(texted, |d| d.child(div().w_full().min_w_0().child(text)))
            .into_any_element()
    }

    /// Whether the picture sent along with a video is here, or on its way.
    pub(super) fn shows_poster(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> bool {
        image_of(row).is_some_and(|image| {
            let shown = self
                .previews
                .draw((account, room, image.preview), self.frames);
            matches!(shown, Shown::Picture(_) | Shown::Loading)
        })
    }

    /// What is drawn over the picture of a video: a sign to play it, and how
    /// long it is.
    fn over_poster(&self, video: &RowFile) -> Vec<AnyElement> {
        let t = &self.tokens;
        let sign = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(super::player_page::big_play(t));
        let length = video.length.map(|ms| {
            div()
                .absolute()
                .right(scaled(6.))
                .bottom(scaled(6.))
                .px(scaled(5.))
                .rounded(RADIUS_SMALL)
                .bg(t.overlay)
                .text_size(scaled(11.5))
                .child(super::player_page::clock(ms.saturating_mul(1000)))
                .into_any_element()
        });
        std::iter::once(sign.into_any_element())
            .chain(length)
            .collect()
    }

    /// The image of row `key`, or the picture of its `video`, or the tile in
    /// its place.
    fn render_preview(
        &self,
        p: u64,
        key: RowKey,
        (account, room): (usize, RoomKey),
        (image, video): (RowImage, Option<&RowFile>),
        (shown, drawn): (Shown, Option<DrawnAs>),
        asks: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let view = self.preview_view(p);
        let id = format!("kyubi.panel.{view}.{p}.row.{}.image", key.0);
        let actual = match &shown {
            Shown::Picture(picture) => Some(picture.dimensions()),
            _ => None,
        };
        let most = if image.sticker {
            STICKER_MOST
        } else {
            self.picture_size
        };
        // A drawing has a rule of its own (D932), which goes by what the event
        // declares until it is there.
        let declared = image.size.filter(|_| image.drawing);
        let place = match drawn {
            Some(drawn) => drawn.place,
            None => declared.map(|size| drawing_place(size, size.0.max(size.1))),
        };
        let (width, height) = match place {
            #[expect(
                clippy::cast_precision_loss,
                reason = "at most 600 logical pixels (DS-13)"
            )]
            Some(place) => (place.width as f32, place.height as f32),
            None => preview_size(image.size, actual, most),
        };
        let frame = |width: f32, height: f32| -> Stateful<Div> {
            div()
                .id(SharedString::from(format!("preview-{p}-{}", key.0)))
                .debug_selector(|| format!("preview-{p}-{}", key.0))
                // As wide as the message, up to its own width, and as high as
                // that makes it. A width of its own would keep its height
                // where a narrower message shrinks it (B961).
                .max_w(scaled(width))
                .aspect_ratio(width / height)
                .flex_none()
        };
        let words = match video {
            Some(video) => format!(
                "Play {}, {}",
                video.name,
                super::media::card_words(video, None)
            ),
            None => tile_words(&shown, image.sticker, image.bytes, asks),
        };
        if let Shown::Picture(picture) = shown {
            let open = super::media::actions::Open {
                panel: Some(p),
                row: Some(key.0),
                drawing: None,
            };
            // A drawing stands still, whatever its message says of it, and so
            // does a video's picture.
            let still = drawn.is_some() || video.is_some();
            let scene = (!still).then(|| {
                Scene::row(
                    &self.motions,
                    p,
                    key,
                    (account, room, image.preview),
                    &image,
                )
            });
            let marks = scene.as_ref().map_or_default(Scene::marks);
            let words = if marks.badge || marks.moving {
                format!("Animated {}", words.to_lowercase())
            } else {
                words
            };
            let button = scene.as_ref().and_then(|scene| {
                let play = motions::actions::PlayImage {
                    panel: Some(p),
                    row: Some(key.0),
                };
                let keys = self.focus_handles.get(&p).cloned().into_iter().collect();
                self.play_button(&id, scene, (width, height), Box::new(play), keys)
            });
            let cut = Cut::Rounded(RADIUS_CONTROL);
            let shown = match scene {
                Some(scene) => moving(picture, scene, cut, Made::Later)
                    .size_full()
                    .into_any_element(),
                None => pictured_later(picture, cut).size_full().into_any_element(),
            };
            let white = drawn.is_some_and(|drawn| self.drawing_on_white(drawn));
            let goes_on = drawn.is_some_and(|drawn| drawn.cut);
            return frame(width, height)
                .role(if video.is_some() {
                    Role::Button
                } else {
                    Role::Image
                })
                .aria_label(words)
                .relative()
                .rounded(RADIUS_CONTROL)
                .when(white, |d| d.bg(gpui::white()))
                .cursor_pointer()
                .pressable(id, move |_, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(open.clone()), cx);
                })
                .child(shown)
                .children(button)
                .when(goes_on, |d| d.child(self.drawing_goes_on()))
                .children(video.map_or_default(|video| self.over_poster(video)))
                .into_any_element();
        }
        let loading = matches!(shown, Shown::Loading);
        let (width, height) = if loading {
            (width, height)
        } else {
            (width.max(TILE_LEAST.0), height.max(TILE_LEAST.1))
        };
        let tile = frame(width, height)
            .aria_label(words.clone())
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .text_color(t.text_muted)
            .text_size(scaled(12.))
            .line_height(relative(1.3));
        // A tile the size of a small image has no room for words, and is
        // gone in a moment.
        let roomy = width >= TILE_LEAST.0 / 2. && height >= TILE_LEAST.1 / 2.;
        let tile = tile.when(roomy, |d| {
            d.child(div().px(scaled(8.)).text_center().child(words))
        });
        if asks && matches!(shown, Shown::Held | Shown::Failed) {
            let hover = t.border;
            tile.role(Role::Button)
                .cursor_pointer()
                .hover(move |d| d.border_color(hover))
                .pressable(id, move |_, window: &mut Window, cx: &mut App| {
                    // The click is the tile's, and not the row's too.
                    cx.stop_propagation();
                    let show = actions::ShowImage {
                        panel: Some(p),
                        row: Some(key.0),
                    };
                    window.dispatch_action(Box::new(show), cx);
                })
                .into_any_element()
        } else {
            tile.role(Role::Image)
                .accessibility_id(id)
                .into_any_element()
        }
    }

    /// The view name panel `p`'s accessibility IDs carry.
    pub(super) fn preview_view(&self, p: u64) -> &'static str {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p);
        match panel.map(|panel| self.panel_kind(panel)) {
            Some(PanelKind::Thread(..)) => super::threads::THREAD_VIEW,
            Some(PanelKind::Event(..)) => super::focused::EVENT_VIEW,
            _ => "timeline",
        }
    }

    /// `timeline::ShowImage`: loads the preview of a message's image that
    /// was held back or did not load.
    pub(super) fn show_image(&mut self, action: &actions::ShowImage, cx: &mut Context<'_, Self>) {
        self.status = match self.find_image(action) {
            Ok((place, _)) if self.previews.peek(place) == Shown::Updated.name() => {
                Some(StatusLine::failed(UPDATED))
            }
            Ok((place, row)) => {
                if self.previews.insist(place) {
                    let (account, room, _) = place;
                    self.remeasure_rows(account, room, &|r| r.key == row);
                    None
                } else {
                    Some("Refused: the image is shown, loading or too large".into())
                }
            }
            Err(why) => Some(why.into()),
        };
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the selected message has an image that was held back or did
    /// not load, which [`actions::ShowImage`] would load.
    pub(super) fn image_waits(&self) -> bool {
        self.find_image(&actions::ShowImage::default())
            .is_ok_and(|(place, _)| self.previews.waits(place))
    }

    /// The preview `action` names, and its row.
    fn find_image(&self, action: &actions::ShowImage) -> Result<(Place, RowKey), &'static str> {
        let (panel, account, room) = self.find_panel(action.panel)?;
        let key = self.find_row(panel, action.row)?;
        let row = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .and_then(|rows| rows.iter().find(|r| r.key == key))
            .ok_or("Refused: no such message")?;
        let image = image_of(row).ok_or("Refused: the message has no image")?;
        Ok(((account, room, image.preview), key))
    }
}

/// The image of a row that shows one.
pub(super) fn image_of(row: &TimelineRow) -> Option<RowImage> {
    row.source.as_deref()?.image
}

/// The small pictures a row shows: the custom emoji in its text and its
/// reactions (D510).
fn emoji_of(row: &TimelineRow) -> impl Iterator<Item = PreviewKey> {
    let source = row.source.as_deref().into_iter();
    let emoji = source.flat_map(|source| source.emoji.iter().map(|emoji| emoji.preview));
    emoji.chain(row.reactions.iter().filter_map(|reaction| reaction.image))
}

#[cfg(test)]
mod tests {
    use super::{Shown, in_words, shows_text, tile_words};

    #[test]
    fn a_size_is_said_in_decimal_units() {
        for (bytes, words) in [
            (0, "0 B"),
            (999, "999 B"),
            (1000, "1 kB"),
            (999_999, "999 kB"),
            (1_000_000, "1.0 MB"),
            (12_345_678, "12.3 MB"),
        ] {
            assert_eq!(in_words(bytes), words);
        }
    }

    /// Only a tile that takes a click offers one.
    #[test]
    fn a_tile_offers_only_what_it_does() {
        assert_eq!(
            tile_words(&Shown::Held, false, Some(2_000_000), true),
            "Show image (2.0 MB)"
        );
        assert_eq!(
            tile_words(&Shown::Held, false, None, false),
            "Image not loaded"
        );
        assert_eq!(
            tile_words(&Shown::Failed, false, None, false),
            "Image could not be loaded"
        );
        assert_eq!(
            tile_words(&Shown::Updated, false, Some(2_000_000), true),
            "Kyubi was updated. Start it again to see this image"
        );
        assert_eq!(
            tile_words(&Shown::Loading, true, Some(1), true),
            "Loading sticker"
        );
    }
    /// A file's name stands in for the image it names, and goes once the
    /// image is there; a caption stays.
    #[test]
    fn a_file_name_gives_way_to_its_image() {
        for shown in [Shown::Held, Shown::TooLarge, Shown::Failed, Shown::Updated] {
            assert!(shows_text(false, &shown), "{}", shown.name());
            assert!(shows_text(true, &shown), "{}", shown.name());
        }
        assert!(!shows_text(false, &Shown::Loading));
        assert!(shows_text(true, &Shown::Loading));
    }
}
