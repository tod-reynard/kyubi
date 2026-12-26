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
//! (`picture::pictured_later`; D143).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, relative,
};
use image::RgbaImage;
use kyubi_core::account_state::AccountState;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewWant};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowImage, RowKey, TimelineRow};
use tokio::sync::mpsc;

use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::device_px::preview_size;
use crate::picture::{Cut, Picture, pictured_later};
use crate::theme::{OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, scaled};

/// The longest a preview is drawn on either side, in design pixels.
const MOST: f32 = 320.;

/// The same for a sticker (D510).
const STICKER_MOST: f32 = 160.;

/// The least width and height of the tile that says why no image is shown,
/// so that its words fit whatever size the image declares.
const TILE_LEAST: (f32, f32) = (220., 56.);

/// How many bytes of decoded previews a window keeps. Beyond it the ones
/// drawn longest ago go, and are asked for again when drawn again, which
/// the account's media cache answers.
const KEPT_BYTES: usize = 128 * 1024 * 1024;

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
        }
    }
}

/// An answer, and the frame that last drew it.
struct Entry {
    shown: Shown,
    bytes: usize,
    drawn: Cell<u64>,
}

/// The window's image previews.
pub(super) struct PreviewsUi {
    answers: HashMap<Place, Entry>,
    /// What was asked for and is not asked for again. Drawing only reads
    /// the workspace, so it is behind a cell.
    asked: RefCell<HashSet<Place>>,
    /// What each room of a connected account waits for, and whether one of
    /// those that came meanwhile could not be loaded.
    on_way: HashMap<(usize, RoomKey), (HashSet<PreviewKey>, bool)>,
    wants: mpsc::UnboundedSender<(usize, PreviewWant)>,
}

impl PreviewsUi {
    /// No previews yet, with the task that carries the asks to the actors.
    pub(super) fn new(cx: &mut Context<'_, Workspace>) -> Self {
        let (wants, mut asked) = mpsc::unbounded_channel::<(usize, PreviewWant)>();
        cx.spawn(async move |this, cx| {
            while let Some(first) = asked.recv().await {
                let mut by_account: HashMap<usize, Vec<PreviewWant>> = HashMap::new();
                let mut next = Some(first);
                while let Some((account, want)) = next {
                    by_account.entry(account).or_default().push(want);
                    next = asked.try_recv().ok();
                }
                let told = this.update(cx, |this, cx| {
                    for (account, wants) in by_account {
                        if let Some(model) = this.accounts.get(account).filter(|m| !m.removed) {
                            let places: Vec<(RoomKey, PreviewKey)> =
                                wants.iter().map(|want| (want.room, want.preview)).collect();
                            // A stopped account's images stay "loading"
                            // until it syncs again.
                            let sent = model.handle.command(Command::LoadPreviews { wants });
                            if sent.is_ok() && model.state == AccountState::Syncing {
                                this.previews_on_way(account, places, cx);
                            }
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
            asked: RefCell::default(),
            on_way: HashMap::new(),
            wants,
        }
    }

    /// What a row shows for the preview at `place`, having asked for it if
    /// nothing did yet. `frame` counts the window's frames.
    pub(super) fn draw(&self, place: Place, frame: u64) -> Shown {
        if let Some(entry) = self.answers.get(&place) {
            entry.drawn.set(frame);
            return entry.shown.clone();
        }
        if self.asked.borrow_mut().insert(place) {
            self.ask(place, false);
        }
        Shown::Loading
    }

    /// What a row shows for the preview at `place`, asking for nothing.
    pub(super) fn peek(&self, place: Place) -> &'static str {
        self.answers
            .get(&place)
            .map_or(Shown::Loading.name(), |entry| entry.shown.name())
    }

    fn ask(&self, (account, room, preview): Place, clicked: bool) {
        let want = PreviewWant {
            preview,
            room,
            clicked,
        };
        // The task ends only with the workspace.
        let _closed = self.wants.send((account, want));
    }

    /// Whether [`Self::insist`] would ask for the preview at `place`.
    pub(super) fn waits(&self, place: Place) -> bool {
        let shown = self.answers.get(&place).map(|entry| &entry.shown);
        matches!(shown, Some(Shown::Held | Shown::Failed))
    }

    /// Asks for the preview at `place` as the user's own wish. `false` when
    /// it is shown, on its way, or too large whoever asks.
    pub(super) fn insist(&mut self, place: Place) -> bool {
        let waits = self.waits(place);
        if waits {
            self.answers.remove(&place);
            self.asked.borrow_mut().insert(place);
            self.ask(place, true);
        }
        waits
    }

    /// Takes the answer for `place`, and drops the pictures drawn longest
    /// ago while there are too many: never one the last frame drew, which
    /// the next would ask for again.
    pub(super) fn answered(&mut self, place: Place, answer: PreviewAnswer, frame: u64) {
        let (shown, bytes) = match answer {
            PreviewAnswer::Loaded(pixels) => {
                let bytes = pixels.rgba.len();
                RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba)
                    .map_or((Shown::Failed, 0), |image| {
                        (Shown::Picture(Rc::new(Picture::new(image))), bytes)
                    })
            }
            PreviewAnswer::Held => (Shown::Held, 0),
            PreviewAnswer::TooLarge => (Shown::TooLarge, 0),
            PreviewAnswer::Failed | PreviewAnswer::Refused => (Shown::Failed, 0),
        };
        // An answer that nobody asked for by now, or a slower one that
        // would take an image away, changes nothing.
        let known = self.answers.get(&place).map(|entry| &entry.shown);
        if matches!(known, Some(Shown::Picture(_))) && !matches!(shown, Shown::Picture(_)) {
            return;
        }
        let entry = Entry {
            shown,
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
        let stays = |(account, ..): &Place, shown: Option<&Shown>| {
            of.is_some_and(|of| of != *account)
                || matches!(shown, Some(Shown::Picture(_) | Shown::TooLarge))
        };
        self.asked
            .borrow_mut()
            .retain(|place| stays(place, self.answers.get(place).map(|entry| &entry.shown)));
        self.answers
            .retain(|place, entry| stays(place, Some(&entry.shown)));
    }

    /// Waits for nothing more of account `account`.
    fn let_go(&mut self, account: usize) {
        self.on_way.retain(|(of, _), _| *of != account);
    }

    /// Drops a removed account's previews and what was asked for it.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.answers.retain(|(of, ..), _| *of != account);
        self.asked.borrow_mut().retain(|(of, ..)| *of != account);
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
        let missed = matches!(answer, PreviewAnswer::Failed);
        let loaded = matches!(answer, PreviewAnswer::Loaded(_));
        self.previews
            .answered((account, room, preview), answer, self.frames);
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
                || emoji_of(row).any(|emoji| emoji == preview)
        });
        self.data_revision += 1;
    }

    /// What `row` shows for its image, for the snapshot; `None` for a row
    /// without one.
    pub(super) fn preview_state(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<&'static str> {
        let image = image_of(row)?;
        Some(self.previews.peek((account, room, image.preview)))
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
        let shown = self
            .previews
            .draw((account, room, image.preview), self.frames);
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
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(4.))
            .min_w_0()
            .child(self.render_preview(p, row.key, image, video, shown, asks))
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
        image: RowImage,
        video: Option<&RowFile>,
        shown: Shown,
        asks: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let view = self.preview_view(p);
        let id = format!("kyubi.panel.{view}.{p}.row.{}.image", key.0);
        let actual = match &shown {
            Shown::Picture(picture) => Some(picture.dimensions()),
            _ => None,
        };
        let most = if image.sticker { STICKER_MOST } else { MOST };
        let (width, height) = preview_size(image.size, actual, most);
        let frame = |width: f32, height: f32| -> Stateful<Div> {
            div()
                .id(SharedString::from(format!("preview-{p}-{}", key.0)))
                .debug_selector(|| format!("preview-{p}-{}", key.0))
                .w(scaled(width))
                .max_w_full()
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
            };
            return frame(width, height)
                .role(if video.is_some() {
                    Role::Button
                } else {
                    Role::Image
                })
                .aria_label(words)
                .relative()
                .cursor_pointer()
                .pressable(id, move |_, window: &mut Window, cx: &mut App| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(open.clone()), cx);
                })
                .child(pictured_later(picture, Cut::Rounded(RADIUS_CONTROL)).size_full())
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
fn image_of(row: &TimelineRow) -> Option<RowImage> {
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
            tile_words(&Shown::Loading, true, Some(1), true),
            "Loading sticker"
        );
    }
    /// A file's name stands in for the image it names, and goes once the
    /// image is there; a caption stays.
    #[test]
    fn a_file_name_gives_way_to_its_image() {
        for shown in [Shown::Held, Shown::TooLarge, Shown::Failed] {
            assert!(shows_text(false, &shown), "{}", shown.name());
            assert!(shows_text(true, &shown), "{}", shown.name());
        }
        assert!(!shows_text(false, &Shown::Loading));
        assert!(shows_text(true, &Shown::Loading));
    }
}
