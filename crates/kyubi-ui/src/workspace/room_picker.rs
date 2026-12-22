// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The room picker of `spaces::AddChild`
//! ([D63](../../../../docs/architecture.md#decision-records)): a filterable
//! list of one account's joined rooms, chosen by keyboard like the
//! palette, whose keys it shares (`Palette > Input`: `up` / `down`,
//! `enter`, `escape`). The order for a query is the core's
//! `kyubi_core::keys::rank` over the case-folded names (KT-9 to KT-11); no
//! room ID or alias is typed or shown.

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::appearance::ThemeMode;
use kyubi_matrix::account::spaces::JoinedRoom;

use super::Workspace;
use crate::a11y::Pressable as _;
use crate::accounts::Text;
use crate::actions;
use crate::live_region;
use crate::palette::fold;
use crate::theme::{Tokens, scaled};

/// How many rooms the picker shows at once.
const SHOWN: usize = 12;

/// The open room picker.
pub(crate) struct RoomPicker {
    workspace: WeakEntity<Workspace>,
    /// The space browser it adds to, by its context key.
    browser: u64,
    input: Entity<InputState>,
    rooms: Vec<JoinedRoom>,
    /// Each room's case-folded name, the input to `rank`.
    folded: Vec<Vec<u32>>,
    /// Indices into `rooms`, in the core's order.
    order: Vec<usize>,
    selected: usize,
    /// The account the room is added through.
    account: Text,
    tokens: Tokens,
    _subscription: Subscription,
}

/// The filter field's hint.
const PLACEHOLDER: &str = "Filter your rooms";

impl RoomPicker {
    /// Opens the picker over `rooms`, for the browser `browser`, adding
    /// through `account`.
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        browser: u64,
        rooms: Vec<JoinedRoom>,
        account: Text,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Filter rooms".into()))
                    .with_placeholder(Some(PLACEHOLDER.into()))
                    .with_accessibility_id(Some("kyubi.room_picker.query".into())),
            );
            state
        });
        let folded = rooms.iter().map(|r| fold(&r.name)).collect();
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
            }
        });
        let mut this = Self {
            workspace,
            browser,
            input,
            rooms,
            folded,
            order: Vec::new(),
            selected: 0,
            account,
            tokens: Tokens::for_mode(mode),
            _subscription: subscription,
        };
        this.refilter(cx);
        this
    }

    /// Puts focus in the query field.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn refilter(&mut self, cx: &mut Context<'_, Self>) {
        let query = fold(&self.input.read(cx).value());
        self.order = kyubi_core::keys::rank(&query, &self.folded);
        self.selected = 0;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |w, cx| w.close_room_picker(window, cx));
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let chosen = self
            .order
            .get(self.selected)
            .and_then(|i| self.rooms.get(*i))
            .cloned();
        let browser = self.browser;
        if let (Some(room), Some(workspace)) = (chosen, self.workspace.upgrade()) {
            workspace.update(cx, |w, cx| w.space_child_picked(browser, &room, window, cx));
        } else {
            self.close(window, cx);
        }
    }

    fn step(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let n = self.order.len().min(SHOWN);
        if n == 0 {
            return;
        }
        self.selected = if forward {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
        cx.notify();
    }
}

/// An entry's name and what it is, as it is drawn and read.
fn entry_words(room: &JoinedRoom) -> (String, &'static str) {
    let name = if room.name.is_empty() {
        "Unnamed room".to_owned()
    } else {
        room.name.clone()
    };
    (name, if room.is_space { "space" } else { "room" })
}

impl Focusable for RoomPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for RoomPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let shown = self.order.len().min(SHOWN);
        let picker = cx.entity().downgrade();
        let rows: Vec<_> = self
            .order
            .iter()
            .take(SHOWN)
            .enumerate()
            .filter_map(|(row, i)| {
                let room = self.rooms.get(*i)?;
                let selected = row == self.selected;
                let (name, kind) = entry_words(room);
                Some(
                    div()
                        .id(SharedString::from(format!("room-picker-entry-{row}")))
                        .role(Role::ListBoxOption)
                        .aria_label(format!("{name}, {kind}"))
                        .aria_selected(selected)
                        .aria_position_in_set(row + 1)
                        .aria_size_of_set(shown)
                        .pressable(
                            format!("kyubi.room_picker.item.{}", room.room.0),
                            cx.listener(move |this, _, window, cx| {
                                this.selected = row;
                                this.confirm(window, cx);
                            }),
                        )
                        // The accessibility Click chooses it as enter does,
                        // without hit-testing the last frame (as the
                        // palette's entries do).
                        .on_a11y_action(gpui::AccessibleAction::Click, {
                            let picker = picker.clone();
                            move |_, window, cx| {
                                let _gone = picker.update(cx, |this, cx| {
                                    this.selected = row;
                                    this.confirm(window, cx);
                                });
                            }
                        })
                        .flex()
                        .flex_row()
                        .gap_2()
                        .px_2()
                        .when(selected, |d| d.bg(t.selection))
                        .child(div().text_color(t.text_muted).child(kind))
                        .child(div().text_color(t.text).child(crate::emoji::text(name))),
                )
            })
            .collect();
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = self.order.get(self.selected);
        let chosen = chosen.and_then(|i| self.rooms.get(*i)).map(|room| {
            let (name, kind) = entry_words(room);
            format!("{name}, {kind}")
        });
        let chosen = live_region::selection(
            "kyubi.room_picker.selection",
            chosen.as_deref(),
            self.selected,
            shown,
        );
        div()
            .id("room-picker")
            .role(Role::Dialog)
            .aria_label(format!("Add a room to the space as {}", self.account.label))
            .accessibility_id("kyubi.room_picker")
            .key_context("Palette mode=rooms")
            .absolute()
            .child(crate::paint::overlay_mark())
            .top(scaled(48.))
            .left(scaled(120.))
            .right(scaled(120.))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(t.overlay)
            .border_1()
            .border_color(t.border)
            .rounded_md()
            .shadow_lg()
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectNext, _, cx| this.step(true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::SelectPrev, _, cx| this.step(false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::palette::Confirm, w, cx| this.confirm(w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::palette::Close, w, cx| this.close(w, cx)))
            .child(
                div()
                    .text_color(t.text_muted)
                    .child(format!("Add a room as {}", self.account.drawn)),
            )
            .child(div().h(scaled(32.)).child(Input::new(&self.input)))
            .child(
                div()
                    .id("room-picker-entries")
                    .role(Role::ListBox)
                    .aria_label("Your rooms")
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .children(chosen)
    }
}
