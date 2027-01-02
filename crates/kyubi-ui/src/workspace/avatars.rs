// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Avatars in the interface: those of accounts, rooms, spaces and people,
//! and what is drawn where there is no image
//! ([ui-and-keyboard.md, Avatars](../../../../docs/ui-and-keyboard.md#avatars)).
//!
//! Drawing an avatar whose image is not here asks for it: each frame names
//! all that it draws and lacks, and one foreground task gives each account's
//! actor its own (`Command::LoadAvatars`), never another account's (D11), and
//! only where that is not what the frame before said. So the actor knows what
//! is on the screen and loads that first (D1155), and the actors spread their
//! requests so that two showing one room do not ask together. The actor
//! decides through the core whether each may be fetched at all, and only an
//! image it fetched comes back. Until then, and for good where none does, the
//! name's initials stand on a colour: the sender's for a person, the marker's
//! for an account.
//!
//! The window keeps so many images and drops the one drawn longest ago
//! (`kyubi_core::avatar_queue::lets_go`). It asks for that again when it draws
//! it, and the account's own store has it.
//!
//! An image is decoded from a PNG kyubi wrote, never from a server's bytes,
//! and drawn resized to the device pixels it covers (D143, `picture`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, div, prelude::FluentBuilder as _, relative,
};
use kyubi_core::avatar_queue::{Tell, lets_go, tell};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::avatars::{AvatarAsk, AvatarImage, AvatarKey, AvatarWant, Face};
use kyubi_matrix::account::rows::RoomKey;
use tokio::sync::mpsc;
use unicode_segmentation::UnicodeSegmentation as _;

use super::Workspace;
use super::identity::Element;
use crate::picture::{Cut, Picture, pictured};
use crate::theme::shape::{self, Corner};
use crate::theme::{OUTLINE, Tokens, scaled};

/// The size of an account's avatar as a badge on another (D496).
const BADGE: f32 = 11.;
/// How far the badge reaches past the corner it is on.
const BADGE_OUT: f32 = 4.;
/// The gap around it.
const BADGE_GAP: f32 = 1.5;

/// The outline an avatar is cut to: people are round, and so is a direct chat
/// with one of them (D1380), rooms and spaces are rounded squares, and
/// accounts are squares rounded a little more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Person,
    Room,
    Account,
}

/// An avatar an account's view wants: the account's index, and which.
type Want = (usize, AvatarWant);

/// An image, and the frame that last drew it.
struct Kept {
    picture: Rc<Picture>,
    drawn: Cell<u64>,
}

/// An avatar that the frame `frame` drew without an image.
struct Lacking {
    frame: u64,
    account: usize,
    ask: AvatarAsk,
}

/// The window's avatar images. Drawing only reads the workspace, so what a
/// frame notes is behind cells. Frames are counted by the workspace.
pub(super) struct AvatarsUi {
    /// The images, by the account that fetched them.
    images: HashMap<(usize, AvatarKey), Kept>,
    /// What was asked for, whether or not it came, and the frame that last
    /// drew it without an image.
    asked: RefCell<HashMap<Want, u64>>,
    /// What the frames drew and lacked since the actors were last told.
    lacking: RefCell<Vec<Lacking>>,
    /// What each account was told last.
    told: HashMap<usize, Vec<AvatarWant>>,
    /// Wakes the task that tells the actors.
    wake: mpsc::UnboundedSender<()>,
}

impl AvatarsUi {
    /// No images yet, with the task that carries the asks to the actors.
    pub(super) fn new(cx: &mut Context<'_, Workspace>) -> Self {
        let (wake, mut woken) = mpsc::unbounded_channel::<()>();
        cx.spawn(async move |this, cx| {
            while woken.recv().await.is_some() {
                if this.update(cx, |this, _| this.tell_lacking()).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            images: HashMap::new(),
            asked: RefCell::default(),
            lacking: RefCell::default(),
            told: HashMap::new(),
            wake,
        }
    }

    /// What each account is to be told, one list for each frame, in their
    /// order: all that the frame drew and lacked, unless that is what the
    /// account was told last.
    fn take_news(&mut self) -> Vec<(usize, Vec<AvatarAsk>)> {
        let mut frames: Vec<(u64, usize, Vec<AvatarAsk>)> = Vec::new();
        for Lacking {
            frame,
            account,
            ask,
        } in self.lacking.take()
        {
            let list = frames
                .iter_mut()
                .find(|(of, by, _)| (*of, *by) == (frame, account));
            match list {
                Some((_, _, asks)) => asks.push(ask),
                None => frames.push((frame, account, vec![ask])),
            }
        }
        let mut tell = Vec::new();
        for (_, account, asks) in frames {
            let wants: Vec<AvatarWant> = asks.iter().map(|ask| ask.want).collect();
            let news = asks.iter().any(|ask| ask.anew);
            if news || self.told.get(&account) != Some(&wants) {
                self.told.insert(account, wants);
                tell.push((account, asks));
            }
        }
        tell
    }

    /// Takes an image `account`'s actor fetched. A PNG that does not decode
    /// is dropped, and the initials stay.
    #[expect(
        clippy::disallowed_methods,
        reason = "kyubi wrote this PNG from pixels it got from the decoding process"
    )]
    fn loaded(&mut self, account: usize, avatar: AvatarKey, image: &AvatarImage, frame: u64) {
        let decoded = kyubi_media::prepare(kyubi_media::ImageFormat::Png, &image.0);
        if let Ok(decoded) = decoded {
            let picture = Rc::new(Picture::new(decoded.into_rgba8()));
            // No frame drew it yet, and the next one is to find it.
            let drawn = Cell::new(frame);
            self.images
                .insert((account, avatar), Kept { picture, drawn });
            self.let_go(frame);
        }
    }

    /// Drops images while there are too many, by the core's answer. What is
    /// dropped is asked for again when it is drawn.
    fn let_go(&mut self, frame: u64) {
        loop {
            let (places, drawn): (Vec<_>, Vec<_>) = self
                .images
                .iter()
                .map(|(place, kept)| (*place, kept.drawn.get()))
                .unzip();
            let Some(place) = lets_go(&drawn, frame).and_then(|at| places.get(at)) else {
                return;
            };
            self.images.remove(place);
            self.asked
                .borrow_mut()
                .retain(|(account, want), _| (*account, want.avatar) != *place);
        }
    }

    /// Lets `wants` of `account` be asked for again when they are drawn: its
    /// actor put them off. Nothing is drawn for that, or a window that shows
    /// more than may wait would never come to rest.
    pub(super) fn put_off(&self, account: usize, wants: &[AvatarWant]) {
        let mut asked = self.asked.borrow_mut();
        for want in wants {
            asked.remove(&(account, *want));
        }
    }

    /// Lets what did not come for account `of`, or for any where `of` is
    /// `None`, be asked for again: the account's state or a setting
    /// changed, and either may be why it did not. One account's state
    /// never makes another ask (D11).
    pub(super) fn ask_again(&self, of: Option<usize>) {
        self.asked.borrow_mut().retain(|(account, want), _| {
            of.is_some_and(|of| of != *account)
                || self.images.contains_key(&(*account, want.avatar))
        });
    }

    /// Drops a removed account's images and what was asked for it.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.images.retain(|(of, _), _| *of != account);
        self.asked.borrow_mut().retain(|(of, _), _| *of != account);
        self.lacking
            .borrow_mut()
            .retain(|lacking| lacking.account != account);
        self.told.remove(&account);
    }

    /// The image, or none, having asked for it, for the frame `frame`.
    fn image(&self, account: usize, want: AvatarWant, frame: u64) -> Option<Rc<Picture>> {
        if let Some(image) = self.held(account, want.avatar, frame) {
            return Some(image);
        }
        let last = self.asked.borrow_mut().insert((account, want), frame);
        let anew = match tell(last, frame) {
            Tell::Ask => true,
            Tell::Still => false,
            Tell::Nothing => return None,
        };
        let mut lacking = self.lacking.borrow_mut();
        if lacking.is_empty() {
            // The task ends only with the workspace.
            let _closed = self.wake.send(());
        }
        lacking.push(Lacking {
            frame,
            account,
            ask: AvatarAsk { want, anew },
        });
        None
    }

    /// The image if it is here, which the frame `frame` draws; it is not
    /// asked for.
    fn held(&self, account: usize, avatar: AvatarKey, frame: u64) -> Option<Rc<Picture>> {
        let kept = self.images.get(&(account, avatar))?;
        kept.drawn.set(frame);
        Some(Rc::clone(&kept.picture))
    }

    /// Whether `account`'s image of `avatar` is here.
    #[cfg(test)]
    pub(super) fn holds(&self, account: usize, avatar: AvatarKey) -> bool {
        self.images.contains_key(&(account, avatar))
    }
}

/// The letters that stand for a name: the first of its first two words,
/// passing over the sigil of an ID or an alias.
pub(crate) fn initials(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

/// A square of `size` design pixels cut to `shape`.
fn frame(shape: Shape, size: f32) -> Div {
    let frame = div()
        .flex_none()
        .size(scaled(size))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden();
    match radius(shape, size) {
        None => frame.rounded_full(),
        Some(radius) => frame.rounded(radius),
    }
}

/// The radius of a `shape`'s corners at `size` design pixels: `None` for
/// round, as people's are unless `appearance.shape.round_people` is off.
fn radius(shape: Shape, size: f32) -> Option<Corner> {
    match shape {
        Shape::Person if shape::round_people() => None,
        Shape::Person | Shape::Room if size < 20. => Some(Corner::Small(3.)),
        Shape::Person | Shape::Room => Some(Corner::Picture(0., size)),
        Shape::Account if size < 24. => Some(Corner::Small(4.)),
        Shape::Account => Some(Corner::Picture(2., size)),
    }
}

/// The colours of an avatar that has no picture.
#[derive(Clone)]
pub(super) struct Tile {
    back: Hsla,
    ink: Hsla,
    /// A hairline round the tile, where its colour alone is too close to
    /// what may lie under it.
    edge: Option<Hsla>,
}

impl Tile {
    /// A tile in an identity colour.
    pub(super) const fn coloured(tokens: &Tokens, back: Hsla) -> Self {
        Self {
            back,
            ink: tokens.background,
            edge: None,
        }
    }

    /// A plain raised tile under muted ink.
    pub(super) const fn plain(tokens: &Tokens) -> Self {
        Self {
            back: tokens.surface_raised,
            ink: tokens.text_muted,
            edge: Some(tokens.divider),
        }
    }
}

/// `letters` centred in `frame`, on `tile`.
fn lettered(frame: Div, letters: String, size: f32, tile: &Tile) -> Div {
    frame
        .bg(tile.back)
        .when_some(tile.edge, |frame, edge| {
            frame.border(OUTLINE).border_color(edge)
        })
        .text_color(tile.ink)
        .font_weight(FontWeight::BOLD)
        .text_size(scaled((size * 0.42).max(7.5)))
        .line_height(relative(1.))
        .child(letters)
}

/// `image` covering `frame`, cut to `shape`, at one pixel of it per device
/// pixel (D143).
fn with_picture(frame: Div, shape: Shape, size: f32, image: Rc<Picture>) -> Div {
    let cut = match radius(shape, size) {
        None => Cut::Round,
        Some(radius) => Cut::Rounded(radius),
    };
    frame.child(pictured(image, cut).size_full())
}

/// A round avatar that can be drawn later, without the workspace.
#[derive(Clone)]
pub(super) enum Portrait {
    /// The image.
    Image(Rc<Picture>),
    /// The letters, on their tile.
    Letters(String, Tile),
}

impl Portrait {
    /// The avatar, `size` design pixels across.
    pub(super) fn drawn(&self, size: f32) -> Div {
        let frame = frame(Shape::Person, size);
        match self {
            Self::Image(image) => with_picture(frame, Shape::Person, size, Rc::clone(image)),
            Self::Letters(letters, tile) => lettered(frame, letters.clone(), size, tile),
        }
    }
}

impl Workspace {
    /// Gives each account's actor what the last frames drew and lacked.
    fn tell_lacking(&mut self) {
        for (account, asks) in self.avatars.take_news() {
            if let Some(model) = self.accounts.get(account).filter(|m| !m.removed) {
                // A stopped account shows initials.
                let _stopped = model.handle.command(Command::LoadAvatars { asks });
            }
        }
    }

    /// Takes an image `account`'s actor fetched, unless the account has
    /// been removed since: its images are gone for good.
    pub(super) fn avatar_loaded(&mut self, account: usize, avatar: AvatarKey, image: &AvatarImage) {
        if self.accounts.get(account).is_some_and(|m| !m.removed) {
            self.avatars.loaded(account, avatar, image, self.frames);
        }
    }

    /// The avatar of a person in `room`, as `account` sees them: round, with
    /// no ring (D117), and with their initials on their own colour where
    /// there is no image, or on a plain tile where the avatars' switch is off
    /// (D499).
    pub(super) fn sender_face(
        &self,
        account: usize,
        room: RoomKey,
        face: Face,
        name: &str,
        size: f32,
    ) -> Div {
        self.person_portrait(account, room, face, name).drawn(size)
    }

    /// [`Self::sender_face`], to be drawn later.
    pub(super) fn person_portrait(
        &self,
        account: usize,
        room: RoomKey,
        face: Face,
        name: &str,
    ) -> Portrait {
        match self.face_image(account, Some(room), face) {
            Some(image) => Portrait::Image(image),
            None => Portrait::Letters(initials(name), self.fallback_tile(face.seed)),
        }
    }

    /// A person's avatar as [`Self::sender_face`] draws it, for a link that
    /// names them. Unless `asks`, the image comes only from this window or
    /// from the account's own store: the homeserver is not asked for it
    /// (D713).
    pub(super) fn linked_avatar(
        &self,
        (account, room): (usize, RoomKey),
        face: Face,
        name: &str,
        size: f32,
        asks: bool,
    ) -> Div {
        let frame = frame(Shape::Person, size);
        let image = face.avatar.and_then(|avatar| {
            let room = Some(room);
            self.avatars
                .image(account, AvatarWant { avatar, room, asks }, self.frames)
        });
        if let Some(image) = image {
            with_picture(frame, Shape::Person, size, image)
        } else {
            lettered(frame, initials(name), size, &self.fallback_tile(face.seed))
        }
    }

    /// A person's avatar as [`Self::sender_face`] draws it, with the image
    /// only where it was loaded for another view: the initials stand
    /// otherwise, and nothing is asked for.
    pub(super) fn person_avatar_held(
        &self,
        account: usize,
        face: Face,
        name: &str,
        size: f32,
    ) -> Div {
        let frame = frame(Shape::Person, size);
        let image = face
            .avatar
            .and_then(|avatar| self.avatars.held(account, avatar, self.frames));
        if let Some(image) = image {
            with_picture(frame, Shape::Person, size, image)
        } else {
            lettered(frame, initials(name), size, &self.fallback_tile(face.seed))
        }
    }

    /// The avatar of a room or a space: its image, or its initials on its
    /// hashed colour, as a person's (D106), or on a plain tile where the
    /// avatars' switch is off (D499). A direct chat with one person has their
    /// outline, as its `face` says (D1380).
    pub(super) fn room_face(
        &self,
        account: usize,
        room: RoomKey,
        face: Face,
        name: &str,
        size: f32,
    ) -> Div {
        let image = self.face_image(account, Some(room), face);
        self.room_tile(image, face, name, size)
    }

    /// [`Self::room_face`] with an image that is here already, or the
    /// initials: nothing is asked for. For a view of several accounts'
    /// rooms, which would have them ask at about the same time (D11).
    pub(super) fn held_room_face(&self, account: usize, face: Face, name: &str, size: f32) -> Div {
        let image = face
            .avatar
            .and_then(|avatar| self.avatars.held(account, avatar, self.frames));
        self.room_tile(image, face, name, size)
    }

    /// The avatar of a room with this image, or with its initials.
    pub(super) fn room_tile(
        &self,
        image: Option<Rc<Picture>>,
        face: Face,
        name: &str,
        size: f32,
    ) -> Div {
        let shape = if face.person {
            Shape::Person
        } else {
            Shape::Room
        };
        let frame = frame(shape, size);
        if let Some(image) = image {
            with_picture(frame, shape, size, image)
        } else {
            lettered(frame, initials(name), size, &self.fallback_tile(face.seed))
        }
    }

    /// The avatar of account `account`: its own image, or its marker's tag or
    /// its initials, on the colour of its user ID where the avatars' switch
    /// is on and the ID is known, and else on a plain raised tile under
    /// muted ink (D127). Never on a colour from the account's place in the
    /// list (D140).
    pub(super) fn account_face(&self, account: usize, size: f32) -> Div {
        self.account_tile(self.account_image(account), account, size)
    }

    /// Account `account`'s own image, which is asked for.
    pub(super) fn account_image(&self, account: usize) -> Option<Rc<Picture>> {
        let profile = self.accounts.get(account)?.own_profile.as_ref()?;
        self.face_image(account, None, profile.face)
    }

    /// The tile of account `account`'s letters.
    fn own_tile(&self, account: usize) -> Tile {
        self.account_identity(Element::Avatars, account)
            .map_or_else(
                || Tile::plain(&self.tokens),
                |colour| Tile::coloured(&self.tokens, colour),
            )
    }

    /// [`Self::account_face`] with an image that is here already, or the
    /// letters: nothing is asked for ([`Self::held_room_face`]).
    pub(super) fn held_account_face(&self, account: usize, size: f32) -> Div {
        self.account_tile(self.held_account_image(account), account, size)
    }

    /// Account `account`'s own image if it is here already; it is not asked
    /// for.
    pub(super) fn held_account_image(&self, account: usize) -> Option<Rc<Picture>> {
        let avatar = self
            .accounts
            .get(account)?
            .own_profile
            .as_ref()?
            .face
            .avatar?;
        self.avatars.held(account, avatar, self.frames)
    }

    /// `shown`, the avatar of a room or a person, with the account's own as
    /// a badge on its lower right corner (D496), named `selector` in tests.
    /// A gap in `back`, the colour under both, keeps the two apart. The badge
    /// has one letter at most: two are unreadable at its size.
    pub(super) fn with_account(
        &self,
        shown: impl IntoElement,
        account: usize,
        back: Hsla,
        selector: String,
    ) -> Div {
        let badge = self.account_tile(self.account_image(account), account, BADGE);
        div()
            .flex_none()
            .relative()
            .mr(scaled(BADGE_OUT))
            .child(shown)
            .child(
                div()
                    .absolute()
                    .right(scaled(-BADGE_OUT - BADGE_GAP))
                    .bottom(scaled(-BADGE_OUT - BADGE_GAP))
                    .p(scaled(BADGE_GAP))
                    .rounded(Corner::Small(4. + BADGE_GAP))
                    .bg(back)
                    .child(badge.debug_selector(|| selector)),
            )
    }

    fn account_tile(&self, image: Option<Rc<Picture>>, account: usize, size: f32) -> Div {
        let frame = frame(Shape::Account, size);
        if self.accounts.get(account).is_none() {
            return frame;
        }
        if let Some(image) = image {
            return with_picture(frame, Shape::Account, size, image);
        }
        let mut letters = self.account_initials(account);
        if size <= BADGE {
            letters = letters.graphemes(true).take(1).collect();
        }
        lettered(frame, letters, size, &self.own_tile(account))
    }

    /// The letters that stand for account `account`: its marker's tag, or
    /// the initials of its display name or, until that is known, of its user
    /// name, or its place.
    pub(super) fn account_initials(&self, account: usize) -> String {
        let Some(model) = self.accounts.get(account) else {
            return String::new();
        };
        if let Some(tag) = &model.marker.tag {
            return tag.clone();
        }
        let named = model
            .own_profile
            .as_ref()
            .and_then(|p| p.display_name.as_deref())
            .or_else(|| model.user_id.as_deref()?.split(':').next())
            .map(initials)
            .filter(|letters| !letters.is_empty());
        named.unwrap_or_else(|| (account + 1).to_string())
    }

    /// The image `want` names of `account`, or none, having asked for it.
    pub(super) fn avatar_image(&self, account: usize, want: AvatarWant) -> Option<Rc<Picture>> {
        self.avatars.image(account, want, self.frames)
    }

    fn face_image(&self, account: usize, room: Option<RoomKey>, face: Face) -> Option<Rc<Picture>> {
        let avatar = face.avatar?;
        let asks = true;
        self.avatars
            .image(account, AvatarWant { avatar, room, asks }, self.frames)
    }
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn a_names_initials() {
        for (name, letters) in [
            ("Matrix Core", "MC"),
            ("mara", "M"),
            ("#rust-verus:example.org", "RV"),
            ("@kai:example.org", "K"),
            ("Open Source Project Rooms", "OS"),
            ("九尾", "九"),
            ("", ""),
            ("🦊 den", "D"),
        ] {
            assert_eq!(initials(name), letters, "{name}");
        }
    }
}
