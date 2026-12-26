// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The list of layouts (D480;
//! [ui-and-keyboard.md, Layout presets and saved layouts](../../../../docs/ui-and-keyboard.md#layout-presets-and-saved-layouts)):
//! the previous layout, the profile's own and those that come with kyubi,
//! filtered as typed, to open, rename, save over or delete one, or to save the
//! workspace as a new one. It has the profile switcher's form and shares the
//! palette's keys, and the core's `kyubi_core::keys::rank` orders what fits
//! the query (KT-23 to KT-27).
//!
//! A row's accessibility ID has the layout's number and never its name.

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, FontWeight, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};

use super::Workspace;
use super::key_tip::key_cap;
use crate::a11y::Pressable as _;
use crate::actions::{self, layouts};
use crate::assets::{Icon, icon};
use crate::live_region;
use crate::palette::fold;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, RADIUS_SMALL, Tokens, row_height, scaled,
    shape::Depth as _, spaced,
};

/// The height of a row.
fn entry_height() -> f32 {
    row_height(44., 34.)
}

/// What the row after the layouts says.
const SAVE: &str = "Save this layout";

/// One of the profile's layouts, as the list means it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    pub(super) name: String,
    /// Its number, for a name that several have.
    pub(super) place: usize,
}

/// What the list is asking for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Asking {
    /// Which layout.
    Which,
    /// What to call the workspace as a new layout.
    Save,
    /// Whether to put the workspace in the place of this layout, with its
    /// rooms or without.
    Replace {
        /// The layout.
        kept: Kept,
        /// Whether to keep the rooms.
        rooms: bool,
    },
    /// What to call this layout.
    Rename(Kept),
    /// Whether to delete this one.
    Delete(Kept),
}

impl Asking {
    /// Whether it is a question answered by a button, with nothing to type.
    const fn questions(&self) -> bool {
        matches!(self, Self::Replace { .. } | Self::Delete(_))
    }

    const fn title(&self) -> &'static str {
        match self {
            Self::Which => "Layouts",
            Self::Save => "Save this layout",
            Self::Replace { .. } => "Replace a layout",
            Self::Rename(_) => "Rename layout",
            Self::Delete(_) => "Delete a layout",
        }
    }
}

/// What a row of the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    /// The workspace the last layout opened replaced.
    Previous,
    /// The profile's layout of this number.
    Saved(usize),
    /// The preset of this number.
    Preset(usize),
}

impl RowKind {
    /// The end of its accessibility ID.
    fn id(self) -> String {
        match self {
            Self::Previous => "previous".to_owned(),
            Self::Saved(at) => format!("saved.{at}"),
            Self::Preset(at) => format!("preset.{at}"),
        }
    }
}

/// One layout as the list shows it.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct LayoutRow {
    pub(super) kind: RowKind,
    /// The name `workspace::OpenLayout` takes.
    pub(super) name: String,
    /// What it is called.
    pub(super) title: String,
    /// What the row says beside that.
    pub(super) says: String,
    /// Whether it was saved with its rooms, which saving over it keeps to.
    pub(super) rooms: bool,
}

impl LayoutRow {
    /// The row as a screen reader says it.
    fn spoken(&self) -> String {
        format!("{}. {}", self.title, self.says)
    }

    /// The profile's layout it is, if it is one.
    fn kept(&self) -> Option<Kept> {
        let RowKind::Saved(place) = self.kind else {
            return None;
        };
        Some(Kept {
            name: self.name.clone(),
            place,
        })
    }
}

/// The open list.
pub(super) struct LayoutList {
    workspace: WeakEntity<Workspace>,
    asking: Asking,
    /// Whether a form or question was opened from the list, which it goes
    /// back to.
    from_list: bool,
    /// Whether a name just typed led to the question, which then goes back
    /// to it.
    from_form: bool,
    /// Whether the layout saved keeps its rooms.
    rooms: bool,
    input: Entity<InputState>,
    /// The focus while a question is asked.
    question: FocusHandle,
    rows: Vec<LayoutRow>,
    /// Places in `rows`, in the core's order for the query.
    order: Vec<usize>,
    /// The place in `order` of the row `enter` chooses; one past its end is
    /// "Save this layout".
    selected: usize,
    /// Why the last choice was refused.
    refused: Option<SharedString>,
    tokens: Tokens,
    _subscription: Subscription,
}

impl LayoutList {
    pub(super) fn new(
        workspace: WeakEntity<Workspace>,
        asking: Asking,
        rows: Vec<LayoutRow>,
        tokens: Tokens,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refused = None;
                this.refilter(cx);
            }
        });
        let mut this = Self {
            workspace,
            asking: Asking::Which,
            from_list: false,
            from_form: false,
            rooms: true,
            input,
            question: cx.focus_handle(),
            rows,
            order: Vec::new(),
            selected: 0,
            refused: None,
            tokens,
            _subscription: subscription,
        };
        this.ask(asking, window, cx);
        this
    }

    /// What it is asking for.
    #[cfg(test)]
    pub(super) const fn asking(&self) -> &Asking {
        &self.asking
    }

    /// The titles of the rows, in the order shown.
    #[cfg(test)]
    pub(super) fn shown(&self) -> Vec<String> {
        let rows = self.order.iter().filter_map(|i| self.rows.get(*i));
        rows.map(|row| row.title.clone()).collect()
    }

    /// Why the last choice was refused.
    #[cfg(test)]
    pub(super) fn refusal(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Whether the layout saved keeps its rooms.
    #[cfg(test)]
    pub(super) const fn keeps_rooms(&self) -> bool {
        self.rooms
    }

    /// Asks for something else.
    pub(super) fn ask(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (label, hint) = match &asking {
            Asking::Which => ("Filter layouts", "Find a layout"),
            _ => ("Layout's name", "Name"),
        };
        let typed = match &asking {
            Asking::Rename(kept) => kept.name.clone(),
            _ => String::new(),
        };
        // The name typed stays for a question it led to, which `escape` goes
        // back from.
        if !asking.questions() {
            self.input.update(cx, |state, cx| {
                state.set_placeholder(hint, window, cx);
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput))
                        .with_label(Some(label.into()))
                        .with_placeholder(Some(hint.into()))
                        .with_accessibility_id(Some("kyubi.layouts.query".into())),
                );
                state.set_value(typed, window, cx);
            });
        }
        self.asking = asking;
        self.refused = None;
        self.refilter(cx);
    }

    /// Asks for `asking` from what is shown now, which `escape` goes back
    /// to when it is the list, and moves the focus to where it is answered.
    fn ask_from_here(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.from_list |= self.asking == Asking::Which;
        self.from_form = self.asking == Asking::Save && asking.questions();
        self.ask(asking, window, cx);
        self.focus(window, cx);
    }

    /// Puts the focus in the field, or on the question.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = if self.asking.questions() {
            self.question.clone()
        } else {
            self.input.read(cx).focus_handle(cx)
        };
        window.focus(&handle, cx);
    }

    /// Says why the last choice was refused.
    pub(super) fn refuse(&mut self, why: SharedString, cx: &mut Context<'_, Self>) {
        self.refused = Some(why);
        cx.notify();
    }

    fn refilter(&mut self, cx: &mut Context<'_, Self>) {
        let query = if self.asking == Asking::Which {
            fold(&self.input.read(cx).value())
        } else {
            Vec::new()
        };
        let folded: Vec<Vec<u32>> = self.rows.iter().map(|row| fold(&row.title)).collect();
        self.order = crate::matching::best(&query, &folded);
        self.selected = 0;
        cx.notify();
    }

    /// Takes the layouts as they are now, keeping the row chosen.
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let rows = workspace.read(cx).layout_rows();
        self.tokens = workspace.read(cx).tokens();
        if rows == self.rows {
            return;
        }
        let chosen = self.selected_row().map(|row| row.name.clone());
        self.rows = rows;
        self.refilter(cx);
        let kept = (0..self.order.len())
            .find(|at| self.row_at(*at).map(|row| &row.name) == chosen.as_ref());
        self.selected = kept.unwrap_or(0);
    }

    fn row_at(&self, at: usize) -> Option<&LayoutRow> {
        self.order.get(at).and_then(|i| self.rows.get(*i))
    }

    fn selected_row(&self) -> Option<&LayoutRow> {
        (self.asking == Asking::Which)
            .then(|| self.row_at(self.selected))
            .flatten()
    }

    /// The selected row's layout, when it is one of the profile's own, and
    /// whether it has its rooms.
    fn selected_saved(&self) -> Option<(Kept, bool)> {
        let row = self.selected_row()?;
        Some((row.kept()?, row.rooms))
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        if self.asking != Asking::Which {
            return;
        }
        // "Save this layout" stands after the layouts.
        let n = self.order.len() + 1;
        self.selected = (self.selected + if forward { 1 } else { n - 1 }) % n;
        cx.notify();
    }

    /// `enter`: carries out what is asked, through the action for it.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let typed = self.input.read(cx).value().to_string();
        let action: Box<dyn gpui::Action> = match &self.asking {
            Asking::Which => {
                let Some(row) = self.selected_row() else {
                    return self.ask_from_here(Asking::Save, window, cx);
                };
                Box::new(actions::OpenLayout {
                    name: Some(row.name.clone()),
                    place: row.kept().map(|kept| kept.place),
                })
            }
            Asking::Save => Box::new(actions::SaveLayout {
                name: Some(typed),
                rooms: Some(self.rooms),
                ..actions::SaveLayout::default()
            }),
            Asking::Replace { kept, rooms } => Box::new(actions::SaveLayout {
                name: Some(kept.name.clone()),
                rooms: Some(*rooms),
                replace: true,
                place: Some(kept.place),
            }),
            Asking::Rename(kept) => Box::new(actions::RenameLayout {
                name: kept.name.clone(),
                to: Some(typed),
                place: Some(kept.place),
            }),
            Asking::Delete(kept) => Box::new(actions::DeleteLayout {
                name: kept.name.clone(),
                place: Some(kept.place),
            }),
        };
        window.dispatch_action(action, cx);
    }

    /// `escape`: a form or a question goes back to what it was opened from.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.from_form {
            // With the name as it was typed.
            self.from_form = false;
            self.asking = Asking::Save;
            self.refused = None;
            self.focus(window, cx);
            return cx.notify();
        }
        if self.from_list {
            return self.done(window, cx);
        }
        self.close(window, cx);
    }

    /// Goes back to the list after a form was carried out or left; closes
    /// when it was not opened from there.
    pub(super) fn done(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.from_list = false;
        self.from_form = false;
        self.ask(Asking::Which, window, cx);
        self.focus(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let _gone = self
            .workspace
            .update(cx, |w, cx| w.close_layout_list(window, cx));
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Which {
            self.ask_from_here(Asking::Save, window, cx);
        }
    }

    fn toggle_rooms(&mut self, cx: &mut Context<'_, Self>) {
        if self.asking == Asking::Save {
            self.rooms = !self.rooms;
            cx.notify();
        }
    }

    /// Runs `f` on the selected layout when it is the profile's own, and
    /// says why not otherwise.
    fn on_saved(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(Kept, bool) -> Asking,
    ) {
        if self.asking != Asking::Which {
            return;
        }
        match self.selected_saved() {
            Some((kept, rooms)) => self.ask_from_here(f(kept, rooms), window, cx),
            None => self.refuse("Choose a layout you saved".into(), cx),
        }
    }

    /// A small button of a row.
    fn row_button(
        &self,
        id: String,
        label: String,
        which: Icon,
        keys: Option<SharedString>,
        ask: Asking,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let tip = super::plain_tip(t.clone(), label.clone().into(), keys);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .debug_selector(|| id.clone())
            .pressable(
                id,
                cx.listener(move |this, _, window, cx| {
                    // The press is the button's, not the row's.
                    cx.stop_propagation();
                    this.ask_from_here(ask.clone(), window, cx);
                }),
            )
            .tooltip(tip)
            .cursor_pointer()
            .flex_none()
            .size(scaled(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .child(icon(which, 14.).text_color(t.text_muted))
            .into_any_element()
    }

    /// The buttons of the row of the profile's layout numbered `at`.
    fn row_buttons(
        &self,
        at: usize,
        row: &LayoutRow,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let field = self.input.read(cx).focus_handle(cx);
        let key = |action: &dyn gpui::Action| crate::a11y::shortcut(action, &field, window, cx);
        let name = &row.name;
        let kept = Kept {
            name: name.clone(),
            place: at,
        };
        let over = Asking::Replace {
            kept: kept.clone(),
            rooms: row.rooms,
        };
        vec![
            self.row_button(
                format!("kyubi.layouts.rename.{at}"),
                format!("Rename {name}"),
                Icon::Pencil,
                key(&layouts::RenameSelected),
                Asking::Rename(kept.clone()),
                cx,
            ),
            self.row_button(
                format!("kyubi.layouts.replace.{at}"),
                format!("Save this layout over {name}"),
                Icon::Save,
                key(&layouts::SaveOverSelected),
                over,
                cx,
            ),
            self.row_button(
                format!("kyubi.layouts.delete.{at}"),
                format!("Delete {name}"),
                Icon::Trash,
                key(&layouts::DeleteSelected),
                Asking::Delete(kept),
                cx,
            ),
        ]
    }

    fn render_row(
        &self,
        at: usize,
        row: &LayoutRow,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let selected = at == self.selected;
        let id = row.kind.id();
        let buttons = match row.kind {
            RowKind::Saved(number) => self.row_buttons(number, row, window, cx),
            RowKind::Previous | RowKind::Preset(_) => Vec::new(),
        };
        let which = match row.kind {
            RowKind::Previous => Icon::Reset,
            RowKind::Saved(_) if row.rooms => Icon::RowsPreview,
            RowKind::Saved(_) | RowKind::Preset(_) => Icon::SplitRight,
        };
        let list = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("layouts-{id}")))
            .role(Role::ListBoxOption)
            .aria_label(row.spoken())
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(self.order.len() + 1)
            .debug_selector(|| format!("layouts-{id}"))
            .pressable(
                format!("kyubi.layouts.item.{id}"),
                cx.listener(move |this, _, window, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                }),
            )
            // The accessibility Click chooses it as enter does, without
            // hit-testing the last frame (as the palette's entries do).
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = list.update(cx, |this, cx| {
                    this.selected = at;
                    this.confirm(window, cx);
                });
            })
            .w_full()
            .h(scaled(entry_height()))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(
                div()
                    .w(scaled(20.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(icon(which, 15.).text_color(t.text_muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .child(crate::emoji::text(row.title.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(row.says.clone()),
                    ),
            )
            .children(buttons)
            .into_any_element()
    }

    /// The row after the layouts.
    fn render_save(&self, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let at = self.order.len();
        let selected = self.selected == at;
        let list = cx.entity().downgrade();
        div()
            .id("layouts-save")
            .role(Role::ListBoxOption)
            .aria_label(SAVE)
            .aria_selected(selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(at + 1)
            .debug_selector(|| "layouts-save".to_owned())
            .pressable(
                "kyubi.layouts.save",
                cx.listener(|this, _, window, cx| this.save(window, cx)),
            )
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = list.update(cx, |this, cx| this.save(window, cx));
            })
            .w_full()
            .h(scaled(34.))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .cursor_pointer()
            .text_color(t.text_muted)
            .when(selected, |d| d.bg(t.selection))
            .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
            .child(
                div()
                    .w(scaled(20.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(icon(Icon::Plus, 14.).text_color(t.text_muted)),
            )
            .child(SAVE)
            .into_any_element()
    }

    /// The box that says whether the layout keeps its rooms.
    fn render_rooms(&self, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        const LABEL: &str = "Keep the rooms open in it";
        let t = &self.tokens;
        let on = self.rooms;
        let mark = div()
            .flex_none()
            .size(scaled(15.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_SMALL)
            .border(OUTLINE)
            .border_color(if on { t.accent } else { t.border })
            .when(on, |d| d.child(icon(Icon::Check, 11.).text_color(t.accent)));
        let field = self.input.read(cx).focus_handle(cx);
        let keys = crate::a11y::shortcut(&layouts::ToggleRooms, &field, window, cx);
        let list = cx.entity().downgrade();
        div()
            .id("layouts-rooms")
            .role(Role::CheckBox)
            .aria_label(LABEL)
            .aria_toggled(on.into())
            .debug_selector(|| "layouts-rooms".to_owned())
            .pressable(
                "kyubi.layouts.rooms",
                cx.listener(move |this, _, window, cx| {
                    this.toggle_rooms(cx);
                    window.focus(&field, cx);
                }),
            )
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, _, cx| {
                let _gone = list.update(cx, LayoutList::toggle_rooms);
            })
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .px(scaled(9.))
            .py(spaced(3.))
            .child(mark)
            .child(LABEL)
            .children(keys.map(|keys| key_cap(t, &keys)))
            .into_any_element()
    }

    /// What the question or the form says under its field, or the reason of a
    /// refusal.
    fn render_note(&self) -> Option<AnyElement> {
        let t = &self.tokens;
        let said: SharedString = match (&self.refused, &self.asking) {
            (Some(why), _) => why.clone(),
            (None, Asking::Which) => return None,
            (None, Asking::Save) if self.rooms => {
                "It opens again with these rooms. It is kept encrypted on this device, for this \
                 profile alone."
                    .into()
            }
            (None, Asking::Save) => {
                "Only how the window is divided is kept. The room you are reading goes along when \
                 you open it."
                    .into()
            }
            (None, Asking::Replace { kept, .. }) => {
                let name = &kept.name;
                format!("Save what is open now as “{name}”? The layout of that name is replaced.")
                    .into()
            }
            (None, Asking::Rename(_)) => "The rest of the layout stays as it is.".into(),
            (None, Asking::Delete(Kept { name, .. })) => {
                format!("Delete the layout “{name}”? What is open now stays open.").into()
            }
        };
        let colour = match (&self.refused, self.asking.questions()) {
            (Some(_), _) => t.danger,
            (None, true) => t.text,
            (None, false) => t.text_muted,
        };
        Some(
            div()
                .id("layouts-note")
                .role(Role::Status)
                .aria_label(said.clone())
                .debug_selector(|| "layouts-note".to_owned())
                .px(scaled(9.))
                .py(spaced(3.))
                .text_size(scaled(12.))
                .text_color(colour)
                .child(crate::emoji::text(said))
                .into_any_element(),
        )
    }

    /// The buttons under a form or a question.
    fn render_answers(&self, window: &Window, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let yes = match &self.asking {
            Asking::Which => return None,
            Asking::Save => "Save",
            Asking::Replace { .. } => "Replace",
            Asking::Rename(_) => "Rename",
            Asking::Delete(_) => "Delete",
        };
        let t = &self.tokens;
        let from = if self.asking.questions() {
            self.question.clone()
        } else {
            self.input.read(cx).focus_handle(cx)
        };
        let key = |action: &dyn gpui::Action| crate::a11y::shortcut(action, &from, window, cx);
        // As the answers of a panel's question are drawn (D261).
        let button =
            |id: &'static str, label: &'static str, strong: bool, action: &dyn gpui::Action| {
                let keys = key(action);
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(label)
                    .when_some(keys.clone(), StatefulInteractiveElement::aria_keyshortcuts)
                    .debug_selector(|| id.to_owned())
                    .cursor_pointer()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(7.))
                    .px(scaled(12.))
                    .py(spaced(5.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .stands_out(false)
                    .border_color(if strong { t.accent } else { t.divider })
                    .bg(t.surface_raised)
                    .hover(|d| d.border_color(t.border))
                    .text_size(scaled(12.5))
                    .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(label)
                    .children(keys.map(|keys| key_cap(t, &keys)))
            };
        Some(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(8.))
                .px(scaled(9.))
                .pb(spaced(4.))
                .child(
                    button("layouts-yes", yes, true, &actions::palette::Confirm).pressable(
                        "kyubi.layouts.yes",
                        cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                    ),
                )
                .child(
                    button("layouts-cancel", "Cancel", false, &actions::palette::Close).pressable(
                        "kyubi.layouts.cancel",
                        cx.listener(|this, _, window, cx| this.leave(window, cx)),
                    ),
                )
                .into_any_element(),
        )
    }
}

impl gpui::Focusable for LayoutList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.asking.questions() {
            self.question.clone()
        } else {
            self.input.read(cx).focus_handle(cx)
        }
    }
}

impl Render for LayoutList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.refresh(cx);
        let t = self.tokens.clone();
        let lists = self.asking == Asking::Which;
        let list = lists.then(|| {
            let rows: Vec<AnyElement> = (0..self.order.len())
                .filter_map(|at| Some(self.render_row(at, self.row_at(at)?, window, cx)))
                .collect();
            div()
                .id("layouts-rows")
                .role(Role::ListBox)
                .aria_label("Layouts")
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows)
                .child(self.render_save(cx))
        });
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = lists.then(|| {
            self.row_at(self.selected)
                .map_or_else(|| SAVE.to_owned(), LayoutRow::spoken)
        });
        let chosen = live_region::selection(
            "kyubi.layouts.selection",
            chosen.as_deref(),
            self.selected,
            self.order.len() + 1,
        );
        let field = (!self.asking.questions()).then(|| {
            div()
                .h(scaled(34.))
                .flex_none()
                .px(scaled(9.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(9.))
                .border_color(t.divider)
                .map(|d| {
                    if lists {
                        d.border_b(OUTLINE)
                    } else {
                        // A form's field has a frame, or its hint reads as
                        // a line of text.
                        d.mx(scaled(9.))
                            .border(OUTLINE)
                            .rounded(RADIUS_CONTROL)
                            .bg(t.background)
                    }
                })
                .children(lists.then(|| icon(Icon::Search, 14.).text_color(t.text_muted)))
                .child(div().flex_1().child(Input::new(&self.input)))
        });
        let rooms = (self.asking == Asking::Save).then(|| self.render_rooms(window, cx));
        let title = self.asking.title();
        // The palette's place, so that what asks something is where it is
        // looked for; it leaves most of a small window to the list (D170).
        let (rem, view) = (window.rem_size(), window.viewport_size());
        let aside = scaled(120.).to_pixels(rem).min(view.width * 0.1);
        let above = scaled(44.).to_pixels(rem).min(view.height * 0.1);
        div()
            .id("layouts")
            .role(Role::Dialog)
            .aria_label(title)
            .accessibility_id("kyubi.layouts")
            .debug_selector(|| "layouts".to_owned())
            .key_context(if self.asking.questions() {
                "LayoutQuestion"
            } else {
                "Palette mode=layouts LayoutList"
            })
            .when(self.asking.questions(), |d| d.track_focus(&self.question))
            .absolute()
            .child(crate::paint::overlay_mark())
            .top(above)
            .max_h(view.height - above - px(12.))
            .left(aside)
            .right(aside)
            .mx_auto()
            .max_w(scaled(460.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .p(scaled(7.))
            .bg(t.overlay)
            .text_color(t.text)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectNext, _, cx| this.step(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectPrev, _, cx| this.step(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::Confirm, w, cx| this.confirm(w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::palette::Close, w, cx| this.leave(w, cx)))
            .on_action(cx.listener(|this, _: &layouts::SaveNew, w, cx| this.save(w, cx)))
            .on_action(cx.listener(|this, _: &layouts::ToggleRooms, _, cx| this.toggle_rooms(cx)))
            .on_action(cx.listener(|this, _: &layouts::RenameSelected, w, cx| {
                this.on_saved(w, cx, |kept, _| Asking::Rename(kept));
            }))
            .on_action(cx.listener(|this, _: &layouts::SaveOverSelected, w, cx| {
                this.on_saved(w, cx, |kept, rooms| Asking::Replace { kept, rooms });
            }))
            .on_action(cx.listener(|this, _: &layouts::DeleteSelected, w, cx| {
                this.on_saved(w, cx, |kept, _| Asking::Delete(kept));
            }))
            .children((!lists).then(|| {
                div()
                    .px(scaled(9.))
                    .pt(spaced(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
            }))
            .children(field)
            .children(rooms)
            .children(self.render_note())
            .children(list)
            .children(chosen)
            .children(self.render_answers(window, cx))
    }
}

impl Workspace {
    /// Opens the list of layouts, or closes it when it is open.
    pub(super) fn toggle_layout_list(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.layout_list.is_some() {
            self.close_layout_list(window, cx);
        } else {
            self.open_layout_list(Asking::Which, window, cx);
        }
    }

    /// Has the list ask for `asking`, opening it if it is closed.
    pub(super) fn open_layout_list(
        &mut self,
        asking: Asking,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(list) = self.layout_list.clone() {
            return list.update(cx, |list, cx| list.ask_from_here(asking, window, cx));
        }
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.menu = None;
        self.close_viewer(window, cx);
        self.layout_list_back = window.focused(cx);
        let (workspace, rows, tokens) = (cx.weak_entity(), self.layout_rows(), self.tokens());
        let list = cx.new(|cx| LayoutList::new(workspace, asking, rows, tokens, window, cx));
        list.update(cx, |list, cx| list.focus(window, cx));
        self.layout_list = Some(list);
        cx.notify();
    }

    /// Closes the list and gives the focus back to where it was.
    pub(super) fn close_layout_list(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.layout_list.take().is_none() {
            return;
        }
        let back = self.layout_list_back.take();
        self.sync_focus(window, cx);
        self.focus_back(back, window, cx);
        cx.notify();
    }
}
