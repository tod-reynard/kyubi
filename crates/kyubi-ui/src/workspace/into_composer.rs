// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What leads into the composer in the `standard` preset, and out of it
//! ([ui-and-keyboard.md, The standard preset](../../../../docs/ui-and-keyboard.md#the-standard-preset),
//! D568).
//!
//! No printable key does anything by itself there, so one that is typed
//! outside a text field is the beginning of a message: it goes into the
//! composer of the room or thread in view. Whose that is, the core answers
//! ([`typed_into`], SL-14, SL-15). The window hears the text as a field
//! does, through an input handler ([`TypesThrough`]) and not through key
//! events, so dead keys, `AltGr` and input methods type there what they type
//! in the composer.
//!
//! The arrow keys treat the composer as the last lines of the messages, as
//! Vim's `k` and `j` do: `up` in its first line leads to the newest message,
//! and `down` from there back.

use std::ops::Range;

use gpui::{
    App, Bounds, Context, Entity, EntityInputHandler, Focusable as _, InputHandler, IntoElement,
    Pixels, Point, Styled as _, UTF16Selection, WeakEntity, Window, canvas,
};
use gpui_base::input::{self, TextareaState};
use kyubi_core::composer::{TypedInto, TypedOutside, Writes, typed_into};
use kyubi_core::layout::{PanelId, Region};
use kyubi_settings::groups::KeymapPreset;

use super::paste_check::held;
use super::{PanelKind, Step, Workspace};

impl Workspace {
    /// Whether the preset takes the composer for the last lines of the
    /// messages' document in a plain field, and what is typed for a message.
    pub(super) fn composer_ends_messages(cx: &App) -> bool {
        crate::keymap::preset(cx) == KeymapPreset::Standard
    }

    /// An element without size that hears what is typed while no field has
    /// the keys. It must be painted before every field: GPUI asks the
    /// handler registered last, which is the field's own where one has the
    /// focus.
    pub(super) fn types_through(cx: &Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        if !Self::composer_ends_messages(cx) {
            return None;
        }
        let workspace = cx.weak_entity();
        let hears = canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                if let Some(focus) = window.focused(cx) {
                    window.handle_input(&focus, TypesThrough::new(workspace), cx);
                }
            },
        );
        Some(hears.absolute().size_0())
    }

    /// Whether `panel` has a composer to write in.
    fn writes_in(&self, panel: PanelId) -> Writes {
        if self.messages_at(panel).is_none() {
            return Writes::Nothing;
        }
        if self.reads_only(panel) {
            return Writes::Closed;
        }
        match self.panel_kind(panel) {
            // The page of an invitation.
            PanelKind::Timeline(account, room) if self.not_joined_yet(account, room) => {
                Writes::Nothing
            }
            _ => Writes::Open,
        }
    }

    /// Whether something in `panel` waits for an answer.
    fn answer_waits(&self, panel: PanelId) -> bool {
        self.question_waits(panel.raw())
            || self.paste_asking(panel)
            || self.member_chat_asking(panel.raw())
            || self.person_chat_asking(panel.raw())
    }

    /// Whose composer a text gets that comes while no field has the keys, and
    /// the panel it is in.
    fn goes_into(&self, types_through: bool, blank: bool) -> (TypedInto, Option<PanelId>) {
        let focused = self.layout.focused_panel();
        let docked = self
            .layout
            .group_of(focused)
            .and_then(|group| self.layout.region_of(group))
            .is_some_and(|region| region != Region::Centre);
        let beside = self.panel_beside(focused);
        let into = typed_into(TypedOutside {
            types_through,
            taken: !self.has_the_window() || self.holds_the_keys() || self.answer_waits(focused),
            blank,
            focused: self.writes_in(focused),
            docked,
            beside: beside.map_or(Writes::Nothing, |panel| self.writes_in(panel)),
            beside_taken: beside.is_some_and(|panel| self.answer_waits(panel)),
        });
        let panel = match into {
            TypedInto::Focused => Some(focused),
            TypedInto::Refused if self.writes_in(focused) == Writes::Closed => Some(focused),
            TypedInto::Beside | TypedInto::Refused => beside,
            TypedInto::Nowhere => None,
        };
        (into, panel)
    }

    /// Gives the keys to the composer that gets what is typed or pasted
    /// outside every field, and answers it. A room that is only read says so.
    fn focus_for_text(
        &mut self,
        types_through: bool,
        blank: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Entity<TextareaState>> {
        let (into, panel) = self.goes_into(types_through, blank);
        let panel = panel?;
        if into == TypedInto::Refused {
            self.refuse_read_only(panel, cx);
            return None;
        }
        if panel != self.layout.focused_panel() {
            self.activate_panel(panel.raw(), window, cx);
        }
        self.focus_composer(window, cx);
        self.composer_at(self.messages_at(panel)?)
            .filter(|field| field.read(cx).focus_handle(cx).is_focused(window))
    }

    /// `composer::Paste`: pastes into the composer of the room or thread in
    /// view. The field's own paste does it, with the question a paste as
    /// another account asks (D351). It is asked for by name, so it does so in
    /// every preset. `plain` leaves the formatting out.
    pub(super) fn paste_into_composer(
        &mut self,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.goes_into(true, false).0 == TypedInto::Nowhere {
            return self.refuse("Refused: no message field is in view", cx);
        }
        if self.focus_for_text(true, false, window, cx).is_some() {
            self.field_paste(plain, window, cx);
        }
    }

    /// `composer::PastePlain`: the same with the clipboard's plain text, or
    /// into the field that has the keys (D1331).
    pub(super) fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if held(cx).is_none_or(|text| text.is_empty()) {
            self.refuse("Refused: the clipboard holds no text", cx);
        } else if window.context_stack().iter().any(|c| c.contains("Input")) {
            self.field_paste(true, window, cx);
        } else {
            self.paste_into_composer(true, window, cx);
        }
    }

    /// Has the field with the keys paste, `plain` or as its panel does.
    pub(super) fn field_paste(
        &mut self,
        plain: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.dispatch_action(Box::new(input::Paste), cx);
        if plain {
            self.plain_paste = true;
            // Runs once the field has handled the action.
            cx.defer_in(window, |this, _, _| this.plain_paste = false);
        }
    }

    /// `composer::Up`: from the composer's first line to the newest message.
    /// In any other line, and with text selected, the key is the field's. A
    /// key held down stops at the edge.
    pub(super) fn up_from_composer(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let first = self
            .messages_at(panel)
            .and_then(|at| self.composer_at(at))
            .is_some_and(|field| {
                let field = field.read(cx);
                field.focus_handle(cx).is_focused(window) && in_the_first_line(field)
            });
        if !first {
            cx.propagate();
        } else if !self.held_keys.borrow().repeats() {
            self.leave_composer(panel, Step::Prev, window, cx);
        }
    }

    /// A step down among the messages of `panel`: whether it led on into the
    /// composer below the newest one. The caret stands where it was left; in
    /// Vim's modes [`Self::vim_steps_down`] says where.
    pub(super) fn steps_down(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !Self::composer_ends_messages(cx) {
            return self.vim_steps_down(panel, window, cx);
        }
        if self.writes_in(panel) != Writes::Open || !self.at_the_newest(panel, cx) {
            return false;
        }
        if !self.held_keys.borrow().repeats() {
            self.focus_composer(window, cx);
        }
        true
    }
}

/// Whether the caret of `field` stands in the first line as it is drawn, a
/// long line's wraps being lines of their own.
fn in_the_first_line(field: &TextareaState) -> bool {
    let selected = field.selected_range();
    if !selected.is_empty() {
        return false;
    }
    let top = |at: usize| field.range_to_bounds(&(at..at)).map(|b| b.origin.y);
    match (top(0), top(selected.start)) {
        (Some(first), Some(caret)) => first == caret,
        // Nothing of it was drawn, or its first line is scrolled away.
        _ => selected.start == 0,
    }
}

/// The input handler of the window while no field has the keys.
pub(super) struct TypesThrough {
    workspace: WeakEntity<Workspace>,
    /// The composer the text went into. Until the next frame the platform
    /// still asks this handler, which then answers for the composer: an
    /// input method that has begun to compose goes on there.
    went: Option<Entity<TextareaState>>,
}

impl TypesThrough {
    pub(super) const fn new(workspace: WeakEntity<Workspace>) -> Self {
        Self {
            workspace,
            went: None,
        }
    }

    /// The composer that gets `text`.
    fn field(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<TextareaState>> {
        if self.went.is_none() {
            let blank = text.chars().all(|c| c.is_whitespace() || c.is_control());
            self.went = self
                .workspace
                .update(cx, |ws, cx| {
                    ws.focus_for_text(Workspace::composer_ends_messages(cx), blank, window, cx)
                })
                .ok()
                .flatten();
        }
        self.went.clone()
    }

    /// Asks the composer the text went into.
    fn ask<R>(
        &self,
        cx: &mut App,
        ask: impl FnOnce(&mut TextareaState, &mut Context<'_, TextareaState>) -> Option<R>,
    ) -> Option<R> {
        self.went.as_ref()?.update(cx, ask)
    }
}

impl InputHandler for TypesThrough {
    fn accepts_text_input(&mut self, _: &mut Window, cx: &mut App) -> bool {
        self.went.is_some()
            || self
                .workspace
                .read_with(cx, |ws, cx| {
                    ws.goes_into(Workspace::composer_ends_messages(cx), false)
                        .1
                        .is_some()
                })
                .unwrap_or(false)
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(field) = self.field(text, window, cx) {
            field.update(cx, |field, cx| {
                EntityInputHandler::replace_text_in_range(field, range, text, window, cx);
            });
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(field) = self.field(text, window, cx) {
            field.update(cx, |field, cx| {
                field.replace_and_mark_text_in_range(range, text, selected, window, cx);
            });
        }
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.ask(cx, |field, cx| {
            field.selected_text_range(ignore_disabled_input, window, cx)
        })
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.ask(cx, |field, cx| field.marked_text_range(window, cx))
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.ask(cx, |field, cx| {
            field.text_for_range(range, adjusted, window, cx)
        })
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.ask(cx, |field, cx| {
            field.unmark_text(window, cx);
            Some(())
        });
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        // Where the caret was drawn last, beside which an input method shows
        // its list.
        self.ask(cx, |field, _| Some(field.cursor_layout()?.0))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }
}
