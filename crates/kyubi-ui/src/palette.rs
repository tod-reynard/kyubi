// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command palette ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#command-palette)).
//! It lists every action that builds without arguments, and the preset
//! entries of the actions that take arguments ("Toggle the left dock"), in
//! the order `kyubi_core::keys::rank` gives for the query (KT-9 to KT-11);
//! the shell only case-folds the strings (EX-3) and dispatches the chosen
//! action.

use gpui::{
    Action, App, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};

use crate::accounts::navigator;
use crate::actions::{self, RegionArg, Side};
use crate::assets::{Icon, MONO, icon};
use crate::features::{self, PaletteOffer};
use crate::theme::{RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled};
use crate::workspace::Workspace;
use crate::workspace::layouts::Preset;
use kyubi_core::appearance::ThemeMode;

/// How many entries the palette shows at once.
const SHOWN: usize = 12;

/// One action the palette offers.
struct Entry {
    name: &'static str,
    /// For a preset entry, its number among the action's preset entries
    /// (counted from 0, the `.<j>` of its accessibility ID) and the action
    /// with its arguments; none for an action that builds without them.
    preset: Option<(usize, Box<dyn Action>)>,
    /// What the entry does, which it reads as; the action's name stands
    /// after it.
    title: SharedString,
    /// The case-folded name and title as code points (EX-3), the input to
    /// `rank`.
    folded: Vec<u32>,
}

/// What an action does, in short: the first clause of its documentation,
/// without its full stop and its code marks.
fn title(doc: &str) -> String {
    let text = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.replace('`', "");
    let end = [". ", ": ", "; ", " ("]
        .iter()
        .filter_map(|mark| text.find(mark))
        .min()
        .unwrap_or(text.len());
    let clause = text.get(..end).unwrap_or(&text);
    clause.trim_end_matches('.').to_owned()
}

impl Entry {
    /// The entry of the action `name`, which does what `title` says.
    fn new(name: &'static str, preset: Option<(usize, Box<dyn Action>)>, title: String) -> Self {
        Self {
            name,
            preset,
            folded: fold(&format!("{name} {title}")),
            title: title.into(),
        }
    }

    /// The action the entry runs.
    fn action(&self, cx: &App) -> Option<Box<dyn Action>> {
        match &self.preset {
            Some((_, action)) => Some(action.boxed_clone()),
            None => cx.build_action(self.name, None).ok(),
        }
    }

    /// The entry's accessibility ID (ui-and-keyboard.md, Accessibility).
    fn accessibility_id(&self) -> String {
        match &self.preset {
            Some((j, _)) => format!("kyubi.palette.item.{}.{j}", self.name),
            None => format!("kyubi.palette.item.{}", self.name),
        }
    }
}

/// What the workspace hands the palette when it opens it.
pub struct Offer {
    /// The theme mode to draw in.
    pub mode: ThemeMode,
    /// The accounts of the navigator's rail, by their position from 1.
    pub accounts: Vec<usize>,
    /// A query to open with, already typed.
    pub query: Option<String>,
}

/// The preset entries of the actions that take arguments: each action with
/// the arguments it is offered with, and the entry's title.
fn presets(accounts: &[usize]) -> Vec<(Box<dyn Action>, String)> {
    let mut out: Vec<(Box<dyn Action>, String)> = Vec::new();
    let sides = [
        (Side::Left, "left"),
        (Side::Right, "right"),
        (Side::Bottom, "bottom"),
    ];
    for (side, word) in sides {
        out.push((
            Box::new(actions::ToggleDock { side }),
            format!("Toggle the {word} dock"),
        ));
    }
    for (side, word) in sides {
        out.push((
            Box::new(actions::ToggleDockAutoHide { side }),
            format!("Toggle auto-hide of the {word} dock"),
        ));
    }
    // Nothing moves to the left dock, which is the navigator's (D94).
    let regions = [
        (RegionArg::Right, "the right dock"),
        (RegionArg::Bottom, "the bottom dock"),
        (RegionArg::Centre, "the centre"),
    ];
    for (region, words) in regions {
        out.push((
            Box::new(actions::MoveToRegion { region }),
            format!("Move the panel to {words}"),
        ));
    }
    for (region, words) in regions {
        out.push((
            Box::new(actions::MoveGroupToRegion { region }),
            format!("Move the group to {words}"),
        ));
    }
    for preset in Preset::ALL {
        out.push((
            Box::new(actions::OpenLayout {
                name: Some(preset.name().to_owned()),
            }),
            format!("Open the {} layout", preset.name()),
        ));
    }
    for &account in accounts {
        out.push((
            Box::new(navigator::BrowseAccount { account }),
            format!("Browse account {account}"),
        ));
    }
    out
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
    /// Opens the palette over `workspace`, with what the workspace offers
    /// (`offer`). The offer is passed in because the workspace opens the
    /// palette from its own action handler, while GPUI holds it for update.
    pub fn new(
        workspace: WeakEntity<Workspace>,
        offer: Offer,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let Offer {
            mode,
            accounts,
            query,
        } = offer;
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Run an action");
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Filter actions".into()))
                    .with_placeholder(Some("Run an action".into()))
                    .with_accessibility_id(Some("kyubi.palette.query".into())),
            );
            if let Some(query) = query {
                state.set_value(query, window, cx);
            }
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
                PaletteOffer::Core => {
                    let said = docs.get(name).map_or_else(|| name.to_owned(), |d| title(d));
                    Some(Entry::new(name, None, said))
                }
                PaletteOffer::Module { title, .. } => {
                    Some(Entry::new(name, None, title.to_owned()))
                }
                PaletteOffer::Unavailable => None,
            })
            .collect();
        // The preset entries, each numbered among its action's.
        let mut counts: std::collections::HashMap<&'static str, usize> =
            std::collections::HashMap::new();
        for (action, title) in presets(&accounts) {
            let name = action.name();
            let j = counts.entry(name).or_default();
            entries.push(Entry::new(name, Some((*j, action)), title));
            *j += 1;
        }
        // An action with preset entries is listed by them alone: the
        // `OpenLayout` that builds without a name only opens the palette
        // again.
        entries.retain(|e| e.preset.is_some() || !counts.contains_key(e.name));
        // Stable, so an action's preset entries stay in their order.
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

    /// The names of the actions the palette lists, by name, once for each
    /// entry.
    #[cfg(test)]
    pub(crate) fn names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|e| e.name).collect()
    }

    /// Selects the listed entry whose accessibility ID is `id` and runs it,
    /// as a click on it does. False when no listed entry has that ID.
    #[cfg(test)]
    pub(crate) fn run_id(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(at) = self.order.iter().position(|i| {
            self.entries
                .get(*i)
                .is_some_and(|e| e.accessibility_id() == id)
        }) else {
            return false;
        };
        self.selected = at;
        self.confirm(window, cx);
        true
    }

    /// The entries' accessibility IDs, in the palette's order for the
    /// query.
    #[cfg(test)]
    pub(crate) fn shown_ids(&self) -> Vec<String> {
        self.order
            .iter()
            .filter_map(|i| self.entries.get(*i))
            .map(Entry::accessibility_id)
            .collect()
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
            .and_then(|e| e.action(cx));
        self.close(window, cx);
        if let Some(action) = chosen {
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
                let keys = entry.action(cx).and_then(|action| {
                    let back = self.back.as_ref()?;
                    crate::a11y::shortcut(action.as_ref(), back, window, cx)
                });
                Some(
                    div()
                        .id(SharedString::from(format!("palette-entry-{row}")))
                        .role(Role::ListBoxOption)
                        .aria_label(entry.title.clone())
                        .aria_description(entry.name)
                        .aria_selected(selected)
                        .aria_position_in_set(row + 1)
                        .aria_size_of_set(shown)
                        .when_some(keys.clone(), StatefulInteractiveElement::aria_keyshortcuts)
                        .accessibility_id(entry.accessibility_id())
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
                        .items_center()
                        .gap(px(12.))
                        .px(px(9.))
                        .py(px(5.))
                        .rounded(RADIUS_CONTROL)
                        .cursor_pointer()
                        .when(selected, |d| d.bg(t.selection))
                        .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(t.text)
                                .child(entry.title.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_family(MONO)
                                .text_size(scaled(10.5))
                                .text_color(t.text_muted)
                                .child(entry.name),
                        )
                        .children(keys.map(|keys| {
                            div()
                                .flex_none()
                                .px(px(5.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(t.divider)
                                .bg(t.surface_raised)
                                .font_family(MONO)
                                .text_size(scaled(10.5))
                                .text_color(t.text_muted)
                                .child(keys)
                        })),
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
            .top(px(44.))
            .left(px(120.))
            .right(px(120.))
            .mx_auto()
            .max_w(scaled(720.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(7.))
            .bg(t.overlay)
            .border_1()
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .shadow_lg()
            .occlude()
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
                    .h(px(34.))
                    .px(px(9.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.))
                    .border_b_1()
                    .border_color(t.divider)
                    .child(icon(Icon::Search, 14.).text_color(t.text_muted))
                    .child(div().flex_1().child(Input::new(&self.input))),
            )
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

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn a_title_is_the_first_clause() {
        for (doc, said) in [
            ("Quit kyubi.", "Quit kyubi"),
            (
                "Split right; the new group shows a copy of the active panel.",
                "Split right",
            ),
            (
                "Select the oldest loaded row of the timeline; older rows are\nasked for.",
                "Select the oldest loaded row of the timeline",
            ),
            (
                "Replace the workspace with the `classic` layout, keeping the room\nbeing read.",
                "Replace the workspace with the classic layout, keeping the room being read",
            ),
            ("", ""),
        ] {
            assert_eq!(title(doc), said);
        }
    }
}
