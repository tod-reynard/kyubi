// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Vim's modes in the composers of timelines and threads
//! ([ui-and-keyboard.md, Vim keys](../../../../docs/ui-and-keyboard.md#vim-keys),
//! D560 to D563).
//!
//! `kyubi_core::vim` says what each key does to a text; here its keys come
//! from GPUI and its edits go to the text field. A key that a binding takes
//! reaches the modes through [`actions::Press`], and any other through the
//! listener on the panel ([`Workspace::vim_key_down`]), which keeps it from
//! being typed unless the core leaves it to the field. Each composer's state
//! follows its field in every frame ([`Workspace::follow_vim`]), so what a
//! pointer, a completion or an input method did is known before the next
//! key.
//!
//! Registers are an account's, in memory alone (D562). No draft, no
//! register and no character a key named is logged or in a key context, and
//! the snapshot has the mode and the keys that wait, never text.

mod counts;
mod modal;
mod registers;
mod text;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use gpui::{
    Action, App, Context, Entity, EntityId, Focusable as _, IntoElement, KeyContext, KeyDownEvent,
    Keystroke, Styled as _, Window, canvas, fill, point, px, size,
};
use gpui_base::input::{InputEditorStyle, TextareaState};
use kyubi_core::layout::PanelId;
use kyubi_core::timeline_list::{Move, selection_place};
use kyubi_core::vim::{Command, Key, Mode, Press, Source, Then};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::groups::KeymapPreset;

use self::modal::Modal;
use self::registers::{Register, Registers};
use super::status_bar::Lead;
use super::timeline_list::RowMove;
use super::{PanelKind, Workspace, paste_check};
use crate::accounts::composer;
use crate::clipboard;
use crate::live_region::LiveRegion;

/// The composer's Vim keys as an action.
pub mod actions {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Press `keys` in the focused composer as Vim's modes take them, one
    /// after another with a space between: `d d`, `escape`, `"` or `ctrl-r`.
    /// For your own key bindings: `j k` in Insert can be
    /// `{ "keys": "escape" }`. The composer must have the keyboard.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = vim)]
    #[expect(
        clippy::unsafe_derive_deserialize,
        reason = "gpui's Action derive writes the unsafe code, not these fields"
    )]
    pub struct Press {
        /// The keys.
        pub keys: String,
    }
}

/// What the workspace keeps for the modes.
#[derive(Default)]
pub(super) struct VimUi {
    /// By the composer's field.
    texts: HashMap<EntityId, Modal>,
    /// The registers of each account.
    registers: HashMap<AcctId, Registers>,
    /// The fields given another draft since the last frame, which no undo
    /// leads back over.
    fresh: RefCell<BTreeSet<EntityId>>,
    /// The count pressed outside text, for the next key that moves.
    count: Option<u32>,
    /// Whether the moves of a count are being carried out, which go on in a
    /// composer that one of them led to.
    counting: bool,
    /// The fields that draw no caret of their own, as the mode has another.
    bare: BTreeSet<EntityId>,
}

#[cfg(test)]
impl VimUi {
    /// Whether a field draws no caret of its own.
    pub(super) fn draws_no_caret(&self) -> bool {
        !self.bare.is_empty()
    }
}

/// What the status bar shows of the modes. It holds nothing of a draft.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Shown {
    /// The mode of the field that has the keyboard.
    mode: Option<Mode>,
    /// The keys that wait for others.
    pub(super) keys: String,
}

impl Shown {
    /// The mode's name for a reader and the eye.
    pub(super) fn mode_words(&self) -> Option<&'static str> {
        self.mode.map(|mode| match mode {
            Mode::Insert => "Insert",
            Mode::Normal => "Normal",
            Mode::Visual => "Visual",
            Mode::VisualLine => "Visual Line",
            Mode::Replace => "Replace",
        })
    }

    /// What the bar's key for `lead` does in the mode, if it has one there:
    /// `enter` and `escape` are the modes' own keys.
    pub(super) fn action_of(&self, lead: Lead, cx: &App) -> Option<Box<dyn Action>> {
        let press = |keys: &str| -> Option<Box<dyn Action>> {
            Some(Box::new(actions::Press {
                keys: keys.to_owned(),
            }))
        };
        match (lead, self.mode) {
            // They would drop the command that waits.
            (Lead::Send | Lead::Messages | Lead::Normal, Some(_)) if !self.keys.is_empty() => None,
            (Lead::Send, Some(Mode::Normal)) => press("enter"),
            // `k` leads there from the first line, and this key from any.
            (Lead::Messages, Some(Mode::Normal)) => Some(Box::new(composer::LeaveUp)),
            (
                Lead::Normal,
                Some(Mode::Insert | Mode::Visual | Mode::VisualLine | Mode::Replace),
            ) => press("escape"),
            (Lead::Messages, Some(_))
            | (Lead::Normal, _)
            | (Lead::Send, Some(Mode::Visual | Mode::VisualLine | Mode::Replace)) => None,
            _ => lead.action(cx),
        }
    }
}

/// A field whose keys are the modes'.
#[derive(Clone)]
struct Spot {
    panel: PanelId,
    /// The account whose registers it has.
    account: usize,
    field: Entity<TextareaState>,
    /// Whether it is a message's text, to be read and copied from alone.
    reads: bool,
}

/// What the modes did with a key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Took {
    /// They left it to the field.
    Nothing,
    Key,
    /// They took it, and what it led to takes the keys that follow.
    Elsewhere,
}

impl VimUi {
    /// Forgets a removed account's registers.
    pub(super) fn forget_account(&mut self, acct: AcctId) {
        self.registers.remove(&acct);
    }

    #[cfg(test)]
    pub(super) fn has_registers_of(&self, acct: AcctId) -> bool {
        self.registers.contains_key(&acct)
    }

    /// `field` was given another draft, or its draft was sent.
    pub(super) fn refilled(&self, field: EntityId) {
        self.fresh.borrow_mut().insert(field);
    }
}

/// The mode's name in the key context and the snapshot.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Insert => "insert",
        Mode::Normal => "normal",
        Mode::Visual => "visual",
        Mode::VisualLine => "visual_line",
        Mode::Replace => "replace",
    }
}

/// The key `stroke` is for the modes, or `None` for a chord, which is the
/// field's or a binding's. A character is taken as the layout types it.
fn key_of(stroke: &Keystroke) -> Option<Key> {
    let m = &stroke.modifiers;
    let named = match stroke.key.as_str() {
        "escape" => Key::Escape,
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "r" if m.control && !m.alt && !m.platform && !m.shift => return Some(Key::Redo),
        // `ctrl` with `alt` types characters where it is `AltGr`, and `alt`
        // does on macOS.
        _ if m.platform || m.function || m.control && !m.alt => return None,
        "tab" => Key::Other,
        "space" => Key::Char(' '),
        name => {
            let mut typed = stroke.key_char.as_deref().unwrap_or_default().chars();
            let mut name = name.chars();
            match (typed.next(), typed.next(), name.next(), name.next()) {
                (Some(c), None, ..) if !c.is_control() => Key::Char(c),
                // Nothing typed is known, as from a script.
                (None, _, Some(c), None) if !m.alt && !m.control => {
                    Key::Char(if m.shift { c.to_ascii_uppercase() } else { c })
                }
                (None, _, Some(_), None) if m.alt || m.control => return None,
                _ => Key::Other,
            }
        }
    };
    (named == Key::Other || !(m.platform || m.function || m.control || m.alt))
        .then_some(named)
        .or(match named {
            Key::Char(_) => Some(named),
            _ => None,
        })
}

/// The keys `text` names, as [`actions::Press`] writes them.
fn keys_in(text: &str) -> Option<Vec<Key>> {
    text.split_whitespace()
        .map(|name| {
            let mut chars = name.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                Some(Key::Char(c))
            } else {
                let stroke = Keystroke::parse_with_os(name, crate::keymap::host_os());
                // GPUI takes any word for the name of a key.
                key_of(&stroke.ok()?).filter(|key| *key != Key::Other || name.ends_with("tab"))
            }
        })
        .collect()
}

impl Workspace {
    /// Whether composers have Vim's modes.
    pub(super) fn has_modes(cx: &App) -> bool {
        crate::keymap::preset(cx) == KeymapPreset::Vim
    }

    /// Follows every composer's field: what was typed, and what a pointer or
    /// another part of kyubi did to it since the last frame. A caret that
    /// may not rest where it was put is moved, and text an input method
    /// wrote outside Insert is taken back. It runs in every frame.
    pub(super) fn follow_vim(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !Self::has_modes(cx) {
            self.end_modes(cx);
            return;
        }
        let spots = self.vim_spots();
        self.vim
            .texts
            .retain(|id, _| spots.iter().any(|s| s.field.entity_id() == *id));
        for spot in spots {
            self.follow_field(&spot, window, cx);
            // A command that is not complete goes with the keyboard.
            if !spot.field.read(cx).focus_handle(cx).is_focused(window)
                && let Some(modal) = self.vim.texts.get_mut(&spot.field.entity_id())
            {
                modal.forget_keys();
            }
        }
        // Those left wait for an input method to end what it composes.
        let texts = &self.vim.texts;
        self.vim.bare.retain(|id| texts.contains_key(id));
        self.vim
            .fresh
            .borrow_mut()
            .retain(|id| texts.contains_key(id));
    }

    /// The fields that have modes: each panel's composer and open text.
    fn vim_spots(&self) -> Vec<Spot> {
        let panels = self.layout.panels().into_iter();
        panels
            .flat_map(|panel| [self.vim_text(panel), self.vim_composer(panel)])
            .flatten()
            .collect()
    }

    /// Leaves every field as one without modes, when the setting was turned
    /// off: with its text, its selection and a caret of its own. The
    /// registers go too, since they hold what was written.
    fn end_modes(&mut self, cx: &mut Context<'_, Self>) {
        self.vim.count = None;
        self.vim.fresh.borrow_mut().clear();
        self.vim.registers.clear();
        self.vim.texts.clear();
        if self.vim.bare.is_empty() {
            return;
        }
        for spot in self.vim_spots() {
            // Without a mode of its own a field draws its caret.
            self.bare_caret(&spot.field, cx);
        }
        self.vim.bare.clear();
    }

    /// The message's text open in `panel`.
    fn vim_text(&self, panel: PanelId) -> Option<Spot> {
        Some(Spot {
            panel,
            account: self.panel_account(panel)?,
            field: self.text_dialogs.field(panel.raw())?.clone(),
            reads: true,
        })
    }

    /// The composer of `panel`.
    fn vim_composer(&self, panel: PanelId) -> Option<Spot> {
        let at = self.messages_at(panel)?;
        Some(Spot {
            panel,
            account: at.account,
            field: self.composer_at(at)?,
            reads: false,
        })
    }

    /// As [`Self::follow_vim`], for one field.
    fn follow_field(&mut self, spot: &Spot, window: &mut Window, cx: &mut Context<'_, Self>) {
        let field = &spot.field;
        let id = field.entity_id();
        let state = field.read(cx);
        let selected = (state.selected_range(), state.is_selection_reversed());
        let modal = self.vim.texts.entry(id).or_insert_with(|| {
            if spot.reads {
                return Modal::reading(state.content());
            }
            let mut modal = Modal::default();
            modal.refill(state.content(), &selected);
            modal
        });
        if state.is_composing() {
            modal.composes();
            return;
        }
        if self.vim.fresh.borrow_mut().remove(&id) {
            modal.refill(state.content(), &selected);
        } else {
            modal.follow(state.content(), &selected);
        }
        if modal.selected() != selected || modal.text().content() != &state.content() {
            self.show_vim(field, window, cx);
        }
        self.bare_caret(field, cx);
    }

    /// Has `field` draw its thin caret in Insert alone: in the other modes
    /// [`Self::vim_caret`] stands for it, and in Visual Line it would be at
    /// the end of the lines.
    fn bare_caret(&mut self, field: &Entity<TextareaState>, cx: &mut Context<'_, Self>) {
        let id = field.entity_id();
        let bare = !self.vim_types(field);
        if bare == self.vim.bare.contains(&id) {
            return;
        }
        let mut style = InputEditorStyle::default();
        if bare {
            self.vim.bare.insert(id);
            // Wholly transparent would mean that no colour was chosen.
            style.caret = gpui::black().opacity(0.001);
        } else {
            self.vim.bare.remove(&id);
        }
        field.update(cx, |state, _| state.set_editor_style(style));
    }

    /// Has `field` show what its modes made of it: the least of the text is
    /// replaced, and the mentions stay tokens.
    fn show_vim(
        &self,
        field: &Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(modal) = self.vim.texts.get(&field.entity_id()) else {
            return;
        };
        let content = modal.text().content().clone();
        let (range, back) = modal.selected();
        field.update(cx, |state, cx| {
            let old = state.value();
            if old != *content.text() {
                let (from, to, with) = parted(&old, content.text());
                state.set_selected_range(from..to, cx);
                state.replace(with.to_owned(), window, cx);
            }
            if state.content() != content {
                // A caret of the field in a token would refuse the tokens.
                state.set_selected_range(range.end..range.end, cx);
                let _text_differs = state.set_tokens(content, cx);
            }
            state.set_selected_range_with_direction(range, back, cx);
        });
        cx.notify();
    }

    /// The field of `panel` that has the keyboard, if its keys are the
    /// modes'.
    fn vim_spot(&self, panel: PanelId, window: &Window, cx: &App) -> Option<Spot> {
        if !Self::has_modes(cx) {
            return None;
        }
        [self.vim_text(panel), self.vim_composer(panel)]
            .into_iter()
            .flatten()
            .find(|spot| spot.field.read(cx).focus_handle(cx).is_focused(window))
    }

    /// A key that no binding took, in `panel`. Whether it is spent, so that
    /// it types nothing.
    pub(super) fn vim_key_down(
        &mut self,
        panel: PanelId,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(spot) = self.vim_spot(panel, window, cx) else {
            return false;
        };
        // An input method has its own keys while it composes.
        if spot.field.read(cx).is_composing() || event.keystroke.is_modifier_key() {
            return false;
        }
        if self.vim_astray(&spot, Some(&event.keystroke)) {
            return true;
        }
        key_of(&event.keystroke)
            .is_some_and(|key| self.vim_key(&spot, key, window, cx) != Took::Nothing)
    }

    /// Whether the key just pressed at `spot` is to be dropped, as Vim drops
    /// one that means nothing behind the keys before it: it ended a sequence
    /// of the keymap, such as `ctrl-w`, that it does not complete. In Insert
    /// it is typed.
    fn vim_astray(&self, spot: &Spot, key: Option<&Keystroke>) -> bool {
        let types = self
            .vim
            .texts
            .get(&spot.field.entity_id())
            .is_none_or(|modal| modal.mode() == Mode::Insert);
        !types && self.held_keys.borrow().went_astray(key)
    }

    /// `vim::Press` in `panel`. A single key that the modes leave to the
    /// field goes on to the binding it covers. Of several, those after one
    /// that led elsewhere are dropped, as the keys themselves would have
    /// gone there.
    pub(super) fn vim_press(
        &mut self,
        panel: PanelId,
        press: &actions::Press,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !Self::has_modes(cx) {
            return self.refuse("Refused: the keymap preset is not Vim", cx);
        }
        let Some(spot) = self.vim_spot(panel, window, cx) else {
            return self.refuse("Refused: no message field has the keyboard", cx);
        };
        let Some(keys) = keys_in(&press.keys).filter(|keys| !keys.is_empty()) else {
            return self.refuse("Refused: vim::Press does not know these keys", cx);
        };
        let one = keys.len() == 1;
        if self.vim_astray(&spot, None) {
            return;
        }
        for key in keys {
            match self.vim_key(&spot, key, window, cx) {
                Took::Nothing if one => cx.propagate(),
                Took::Nothing | Took::Key => {}
                Took::Elsewhere => return,
            }
            let still = self.vim_spot(panel, window, cx);
            if still.is_none_or(|s| s.field != spot.field) {
                return;
            }
        }
    }

    /// Gives `key` to the modes at `spot`.
    fn vim_key(
        &mut self,
        spot: &Spot,
        key: Key,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Took {
        self.follow_field(spot, window, cx);
        let Some(modal) = self.vim.texts.get_mut(&spot.field.entity_id()) else {
            return Took::Nothing;
        };
        let then = match modal.press(key) {
            Press::NotMine => return Took::Nothing,
            Press::Wait(_) | Press::Cancel => Then::Nothing,
            Press::Do(command) => self.vim_do(spot, command, window, cx),
        };
        self.data_revision += 1;
        cx.notify();
        // These open in an action of their own, after this one.
        if matches!(then, Then::Palette | Then::Search) {
            Took::Elsewhere
        } else {
            Took::Key
        }
    }

    /// Carries `command` out at `spot`, and says what it led to.
    fn vim_do(
        &mut self,
        spot: &Spot,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Then {
        let (panel, field) = (spot.panel, &spot.field);
        let Some(acct) = self.accounts.get(spot.account).map(|model| model.acct) else {
            return Then::Nothing;
        };
        let id = field.entity_id();
        let Some(modal) = self.vim.texts.get(&id) else {
            return Then::Nothing;
        };
        let read_only = !field.read(cx).is_editable();
        let put = match modal.reads(command).filter(|_| !read_only) {
            None => Register::default(),
            Some(puts) => {
                let held = paste_check::held(cx);
                let registers = self.vim.registers.entry(acct).or_default();
                match registers.source(puts.register, held.as_deref()) {
                    Source::Clipboard => {
                        // Text of another account is asked about first, and a
                        // yes carries the command out again (D351).
                        let held = held.unwrap_or_default();
                        if self.asks_paste(panel, &held, Some(command), window, cx) {
                            return Then::Nothing;
                        }
                        Register::copied(&held)
                    }
                    source => registers.read(source),
                }
            }
        };
        let Some(modal) = self.vim.texts.get_mut(&id) else {
            return Then::Nothing;
        };
        let done = modal.carry(command, &put, read_only);
        for (stores, register) in done.kept {
            self.vim_keep(spot.account, acct, stores, register, cx);
        }
        self.show_vim(field, window, cx);
        if done.changed {
            self.keep_used(panel.raw(), cx);
        }
        match done.then {
            // A message's text ends in no messages above it, and `escape`
            // closes it.
            Then::Leave if spot.reads => self.close_message_text(window, cx),
            Then::Above { .. } | Then::Send if spot.reads => {}
            Then::Send => self.enter_from(panel, true, window, cx),
            // The messages stand above the text, and `k` leads to them.
            Then::Leave => {
                let _cancelled = self.cancel_from(panel, window, cx);
            }
            // A key held down stops at the edge.
            Then::Above { .. } if self.held_keys.borrow().repeats() => {}
            Then::Above { rows } => {
                self.sync_focus(window, cx);
                self.select_from_composer(panel, RowMove::FromComposer, cx);
                for _ in 1..rows {
                    self.select_from_composer(panel, Move::Prev.into(), cx);
                }
            }
            Then::Palette => {
                window.dispatch_action(Box::new(crate::actions::palette::Open), cx);
            }
            Then::Search => {
                window.dispatch_action(Box::new(super::search_actions::InRoom), cx);
            }
            // The modes did these themselves.
            Then::Nothing | Then::Undo | Then::Redo | Then::Repeat => {}
        }
        done.then
    }

    /// Carries `command` out in panel `panel`, which put nothing until the
    /// user said yes to it.
    pub(super) fn vim_put(
        &mut self,
        panel: u64,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let spot = self
            .panel_numbered(panel)
            .and_then(|p| self.vim_composer(p));
        if let Some(spot) = spot {
            let _then = self.vim_do(&spot, command, window, cx);
        }
    }

    /// `j` or `down` among the messages of `panel`, in Vim's keys: whether it
    /// led on into the composer, whose text stands below the newest message
    /// as a document's last lines do (D566). It goes to the text's first
    /// line in Normal, and what is left of a count goes on there. A key held
    /// down stops at the edge.
    pub(super) fn vim_steps_down(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !Self::has_modes(cx) {
            return false;
        }
        let Some(spot) = self.vim_composer(panel) else {
            return false;
        };
        if spot.field.read(cx).focus_handle(cx).is_focused(window) {
            if self.vim.counting {
                let _took = self.vim_key(&spot, Key::Char('j'), window, cx);
            }
            return self.vim.counting;
        }
        if self.reads_only(panel) || !self.at_the_newest(panel, cx) {
            return false;
        }
        if self.held_keys.borrow().repeats() {
            return true;
        }
        self.focus_composer_as_left(window, cx);
        self.follow_field(&spot, window, cx);
        if let Some(modal) = self.vim.texts.get_mut(&spot.field.entity_id()) {
            modal.enter_above();
            self.show_vim(&spot.field, window, cx);
        }
        self.data_revision += 1;
        true
    }

    /// Whether nothing among the messages of `panel` stands below the
    /// selected one: it is the newest, or none can be selected.
    pub(super) fn at_the_newest(&self, panel: PanelId, cx: &App) -> bool {
        let (rows, selected) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => {
                if self.lists.waits(panel.raw()) {
                    return false;
                }
                let rows = self.list_rows(account, room, cx);
                (rows, self.selected_key(panel.raw()))
            }
            PanelKind::Thread(account, room, thread) => {
                let rows = self.thread_list_rows(account, room, thread, cx);
                (
                    rows,
                    self.threads.selected_row(panel.raw()).map(|row| row.0),
                )
            }
            _ => return false,
        };
        let newest = RowMove::from(Move::Newest).to(&rows, None, None);
        newest.is_none() || selection_place(&rows, selected).is_some_and(|at| at.newest)
    }

    /// Keeps `register` where `stores` says. A copy the clipboard refuses is
    /// said, and is in the registers all the same.
    fn vim_keep(
        &mut self,
        account: usize,
        acct: AcctId,
        stores: kyubi_core::vim::Stores,
        register: Register,
        cx: &mut Context<'_, Self>,
    ) {
        if stores.clipboard {
            let text = register.for_clipboard();
            let from = self.origin(account);
            let copied = clipboard::copy(&text, from.as_ref(), cx);
            if copied.is_err() {
                self.refuse(clipboard::message("Text", copied), cx);
            }
        }
        let registers = self.vim.registers.entry(acct).or_default();
        // A key held down does not read what another program holds each time
        // it repeats.
        if stores.clipboard || !self.held_keys.borrow().repeats() {
            registers.sees(stores, paste_check::held(cx).as_deref());
        }
        registers.keep(stores, register);
    }

    /// Something that leads to writing gave the keys to `panel`'s composer:
    /// it goes to Insert.
    pub(super) fn vim_writes(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(spot) = self.vim_composer(panel).filter(|_| Self::has_modes(cx)) else {
            return;
        };
        self.follow_field(&spot, window, cx);
        if let Some(modal) = self.vim.texts.get_mut(&spot.field.entity_id()) {
            modal.write();
            self.show_vim(&spot.field, window, cx);
        }
    }

    /// `panel`'s composer got the keys where they were commands before: it
    /// goes to Normal, so that they still are.
    pub(super) fn vim_rests(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(spot) = self.vim_composer(panel).filter(|_| Self::has_modes(cx)) else {
            return;
        };
        self.follow_field(&spot, window, cx);
        if let Some(modal) = self.vim.texts.get_mut(&spot.field.entity_id()) {
            modal.rest();
            self.show_vim(&spot.field, window, cx);
        }
    }

    /// Whether the keys are commands in `composer`.
    pub(super) fn vim_commands(&self, composer: &Entity<TextareaState>) -> bool {
        self.vim
            .texts
            .get(&composer.entity_id())
            .is_some_and(|modal| !modal.types())
    }

    /// Whether completion may offer something in `composer`: not where keys
    /// are commands.
    pub(super) fn vim_types(&self, composer: &Entity<TextareaState>) -> bool {
        self.vim
            .texts
            .get(&composer.entity_id())
            .is_none_or(|modal| modal.mode() == Mode::Insert)
    }

    /// Adds what the modes of field `composer` say to its key context: `modal`
    /// and `vim_mode`, which is `waiting` while a key names a character.
    /// [`Self::follow_vim`] came first in the frame, so a field without a
    /// mode is one of a keymap without modes.
    pub(super) fn vim_context(&self, composer: &Entity<TextareaState>, context: &mut KeyContext) {
        let Some(modal) = self.vim.texts.get(&composer.entity_id()) else {
            return;
        };
        let mode = if modal.waits_for_a_character() {
            "waiting"
        } else {
            mode_name(modal.mode())
        };
        context.set("modal", "vim");
        context.set("vim_mode", mode);
    }

    /// The mode of `panel`'s open message text or composer and the keys that
    /// wait there, for the snapshot; `None` without modes.
    pub(super) fn vim_state(&self, panel: PanelId, cx: &App) -> Option<(&'static str, String)> {
        if !Self::has_modes(cx) {
            return None;
        }
        let spot = self.vim_text(panel).or_else(|| self.vim_composer(panel))?;
        let modal = self.vim.texts.get(&spot.field.entity_id())?;
        Some((mode_name(modal.mode()), modal.pending_keys()))
    }

    /// What the status bar shows of the modes: that of the focused panel's
    /// field, while it has the keyboard, with the keys that wait; or the
    /// count that waits for a key outside text.
    pub(super) fn vim_shown(&self, window: &Window, cx: &App) -> Shown {
        let modal = self
            .vim_spot(self.layout.focused_panel(), window, cx)
            .and_then(|spot| self.vim.texts.get(&spot.field.entity_id()));
        match modal {
            Some(modal) => Shown {
                mode: Some(modal.mode()),
                keys: modal.pending_keys(),
            },
            None => Shown {
                mode: None,
                keys: self.vim.count.map_or_else(String::new, |n| n.to_string()),
            },
        }
    }

    /// The mode of the field that has the keyboard, which a screen reader
    /// says as it changes: the caret's shape says it to the eye.
    pub(super) fn vim_spoken(&self) -> Option<LiveRegion> {
        let mode = self.frame_keys.vim().mode_words()?;
        let text = format!("{mode} mode").into();
        Some(LiveRegion::new("kyubi.vim.mode", "Vim mode", text).assertive(true))
    }

    /// The caret of `composer`'s mode, drawn over the field: a block in
    /// Normal and Visual, a line under the character in Replace and while a
    /// command waits for its next key. Insert has the field's own.
    pub(super) fn vim_caret(
        &self,
        composer: &Entity<TextareaState>,
    ) -> Option<impl IntoElement + use<>> {
        /// How strong the block is over the character it stands on.
        const BLOCK: f32 = 0.45;
        let modal = self.vim.texts.get(&composer.entity_id())?;
        let under = modal.mode() == Mode::Replace || modal.waits();
        if modal.mode() == Mode::Insert && !under {
            return None;
        }
        let on = modal.caret_bytes();
        let block = self.tokens.faint(self.tokens.accent, BLOCK);
        let line = self.tokens.accent;
        let field = composer.clone();
        let caret = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let state = field.read(cx);
                if !state.focus_handle(cx).is_focused(window) {
                    return;
                }
                let Some(at) = state.range_to_bounds(&(on.start..on.start)) else {
                    return;
                };
                let height = at.size.height;
                // A break, and a character the line wraps behind, have no
                // width of their own here.
                let wide = state
                    .range_to_bounds(&on)
                    .filter(|both| both.size.height <= height * 1.5 && both.size.width > px(0.))
                    .map_or(height * 0.45, |both| both.size.width);
                let mut drawn = gpui::Bounds::new(at.origin, size(wide, height));
                if under {
                    let thick = height * 0.12;
                    drawn.origin += point(px(0.), height - thick);
                    drawn.size.height = thick;
                }
                let colour = if under { line } else { block };
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    window.paint_quad(fill(drawn, colour));
                });
            },
        );
        Some(caret.absolute().inset_0().size_full())
    }
}

/// Where `new` parts from `old`: the bytes of `old` from the first that
/// differ up to those that are the same again, and what stands there in
/// `new`, at whole characters.
fn parted<'a>(old: &str, new: &'a str) -> (usize, usize, &'a str) {
    let same = |(a, b): &(char, char)| a == b;
    let front: usize = old
        .chars()
        .zip(new.chars())
        .take_while(same)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (old_rest, new_rest) = (
        old.get(front..).unwrap_or_default(),
        new.get(front..).unwrap_or_default(),
    );
    let back: usize = old_rest
        .chars()
        .rev()
        .zip(new_rest.chars().rev())
        .take_while(same)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let with = new_rest.get(..new_rest.len() - back).unwrap_or_default();
    (front, old.len() - back, with)
}

#[cfg(test)]
mod tests;
