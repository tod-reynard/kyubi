// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command palette ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#command-palette)).
//! It lists every action that builds without arguments, in the order
//! `kyubi_core::keys::rank` gives for the query (KT-9 to KT-11); the shell
//! only case-folds the strings (EX-3) and dispatches the chosen action.

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};

use crate::actions;
use crate::features::{self, PaletteOffer};
use crate::theme::Tokens;
use crate::workspace::Workspace;
use kyubi_core::appearance::ThemeMode;

/// How many entries the palette shows at once.
const SHOWN: usize = 12;

/// One action the palette offers.
struct Entry {
    name: &'static str,
    doc: Option<SharedString>,
    /// The case-folded name as code points (EX-3), the input to `rank`.
    folded: Vec<u32>,
}

/// The open palette.
pub struct Palette {
    workspace: WeakEntity<Workspace>,
    input: Entity<InputState>,
    entries: Vec<Entry>,
    /// Indices into `entries`, in the core's order.
    order: Vec<usize>,
    selected: usize,
    tokens: Tokens,
    /// The element focused when the palette opened, where the chosen
    /// action is dispatched once focus returns: its bindings are the ones
    /// in force for the entries.
    back: Option<FocusHandle>,
    _subscription: Subscription,
}

/// Case-folds text into code points (EX-3: Unicode tables are the shell's).
pub(crate) fn fold(text: &str) -> Vec<u32> {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(u32::from)
        .collect()
}

impl Palette {
    /// Opens the palette over `workspace`, drawn in `mode`. The mode is passed
    /// in because the workspace opens the palette from its own action handler,
    /// while GPUI holds it for update.
    pub fn new(
        workspace: WeakEntity<Workspace>,
        mode: ThemeMode,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Run an action");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Filter actions".into()))
                    .with_placeholder(Some("Run an action".into()))
                    .with_accessibility_id(Some("kyubi.palette.query".into())),
            );
            state
        });
        let docs = cx.action_documentation().clone();
        let mut entries: Vec<Entry> = cx
            .all_action_names()
            .iter()
            .copied()
            .filter(|name| !name.starts_with("palette::") && cx.build_action(name, None).is_ok())
            // A feature module's action is offered only where its handler is
            // on the focused panel's path, which is still the panel's while
            // the palette opens; it is listed with its palette entry's words
            // (features-and-mscs.md, Actions and palette entries).
            .filter_map(|name| match features::palette_offer(name, window, cx) {
                PaletteOffer::Core => Some(Entry {
                    name,
                    doc: docs
                        .get(name)
                        .map(|d| SharedString::from(d.lines().next().unwrap_or("").to_owned())),
                    folded: fold(name),
                }),
                PaletteOffer::Module { title, description } => Some(Entry {
                    name,
                    doc: Some(SharedString::from(format!("{title}: {description}"))),
                    folded: fold(name),
                }),
                PaletteOffer::Unavailable => None,
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(b.name));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
            }
        });
        let tokens = Tokens::for_mode(mode);
        let back = window.focused(cx);
        let mut this = Self {
            workspace,
            input,
            entries,
            order: Vec::new(),
            selected: 0,
            tokens,
            back,
            _subscription: subscription,
        };
        this.refilter(cx);
        this
    }

    /// The names of the actions the palette lists, by name.
    #[cfg(test)]
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.name).collect()
    }

    /// Puts focus in the query field.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn refilter(&mut self, cx: &mut Context<'_, Self>) {
        let query = fold(&self.input.read(cx).value());
        let folded: Vec<Vec<u32>> = self.entries.iter().map(|e| e.folded.clone()).collect();
        self.order = kyubi_core::keys::rank(&query, &folded);
        self.selected = 0;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.update(cx, |w, cx| w.close_palette(window, cx));
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let chosen = self
            .order
            .get(self.selected)
            .and_then(|i| self.entries.get(*i))
            .map(|e| e.name);
        self.close(window, cx);
        if let Some(name) = chosen
            && let Ok(action) = cx.build_action(name, None)
        {
            window.dispatch_action(action, cx);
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

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let t = &self.tokens;
        let shown = self.order.len().min(SHOWN);
        let palette = cx.entity().downgrade();
        let rows: Vec<_> = self
            .order
            .iter()
            .take(SHOWN)
            .enumerate()
            .filter_map(|(row, i)| {
                let entry = self.entries.get(*i)?;
                let selected = row == self.selected;
                // The binding in force where the action will run, so a
                // screen reader can say it; none for an unbound action.
                let keys = cx.build_action(entry.name, None).ok().and_then(|action| {
                    let back = self.back.as_ref()?;
                    crate::a11y::shortcut(action.as_ref(), back, window, cx)
                });
                Some(
                    div()
                        .id(SharedString::from(format!("palette-entry-{row}")))
                        .role(Role::ListBoxOption)
                        .aria_label(entry.name)
                        .aria_selected(selected)
                        .aria_position_in_set(row + 1)
                        .aria_size_of_set(shown)
                        .when_some(keys, StatefulInteractiveElement::aria_keyshortcuts)
                        .when_some(
                            entry.doc.clone(),
                            StatefulInteractiveElement::aria_description,
                        )
                        .accessibility_id(format!("kyubi.palette.item.{}", entry.name))
                        // A click runs the entry as enter does: the palette
                        // closes and the action is dispatched.
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.selected = row;
                            this.confirm(window, cx);
                        }))
                        // So does the accessibility Click (UIA SelectionItem
                        // Select on an unselected entry, AT-SPI `click`).
                        // Without a handler of its own GPUI turns it into a
                        // mouse click at the node's centre, which depends on
                        // hit-testing the last frame drawn; this does not.
                        .on_a11y_action(gpui::AccessibleAction::Click, {
                            let palette = palette.clone();
                            move |_, window, cx| {
                                let _gone = palette.update(cx, |this, cx| {
                                    this.selected = row;
                                    this.confirm(window, cx);
                                });
                            }
                        })
                        .flex()
                        .flex_row()
                        .justify_between()
                        .gap_4()
                        .px_2()
                        .py_0p5()
                        .when(row == self.selected, |d| d.bg(t.accent_bg))
                        .child(div().text_color(t.fg).child(entry.name))
                        .children(
                            entry
                                .doc
                                .clone()
                                .map(|d| div().text_color(t.muted).child(d)),
                        ),
                )
            })
            .collect();
        div()
            .id("palette")
            .role(Role::Dialog)
            .aria_label("Command palette")
            .accessibility_id("kyubi.palette")
            .key_context("Palette mode=commands")
            .absolute()
            .top(px(48.))
            .left(px(120.))
            .right(px(120.))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(t.overlay)
            .border_1()
            .border_color(t.accent)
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
            .child(div().h(px(32.)).child(Input::new(&self.input)))
            .child(
                div()
                    .id("palette-entries")
                    .role(Role::ListBox)
                    .aria_label("Actions")
                    .flex()
                    .flex_col()
                    .children(rows),
            )
    }
}
