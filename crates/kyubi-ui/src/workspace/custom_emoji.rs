// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Custom emoji: the image packs they come from, and their pictures in a
//! line of text and in a reaction
//! ([D510, D511](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Custom emoji and stickers](../../../../docs/ui-and-keyboard.md#custom-emoji-and-stickers)).
//!
//! A picture loads as an image preview does (`previews.rs`), under the same
//! settings, and until it is there its place is kept. One that does not load
//! is its name. GPUI's text holds glyphs alone, so in a message a picture is
//! painted over a character that draws nothing ([`PLACE`](crate::emoji::PLACE)).
//!
//! What a picture is called comes from its pack, or from the message that
//! holds it: a stranger's words, drawn as text. Its address is in no label,
//! no snapshot and no tooltip.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Div, Hitbox, HitboxBehavior, IntoElement as _, ParentElement as _,
    Pixels, SharedString, Styled as _, TextLayout, canvas, div, point, size,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::image_packs::{ImagePack, PackImage};
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::rows::{Reaction, RoomKey};
use kyubi_matrix::markdown::NO_NAME;
use tokio::sync::mpsc;

use super::Workspace;
use super::motions::{Made, Spot, moving, watched};
use super::previews::Shown;
use super::rich_rows::pill_pieces;
use crate::picture::{Cut, Picture, paint_made, paint_whole, pictured};
use crate::theme::scaled;

/// A room of one account: whose packs they are.
type At = (usize, RoomKey);

/// The image packs the window knows.
pub(super) struct PacksUi {
    known: HashMap<At, Arc<[ImagePack]>>,
    /// What was asked for by drawing, which only reads the workspace.
    asked: RefCell<HashSet<At>>,
    /// The rooms whose packs were looked for in what the account holds.
    looked: RefCell<HashSet<At>>,
    /// The asks, each with whether the homeserver may be asked too.
    wants: mpsc::UnboundedSender<(At, bool)>,
}

impl PacksUi {
    /// No packs yet, with the task that carries the asks to the actors.
    pub(super) fn new(cx: &mut Context<'_, Workspace>) -> Self {
        let (wants, mut asked) = mpsc::unbounded_channel::<(At, bool)>();
        cx.spawn(async move |this, cx| {
            while let Some((at, further)) = asked.recv().await {
                let load = |this: &mut Workspace| {
                    if further {
                        this.load_packs(at, true);
                    } else {
                        this.look_for_packs(at);
                    }
                };
                if this.update(cx, |this, _| load(this)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            known: HashMap::new(),
            asked: RefCell::default(),
            looked: RefCell::default(),
            wants,
        }
    }

    /// The packs of `at` as far as they are known, having asked for them if
    /// nothing did yet.
    pub(super) fn draw(&self, at: At) -> &[ImagePack] {
        if self.asked.borrow_mut().insert(at) {
            // The task ends only with the workspace.
            let _closed = self.wants.send((at, true));
        }
        self.known.get(&at).map_or(&[], |packs| packs)
    }

    /// The same for what neither a message nor a setting names, such as a
    /// most used reaction: having looked for them in what the account holds,
    /// and asked no homeserver.
    pub(super) fn held(&self, at: At) -> &[ImagePack] {
        if !self.asked.borrow().contains(&at) && self.looked.borrow_mut().insert(at) {
            let _closed = self.wants.send((at, false));
        }
        self.known.get(&at).map_or(&[], |packs| packs)
    }

    /// Lets the packs of account `of`'s rooms be asked for again, those known
    /// too: it synced, and while it was away they came from its store alone.
    pub(super) fn ask_again(&mut self, of: usize) {
        self.asked.borrow_mut().retain(|at| at.0 != of);
        self.looked.borrow_mut().retain(|at| at.0 != of);
    }

    /// Drops a removed account's packs.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.known.retain(|(of, _), _| *of != account);
        self.asked.borrow_mut().retain(|(of, _)| *of != account);
        self.looked.borrow_mut().retain(|(of, _)| *of != account);
    }
}

/// What a picture of a pack is written as: `:name:`.
pub(super) fn written(image: &PackImage) -> String {
    format!(":{}:", image.shortcode)
}

/// What a pack is called: its own name, a stranger's text, or words that
/// say what it is.
pub(super) fn pack_name(pack: &ImagePack) -> SharedString {
    match &pack.name {
        Some(name) => name.to_string().into(),
        None if pack.own => "Your pack".into(),
        None => "Unnamed pack".into(),
    }
}

/// Where a picture of `pack` is from, as the picker says it.
pub(super) fn from_pack(pack: &ImagePack) -> String {
    match &pack.name {
        Some(name) => format!("From {name}"),
        None if pack.own => "From your pack".to_owned(),
        None => "From an unnamed pack".to_owned(),
    }
}

/// A picture that is there or on its way, in its place; none for one that
/// is held back or failed, which is called by its name.
pub(super) fn placed(shown: Shown, side: f32) -> Option<Div> {
    match shown {
        Shown::Picture(picture) => Some(fitted(Some(picture), side)),
        Shown::Loading => Some(fitted(None, side)),
        Shown::Held | Shown::TooLarge | Shown::Failed | Shown::Updated => None,
    }
}

/// A reaction as it is shown.
#[derive(Clone)]
pub(super) struct ReactionKey {
    /// What it is called: an emoji or a text itself, a picture `:name:`.
    pub(super) name: SharedString,
    face: Face,
    /// Whether it is a picture of somebody's, drawn or not.
    custom: bool,
}

/// What of a reaction is drawn.
#[derive(Clone)]
enum Face {
    Text,
    /// A picture on its way, whose place is kept.
    Coming,
    Picture(Rc<Picture>),
}

impl ReactionKey {
    /// `reaction` where nothing says which room it is in: its own text, or
    /// for a picture the words that name none.
    pub(super) fn named(reaction: &Reaction) -> Self {
        // One that is no valid address may still name a homeserver.
        let key = reaction.key.trim_start().as_bytes();
        let address = key
            .get(..4)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"mxc:"));
        if reaction.image.is_some() || address {
            Self {
                name: NO_NAME.into(),
                face: Face::Text,
                custom: true,
            }
        } else {
            Self::text(reaction.key.clone())
        }
    }

    /// An emoji of Unicode's, or a text.
    pub(super) fn text(name: impl Into<SharedString>) -> Self {
        Self {
            name: name.into(),
            face: Face::Text,
            custom: false,
        }
    }

    /// The custom emoji `name`, of whose picture `shown` is there.
    pub(super) fn custom(name: SharedString, shown: Shown) -> Self {
        Self {
            name,
            face: match shown {
                Shown::Loading => Face::Coming,
                Shown::Picture(picture) => Face::Picture(picture),
                Shown::Held | Shown::TooLarge | Shown::Failed | Shown::Updated => Face::Text,
            },
            custom: true,
        }
    }

    /// Whether it is a picture of somebody's, drawn or not.
    pub(super) const fn is_custom(&self) -> bool {
        self.custom
    }

    /// Whether a picture is drawn, or on its way.
    pub(super) const fn is_picture(&self) -> bool {
        !matches!(self.face, Face::Text)
    }

    /// The reaction, a picture `side` design pixels wide and high.
    pub(super) fn drawn(&self, side: f32) -> AnyElement {
        match &self.face {
            Face::Text => crate::emoji::reaction_key(self.name.clone()).into_any_element(),
            Face::Coming => fitted(None, side).into_any_element(),
            Face::Picture(picture) => fitted(Some(Rc::clone(picture)), side).into_any_element(),
        }
    }
}

/// `picture` as large as it can be in a place of `side` by `side` design
/// pixels, or the place alone.
pub(super) fn fitted(picture: Option<Rc<Picture>>, side: f32) -> Div {
    div()
        .flex_none()
        .size(scaled(side))
        .flex()
        .items_center()
        .justify_center()
        .children(picture.map(|picture| {
            let (width, height) = shares(&picture);
            let sized = |d: Div| d.w(scaled(width * side)).h(scaled(height * side));
            sized(div()).child(match picture.scene().cloned() {
                Some(scene) => moving(picture, scene, Cut::Square, Made::Now)
                    .size_full()
                    .into_any_element(),
                None => pictured(picture, Cut::Square)
                    .size_full()
                    .into_any_element(),
            })
        }))
}

/// The width and height of `picture`, as shares of its longer side.
#[expect(
    clippy::cast_precision_loss,
    reason = "a small picture has at most 256 pixels a side"
)]
fn shares(picture: &Picture) -> (f32, f32) {
    let (width, height) = picture.dimensions();
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let longer = width.max(height);
    (width / longer, height / longer)
}

/// Covers `text` where it is drawn, and has `came` told of each of `places`
/// that can be seen there: one behind the cut of a line, or outside of what
/// the window shows, is not.
pub(super) fn when_seen<T: 'static>(
    layout: TextLayout,
    text: String,
    places: Vec<(Range<usize>, T)>,
    came: impl Fn(&T) + 'static,
) -> impl gpui::IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let drawn = layout.text();
            let mask = window.content_mask().bounds;
            for (range, what) in &places {
                if drawn.get(range.clone()) == text.get(range.clone())
                    && pill_pieces(&layout, &text, range)
                        .iter()
                        .any(|piece| !piece.intersect(&mask).is_empty())
                {
                    came(what);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Paints each picture over its place in `text`, once its `layout` is
/// placed. The pointer anywhere on the text plays those that move: one is
/// too small to aim at (D750). `at` names the place of the one it is given
/// the number of, or nothing where that one stands still.
pub(super) fn over_text(
    layout: TextLayout,
    text: String,
    pictures: Vec<(Range<usize>, Rc<Picture>)>,
    at: impl Fn(usize) -> Option<Spot> + 'static,
) -> impl gpui::IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox: Hitbox, window, cx| {
            let pointed = watched(&hitbox, window);
            // A text that is cut short has something else there, or nothing.
            let drawn = layout.text();
            for (n, (range, picture)) in pictures.iter().enumerate() {
                if drawn.get(range.clone()) != text.get(range.clone()) {
                    continue;
                }
                let Some(place) = pill_pieces(&layout, &text, range).first().copied() else {
                    continue;
                };
                let place = within(place, shares(picture));
                let scene = at(n).and_then(|spot| Some(picture.scene()?.at(spot)));
                match scene.and_then(|scene| scene.frame(place, pointed, window, cx)) {
                    Some(image) => paint_made(image, Cut::Square, place, window),
                    None => paint_whole(picture, place, window),
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The middle of `place` that a picture whose sides are in the proportion
/// of `shares` fills.
fn within(place: Bounds<Pixels>, (width, height): (f32, f32)) -> Bounds<Pixels> {
    let side = (place.size.width / width).min(place.size.height / height);
    let drawn = size(side * width, side * height);
    let left = place.left() + (place.size.width - drawn.width) / 2.;
    let top = place.top() + (place.size.height - drawn.height) / 2.;
    Bounds::new(point(left, top), drawn)
}

impl Workspace {
    /// Asks account `of`'s actor for the packs of a room, which answers
    /// with what it holds at once.
    pub(super) fn load_packs(&self, (account, room): At, drawn: bool) {
        self.packs.asked.borrow_mut().insert((account, room));
        if let Some(model) = self.accounts.get(account).filter(|m| !m.removed) {
            // A stopped account's packs are asked for once it syncs.
            let _stopped = model
                .handle
                .command(Command::LoadImagePacks { room, drawn });
        }
    }

    /// Asks for what account `of` holds of a room's packs alone.
    fn look_for_packs(&self, (account, room): At) {
        if let Some(model) = self.accounts.get(account).filter(|m| !m.removed) {
            let _stopped = model.handle.command(Command::HeldImagePacks { room });
        }
    }

    /// The packs a message in `room` may use through account `account`, in
    /// the order they are listed, as far as they are known.
    pub(super) fn image_packs(&self, account: usize, room: RoomKey) -> Arc<[ImagePack]> {
        let known = self.packs.known.get(&(account, room));
        known.map_or_else(|| Arc::from([]), Arc::clone)
    }

    /// Takes the packs of a room, which name its reactions.
    pub(super) fn packs_loaded(
        &mut self,
        account: usize,
        room: RoomKey,
        packs: Vec<ImagePack>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        let at = (account, room);
        if self
            .packs
            .known
            .get(&at)
            .is_some_and(|known| **known == packs)
        {
            return;
        }
        self.packs.known.insert(at, packs.into());
        // The `:` menu and an open picker offer them.
        self.completion.packs_loaded();
        if let Some(open) = &self.emoji_picker {
            open.packs_loaded(at, &self.image_packs(account, room), cx);
        }
        self.remeasure_rows(account, room, &|row| {
            row.reactions.iter().any(|r| r.image.is_some())
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// How `reaction`, of a message in `room`, is shown: a picture is called
    /// what the first pack that has it calls it (D510).
    pub(super) fn reaction_key(
        &self,
        account: usize,
        room: RoomKey,
        reaction: &Reaction,
    ) -> ReactionKey {
        let Some(picture) = reaction.image else {
            return ReactionKey::named(reaction);
        };
        ReactionKey::custom(
            self.picture_name(account, room, picture),
            self.pack_picture(account, room, picture),
        )
    }

    /// What is shown for a pack's `picture` in `room`, which is asked for if
    /// it was not yet.
    pub(super) fn pack_picture(&self, account: usize, room: RoomKey, picture: PreviewKey) -> Shown {
        self.previews.draw((account, room, picture), self.frames)
    }

    /// The pictures of the custom emoji at `uris`, as a draft in `room` holds
    /// them: those the room's packs have.
    pub(super) fn draft_pictures<'a>(
        &self,
        account: usize,
        room: RoomKey,
        uris: impl Iterator<Item = &'a str>,
    ) -> HashMap<&'a str, Shown> {
        uris.filter_map(|uri| {
            let packs = self.packs.draw((account, room));
            let mut images = packs.iter().flat_map(|pack| pack.images.iter());
            let image = images.find(|image| &*image.uri == uri)?;
            Some((uri, self.pack_picture(account, room, image.picture)))
        })
        .collect()
    }

    /// The name of a picture of one of `room`'s packs.
    fn picture_name(&self, account: usize, room: RoomKey, picture: PreviewKey) -> SharedString {
        let packs = self.packs.draw((account, room));
        let mut images = packs.iter().flat_map(|pack| pack.images.iter());
        let image = images.find(|image| image.picture == picture);
        image.map_or(NO_NAME.into(), |image| written(image).into())
    }

    /// The account and the room panel `p` shows the messages of.
    pub(super) fn messages_of(&self, p: u64) -> Option<At> {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p)?;
        let at = self.messages_at(panel)?;
        Some((at.account, at.room))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Bounds, point, px, size};
    use kyubi_matrix::account::image_packs::ImagePack;

    use super::{pack_name, within};

    fn pack(name: Option<&str>, own: bool) -> ImagePack {
        ImagePack {
            name: name.map(Arc::from),
            own,
            images: Vec::new().into(),
        }
    }

    #[test]
    fn a_pack_is_called_by_its_name() {
        let packs = [
            pack(Some("Foxes"), false),
            pack(None, true),
            pack(None, false),
        ];
        let names: Vec<_> = packs.iter().map(pack_name).collect();
        assert_eq!(names, ["Foxes", "Your pack", "Unnamed pack"]);
    }

    /// A picture keeps its proportions, fills its place one way and stands
    /// in the middle the other way.
    #[test]
    fn a_picture_stands_in_the_middle_of_its_place() {
        let place = Bounds::new(point(px(10.), px(20.)), size(px(30.), px(20.)));
        for (shares, origin, drawn) in [
            ((1., 1.), (15., 20.), (20., 20.)),
            ((1., 0.5), (10., 22.5), (30., 15.)),
            ((0.5, 1.), (20., 20.), (10., 20.)),
        ] {
            let expected = Bounds::new(
                point(px(origin.0), px(origin.1)),
                size(px(drawn.0), px(drawn.1)),
            );
            assert_eq!(within(place, shares), expected);
        }
    }
}
