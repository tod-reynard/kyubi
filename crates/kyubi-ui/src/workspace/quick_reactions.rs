// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The quick reactions
//! ([D515, D516](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Quick reactions](../../../../docs/ui-and-keyboard.md#quick-reactions)):
//! the user's own list, which keys send from too, and behind it what the
//! account sends most.
//!
//! Which are offered, in which order, and what a key sends is the core's
//! (`kyubi_core::quick_reactions`, component 165). This file reads the
//! settings, finds out what each entry names in the room, and draws.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    Action, AnyView, App, Context, FocusHandle, InteractiveElement as _, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};
use kyubi_core::quick_reactions::{listed, offered};
use kyubi_matrix::account::image_packs::PackImage;
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::reactions::unicode_emoji;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, TimelineRow};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_settings::groups::{MostUsed, Timeline};
use kyubi_settings::store::{Context as SettingsContext, Place};

use super::Workspace;
use super::custom_emoji::{ReactionKey, written};
use super::emoji_large::Large;
use super::message_ticks::Taken;
use super::messages_at::MessagesAt;
use crate::a11y::shortcut;
use crate::accounts::{QuickReact, React};
use crate::features::{MOST_USED, QUICK_REACTIONS};
use crate::settings::SettingsGlobal;
use crate::theme::{Tokens, scaled};

/// The size a quick reaction is drawn at, in design pixels.
const SIZE: f32 = 16.;

/// One quick reaction, to be drawn and sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Quick {
    /// What is sent.
    pub(super) key: String,
    /// Its place in the user's list, from 1; none for a most used one.
    pub(super) nth: Option<usize>,
    /// What it is called.
    name: SharedString,
    /// The picture of a custom emoji.
    picture: Option<PreviewKey>,
}

impl Quick {
    /// What its button is called.
    pub(super) fn label(&self) -> String {
        format!("React with {}", self.name)
    }

    /// Its end of an accessibility ID: by its place in the list, or among
    /// the most used from 1.
    fn id(&self, place: usize) -> String {
        match self.nth {
            Some(nth) => format!("quick.{nth}"),
            None => format!("most_used.{place}"),
        }
    }

    /// The action that sends it.
    pub(super) fn action(&self) -> React {
        React {
            key: self.key.clone(),
        }
    }
}

/// The ends of the accessibility IDs of `quick`, in their order.
pub(super) fn ids(quick: &[Quick]) -> Vec<String> {
    let first = quick.iter().filter(|one| one.nth.is_some()).count();
    let places = quick.iter().enumerate();
    places
        .map(|(at, one)| one.id((at + 1).saturating_sub(first)))
        .collect()
}

/// What an entry of the list, or a reaction sent before, is in a room.
#[derive(Clone)]
struct Found {
    key: String,
    name: SharedString,
    picture: Option<PreviewKey>,
}

impl Found {
    fn emoji(emoji: &'static emojis::Emoji) -> Self {
        Self {
            key: emoji.as_str().to_owned(),
            name: emoji.name().into(),
            picture: None,
        }
    }

    fn image(image: &PackImage) -> Self {
        Self {
            key: image.uri.to_string(),
            name: written(image).into(),
            picture: Some(image.picture),
        }
    }
}

/// The name an entry gives, without its colons.
fn bare(entry: &str) -> &str {
    let entry = entry.trim();
    let inside = entry.strip_prefix(':').and_then(|e| e.strip_suffix(':'));
    inside.unwrap_or(entry)
}

/// The emoji of Unicode's that `entry` is or names.
fn named_emoji(entry: &str) -> Option<&'static emojis::Emoji> {
    unicode_emoji(entry.trim()).or_else(|| crate::emoji_table::with_code(bare(entry)))
}

/// A number for each reaction, by its key: what the core is asked with.
#[derive(Default)]
struct Numbers(HashMap<String, u64>);

impl Numbers {
    fn of(&mut self, key: &str) -> u64 {
        let next = self.0.len() as u64;
        *self.0.entry(key.to_owned()).or_insert(next)
    }
}

/// The two settings, as they hold in one place.
struct Settings {
    list: Vec<String>,
    most: usize,
}

impl Workspace {
    /// The settings in `room` of account `account`, or in a thread of it. One
    /// the actor has not resolved, or cannot, is the account's, and failing
    /// that the registered default: they say only what is offered.
    fn quick_settings(
        &self,
        (account, room): (usize, RoomKey),
        target: LookupFor,
        cx: &App,
    ) -> Settings {
        let read = |key: &str| {
            let of_room = self.features.room_value(account, room, target, key);
            of_room.cloned().or_else(|| {
                let acct = self.accounts.get(account)?.acct.to_string();
                let context = SettingsContext::Account {
                    account: &acct,
                    place: Place::Account,
                };
                let settings = cx.try_global::<SettingsGlobal>()?;
                let stack = settings.0.stack(&context).ok()?;
                Some(stack.get(key).ok()?.value)
            })
        };
        let list = read(QUICK_REACTIONS).and_then(|value| serde_json::from_value(value).ok());
        let most = read(MOST_USED).and_then(|value| serde_json::from_value::<MostUsed>(value).ok());
        Settings {
            list: list.unwrap_or_else(|| Timeline::default().quick_reactions),
            most: usize::from(most.unwrap_or_default().get()),
        }
    }

    /// What `entry` of the user's list is in a room: an emoji of Unicode's by
    /// itself or by its name, or the custom one the first of the room's packs
    /// that has the name calls so. Only a name that needs the packs asks for
    /// them, as a custom emoji that a message shows does: the user set it.
    fn quick_entry(&self, at: (usize, RoomKey), entry: &str) -> Option<Found> {
        if let Some(emoji) = named_emoji(entry) {
            return Some(Found::emoji(emoji));
        }
        let name = bare(entry);
        if name.is_empty() {
            return None;
        }
        let mut images = self.packs.draw(at).iter().flat_map(|pack| &*pack.images);
        images
            .find(|image| image.emoji && *image.shortcode == *name)
            .map(Found::image)
    }

    /// What the reaction `key`, sent before, is in a room; none for a custom
    /// one the room does not have.
    fn used_entry(&self, at: (usize, RoomKey), key: &str) -> Option<Found> {
        if let Some(emoji) = unicode_emoji(key) {
            return Some(Found::emoji(emoji));
        }
        let mut images = self.packs.held(at).iter().flat_map(|pack| &*pack.images);
        images.find(|image| *image.uri == *key).map(Found::image)
    }

    /// The quick reactions offered for a message of `at`, but for those
    /// `hidden` keys mean.
    pub(super) fn quick_reactions<'a>(
        &self,
        at: MessagesAt,
        hidden: impl Iterator<Item = &'a str>,
        cx: &App,
    ) -> Vec<Quick> {
        let place = (at.account, at.room);
        let settings = self.quick_settings(place, LookupFor::of(at.thread.as_ref()), cx);
        let mut numbers = Numbers::default();
        let mut found: HashMap<u64, Found> = HashMap::new();
        let mut number = |one: Found| {
            let number = numbers.of(&one.key);
            found.entry(number).or_insert(one);
            number
        };
        let list: Vec<Option<u64>> = settings
            .list
            .iter()
            .map(|entry| self.quick_entry(place, entry).map(&mut number))
            .collect();
        // Those that are not offered are not looked up either.
        let used = self.accounts.get(at.account).filter(|_| settings.most > 0);
        let used: Vec<u64> = used
            .into_iter()
            .flat_map(|model| &model.most_used)
            .filter_map(|key| self.used_entry(place, key).map(&mut number))
            .collect();
        let hidden: Vec<u64> = hidden.map(|key| numbers.of(key)).collect();
        offered(&list, &used, settings.most, &hidden)
            .into_iter()
            .filter_map(|one| {
                let Found { key, name, picture } = found.get(&one.key)?.clone();
                Some(Quick {
                    key,
                    nth: one.nth,
                    name,
                    picture,
                })
            })
            .collect()
    }

    /// What the `nth` of the user's list sends in the place of `at`, or none,
    /// with the reason in the status line.
    fn nth_quick(
        &mut self,
        at: MessagesAt,
        nth: usize,
        cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        let place = (at.account, at.room);
        let target = LookupFor::of(at.thread.as_ref());
        // Another list might send another reaction than the key means here.
        if self
            .features
            .lacks_room_value(at.account, at.room, target, QUICK_REACTIONS)
        {
            self.refuse("Refused: the settings of this room are not read yet", cx);
            return None;
        }
        let settings = self.quick_settings(place, target, cx);
        let mut numbers = Numbers::default();
        let mut keys = Vec::new();
        let list: Vec<Option<u64>> = settings
            .list
            .iter()
            .map(|entry| {
                let key = self.quick_entry(place, entry)?.key;
                let number = numbers.of(&key);
                keys.push((number, key));
                Some(number)
            })
            .collect();
        let chosen = listed(&list, nth);
        let key = chosen.and_then(|chosen| keys.into_iter().find(|(number, _)| *number == chosen));
        if key.is_none() {
            let why = format!("Refused: quick reaction {nth} is not set, or this room lacks it");
            self.refuse(why, cx);
        }
        key.map(|(_, key)| key)
    }

    /// `timeline::QuickReact`: reacts to the selected message with the `nth`
    /// of the user's list, or takes that reaction back; with messages ticked,
    /// to all of those (D1011).
    pub(super) fn quick_react(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        if !matches!(self.messages_taken(panel.raw()), Taken::Selected)
            && let Some(at) = self.messages_at(panel)
        {
            if let Some(key) = self.nth_quick(at, nth, cx) {
                self.react_to_ticked(panel.raw(), key, window, cx);
            }
            return;
        }
        if let Some((at, row)) = self.chosen_in_focus(cx) {
            self.quick_react_to(at, nth, &row, window, cx);
        }
    }

    /// The same to `row` of `at`.
    pub(super) fn quick_react_to(
        &mut self,
        at: MessagesAt,
        nth: usize,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(key) = self.nth_quick(at, nth, cx) {
            self.react_at(at, key, row, window, cx);
        }
    }

    /// Looks for the packs of a room in view, or of a thread of it, where a
    /// quick reaction needs them, so that a menu opened later has it at once.
    pub(super) fn ready_quick_reactions(
        &self,
        at: (usize, RoomKey),
        thread: Option<&ThreadKey>,
        cx: &App,
    ) {
        let settings = self.quick_settings(at, LookupFor::of(thread), cx);
        for entry in settings.list {
            let _found = self.quick_entry(at, &entry);
        }
        let used = self.accounts.get(at.0).filter(|_| settings.most > 0);
        for key in used.into_iter().flat_map(|model| &model.most_used) {
            let _found = self.used_entry(at, key);
        }
    }

    /// A button of `quick`, shown in the place `at`, whose tooltip has it
    /// large with its names, and the key that sends it where `focus` is. The
    /// caller says what a press does.
    pub(super) fn quick_button(
        &self,
        id: &str,
        quick: &Quick,
        at: (usize, RoomKey),
        focus: Option<FocusHandle>,
    ) -> gpui::Stateful<gpui::Div> {
        let shown = match quick.picture {
            Some(picture) => {
                let picture = self.pack_picture(at.0, at.1, picture);
                ReactionKey::custom(quick.name.clone(), picture)
            }
            None => ReactionKey::text(quick.key.clone()),
        };
        let drawn = shown.drawn(SIZE);
        gpui::div()
            .id(SharedString::from(id.to_owned()))
            .aria_label(quick.label())
            .tooltip(tip(shown, quick.nth, focus, Rc::new(self.tokens.clone())))
            .cursor_pointer()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_size(scaled(SIZE))
            // A name stands in for a picture that is held back.
            .max_w(scaled(120.))
            .truncate()
            .child(drawn)
    }

    /// What the palette offers of the user's list for the selected message:
    /// each one's place and name.
    pub(super) fn quick_offers(&self, at: MessagesAt, cx: &App) -> Vec<(usize, String)> {
        let quick = self.quick_reactions(at, std::iter::empty(), cx).into_iter();
        quick
            .filter_map(|one| Some((one.nth?, one.name.to_string())))
            .collect()
    }
}

/// The tooltip of a quick reaction.
fn tip(
    key: ReactionKey,
    nth: Option<usize>,
    focus: Option<FocusHandle>,
    tokens: Rc<Tokens>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    Large::of(key).tip_with(tokens, move |window, cx| {
        let action: Box<dyn Action> = Box::new(QuickReact { nth: nth? });
        shortcut(action.as_ref(), focus.as_ref()?, window, cx)
    })
}

#[cfg(test)]
mod tests {
    use super::{bare, named_emoji};

    /// An entry is an emoji in any form or its name, with or without colons.
    #[test]
    fn an_entry_is_an_emoji_or_its_name() {
        let heart = "\u{2764}\u{fe0f}";
        for (entry, emoji) in [
            ("\u{1f389}", Some("\u{1f389}")),
            (" :tada: ", Some("\u{1f389}")),
            ("tada", Some("\u{1f389}")),
            ("+1", Some("\u{1f44d}")),
            ("\u{2764}", Some(heart)),
            (":heart:", Some(heart)),
            ("mxc://example.org/fox", None),
            ("fox_that_waves", None),
            ("", None),
            ("::", None),
        ] {
            let found = named_emoji(entry).map(emojis::Emoji::as_str);
            assert_eq!(found, emoji, "{entry:?}");
        }
        assert_eq!(
            [bare(":fox:"), bare("fox"), bare("::"), bare(":")],
            ["fox", "fox", "", ":"]
        );
    }
}
