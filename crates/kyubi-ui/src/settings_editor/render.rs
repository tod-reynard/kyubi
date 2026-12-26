// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the settings editor is drawn (D150;
//! [design-language.md](../../../docs/design-language.md#settings-editor)):
//! the search field and the scope tabs, one for each account among them
//! (D660), over one scrolling list of the
//! settings under their sections' headings, with the sections at the left
//! where the panel has room. Every control dispatches the named actions
//! that the keyboard has (D25).

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, AnyView, App, ClickEvent, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, ListOffset, ListState, MouseButton,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement, Styled as _, StyledText,
    Toggled, Window, anchored, canvas, container_query, deferred, div, list, point, px,
};
use gpui_base::input::{Input, InputState};
use kyubi_settings::shape::{Choice, Shape};
use serde_json::{Map, Value};

use super::{
    Apply, Cancel, Edit, EditorState, EditorView, Message, Mode, Reset, Reveal, RowView, Section,
    Select, SelectSection, Set, SetTarget, Tab, TargetArg,
};
use crate::a11y::{self, Pressable as _};
use crate::accounts::{Reader, Text};
use crate::actions::ActivatePanel;
use crate::assets::{Icon, MONO, icon};
use crate::change_kinds::{CHANGE_KINDS, ChangeKind};
use crate::live_region;
use crate::scroll::{Scrolled, list_scroll_bar_telling, scrolled};
use crate::theme::{RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, scaled};

/// How tall an entry not drawn yet is taken to be, for the scroll bar.
const ROW_ABOUT: f32 = 110.;
/// The narrowest panel whose sections are listed beside the settings.
const WITH_SECTIONS: f32 = 640.;
/// How wide the list of sections is.
const SECTIONS: f32 = 176.;
/// How tall the row of tabs is at least: a tab with a button beside it, so
/// that the settings stay where they are when another tab is chosen.
const TABS_ROW: f32 = 37.;
/// The widest a setting's text and fields grow.
const LINE: f32 = 680.;
/// How wide a drop-down list and a field are.
const FIELD: f32 = 300.;
/// How tall a line of scope tabs is.
const TAB_LINE: f32 = 29.;
/// How many lines of scope tabs are shown at once.
const TAB_LINES: f32 = 4.;
/// The tallest an open list of values grows before it scrolls.
const CHOICES: f32 = 320.;

/// One item of the drawn list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    /// The heading of the section at this place.
    Heading(usize),
    /// The row at this place.
    Row(usize),
}

/// What one frame draws the list's items from.
pub struct Drawing {
    panel: u64,
    view: EditorView,
    sections: Vec<Section>,
    items: Vec<Item>,
    /// The selected row's place.
    place: Option<usize>,
    mode: Mode,
    message: Option<Message>,
    input: Entity<InputState>,
    reset_tip: Tip,
    /// What each account of the profile is called.
    names: Vec<(String, Text)>,
    t: Tokens,
}

/// One scope tab as it is drawn.
pub struct TabView {
    /// Which it is.
    pub tab: Tab,
    /// Its name in the snapshot, as [`Tab::name`] gives it.
    pub name: String,
    /// What it says: whom a change applies to.
    pub label: Text,
    /// Whether it is the one shown.
    pub selected: bool,
    /// An account's avatar and its name as text, drawn in place of `label`.
    pub account: Option<(AnyElement, StyledText)>,
}

/// A press that brings the editor forward and dispatches `actions` in
/// turn, and that the row around the control does not see.
fn press(
    panel: u64,
    actions: Vec<Box<dyn Action>>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
        for action in &actions {
            window.dispatch_action(action.boxed_clone(), cx);
        }
    }
}

/// The names a setting's table is offered with, and the value a name has
/// that is not in it.
fn known_names(key: &str) -> (&'static [ChangeKind], Option<&'static str>) {
    match key {
        "timeline.event_visibility" => (&CHANGE_KINDS, Some("collapsed")),
        _ => (&[], None),
    }
}

/// Whether a set's `values` hold `choice`.
fn holds(values: &[Value], choice: &Choice) -> bool {
    values
        .iter()
        .any(|v| v.as_str() == Some(choice.value.as_str()))
}

/// A value as a reader sees it, for the "Default" note.
fn readable(shape: &Shape, value: &str) -> String {
    let value: Value = serde_json::from_str(value).unwrap_or(Value::Null);
    let text = match (shape, &value) {
        (Shape::Toggle, Value::Bool(true)) => "on".to_owned(),
        (Shape::Toggle, _) => "off".to_owned(),
        (Shape::Choice(choices), Value::String(v)) => choices
            .iter()
            .find(|c| c.value == *v)
            .map_or_else(|| v.clone(), |c| c.label.clone()),
        (Shape::Set(choices), Value::Array(values)) => {
            let chosen = choices.iter().filter(|c| holds(values, c));
            let labels: Vec<&str> = chosen.map(|c| c.label.as_str()).collect();
            labels.join(", ")
        }
        (Shape::Table(_), Value::Object(entries)) if entries.is_empty() => "none set".to_owned(),
        _ => shape.edit_text(&value),
    };
    if text.is_empty() {
        "empty".to_owned()
    } else {
        text
    }
}

/// Builds a button's tooltip.
type Tip = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// What the window says of the search field and the keys, which the
/// editor's drawing has no window to ask.
pub struct Asked {
    /// The button in the search field that empties it, while something is
    /// typed there. The header takes it out to draw it.
    pub clear: Cell<Option<AnyElement>>,
    /// The button that does so where no setting matches, on the same terms.
    pub show_all: Option<AnyElement>,
    /// The key that reaches the search field.
    pub search_key: Option<SharedString>,
    /// Whether the search field has the keyboard focus.
    pub searching: bool,
    /// The tooltip of a setting's reset, with its key (D170).
    pub reset_tip: Tip,
    /// The button that opens the edited scope's file in a text editor, where
    /// it has one to open.
    pub open_file: Option<AnyElement>,
    /// The scope tabs.
    pub tabs: Vec<TabView>,
    /// What stands in place of the settings, where the tab last shown is
    /// gone.
    pub gone: Option<&'static str>,
    /// What each account of the profile is called, by its name in a row.
    pub names: Vec<(String, Text)>,
}

/// Draws the editor of `state`'s panel.
pub fn render(
    view: EditorView,
    state: &EditorState,
    panel: u64,
    heading: &Text,
    mut asked: Asked,
    t: &Tokens,
    cx: &App,
) -> AnyElement {
    let p = panel;
    let sections = view.sections();
    let mut items = Vec::with_capacity(view.rows.len() + sections.len());
    for (s, section) in sections.iter().enumerate() {
        items.push(Item::Heading(s));
        items.extend((section.first..section.first + section.count).map(Item::Row));
    }
    let header = header(&view, state, p, heading, &mut asked, t, cx);
    let empty = view.rows.is_empty().then(|| {
        let text = asked.gone.unwrap_or("No setting matches the search");
        div()
            .id(SharedString::from(format!("settings-empty-{p}")))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(format!("kyubi.panel.settings.{p}.empty"))
            .p(scaled(16.))
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(10.))
            .text_color(t.text_muted)
            .child(text)
    });
    let drawing = Rc::new(Drawing {
        panel: p,
        place: view.place(state.selected),
        mode: state.mode,
        message: state.message.clone().filter(|m| m.error),
        input: state.input.clone(),
        reset_tip: asked.reset_tip,
        names: asked.names,
        t: t.clone(),
        view,
        sections,
        items,
    });
    drawing.update_list(state, cx);
    let here = drawing.section_here(state);
    let nav = drawing.section_list(state, here);
    let rows = {
        let drawing = Rc::clone(&drawing);
        list(state.list.clone(), move |ix, window, _| {
            drawing.item(ix, window)
        })
        .size_full()
    };
    let bar = list_scroll_bar_telling(&state.list, px(ROW_ABOUT), &state.scrolled);
    // A scroll further than the rows drawn before it shows rows whose places
    // are known only now that the list is laid out.
    let settle = {
        let (list, scrolled) = (state.list.clone(), Rc::clone(&state.scrolled));
        canvas(
            move |_, window, _| {
                let now = drawing.section_in_view(&list).filter(|_| scrolled.get());
                if now.is_some_and(|now| here != Some(now)) {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, (), _, _| {},
        )
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .text_size(scaled(13.5))
        .child(header)
        .children(empty.map(|d| d.children(asked.show_all)))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .child(container_query(move |size, window, _| {
                    let wide = size.width >= scaled(WITH_SECTIONS).to_pixels(window.rem_size());
                    div()
                        .size_full()
                        .flex()
                        .flex_row()
                        .when(wide, |d| d.child(nav))
                        .child(
                            div()
                                .id(SharedString::from(format!("settings-rows-{p}")))
                                .role(Role::ListBox)
                                .aria_label("Settings")
                                .accessibility_id(format!("kyubi.panel.settings.{p}.rows"))
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(rows)
                                .child(bar)
                                .child(settle.absolute().size_0()),
                        )
                })),
        )
        .into_any_element()
}

/// The title, the search field, the scope tabs, the YAML notice and what
/// the editor last said, unless a row says it.
fn header(
    view: &EditorView,
    state: &EditorState,
    p: u64,
    heading: &Text,
    asked: &mut Asked,
    t: &Tokens,
    cx: &App,
) -> AnyElement {
    let all = view.order.len();
    let count = if view.rows.len() == all {
        format!("{all} settings")
    } else {
        format!("{} of {all}", view.rows.len())
    };
    let title = div()
        .flex()
        .flex_row()
        .items_baseline()
        .justify_between()
        .gap(scaled(12.))
        .child(
            div()
                .id(SharedString::from(format!("settings-heading-{p}")))
                .role(Role::Heading)
                .aria_label(heading.label.clone())
                .min_w_0()
                .truncate()
                .text_size(scaled(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::emoji::text(heading.drawn.clone())),
        )
        .child(
            div()
                .id(SharedString::from(format!("settings-count-{p}")))
                .role(Role::Status)
                .aria_label(count.clone())
                .accessibility_id(format!("kyubi.panel.settings.{p}.count"))
                .flex_none()
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(count),
        );
    let focus = state.search.read(cx).focus_handle(cx);
    let field = div()
        .key_context("SettingsSearch")
        .relative()
        .child(a11y::field_target(
            format!("kyubi.panel.settings.{p}.search"),
            focus,
        ))
        .h(scaled(29.))
        .px(scaled(8.))
        .flex()
        .flex_row()
        .items_center()
        .gap(scaled(7.))
        .rounded(RADIUS_CONTROL)
        .border_1()
        .border_color(if asked.searching { t.accent } else { t.border })
        .bg(t.background)
        .child(icon(Icon::Search, 13.).text_color(t.text_muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(Input::new(&state.search)),
        )
        .children(asked.clear.take())
        .children(asked.search_key.as_ref().map(|keys| {
            div()
                .flex_none()
                .px(scaled(5.))
                .py(scaled(1.))
                .rounded(scaled(3.))
                .border_1()
                .border_color(t.divider)
                .bg(t.surface_raised)
                .font_family(MONO)
                .text_size(scaled(10.5))
                .text_color(t.text_muted)
                .child(keys.clone())
        }));
    let notice = view.notice.map(|text| {
        div()
            .id(SharedString::from(format!("settings-notice-{p}")))
            .role(Role::Status)
            .aria_label(text)
            .accessibility_id(format!("kyubi.panel.settings.{p}.notice"))
            .text_size(scaled(12.))
            .text_color(t.text_muted)
            .child(text)
    });
    // A failure about a listed setting stands in its row.
    let in_row = |m: &Message| m.error && view.rows.iter().any(|r| Some(r.key) == m.key);
    let message = state
        .message
        .as_ref()
        .filter(|m| !in_row(m))
        .map(|m| message(m, p, t));
    // Nothing at all where there is neither: in a narrow panel an empty
    // place would go on a line of its own, below the shown tab's mark.
    let file = asked.open_file.take();
    let beside = (message.is_some() || file.is_some()).then(|| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(12.))
            .pb(scaled(5.))
            .children(message)
            .children(file)
    });
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(scaled(9.))
        .px(scaled(16.))
        .pt(scaled(12.))
        .border_b_1()
        .border_color(t.divider)
        .child(title)
        .child(field)
        .children(notice)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                // The tabs' line lies on the border below, however tall the
                // button beside them is.
                .items_end()
                .justify_between()
                .min_h(scaled(TABS_ROW))
                .gap_x(scaled(12.))
                .child(scopes(std::mem::take(&mut asked.tabs), p, t))
                .children(beside),
        )
        .into_any_element()
}

/// Whom a change applies to: the scope tabs, or the name of the one scope an
/// editor has. A room's or a space's has nothing to switch to.
fn scopes(all: Vec<TabView>, p: u64, t: &Tokens) -> AnyElement {
    let only = match <[TabView; 1]>::try_from(all) {
        Ok([only]) => only,
        Err(all) => return tabs(all, p, t),
    };
    let only = only.label;
    let whom = format!("Changes apply to: {}", only.label);
    div()
        .id(SharedString::from(format!("settings-target-{p}")))
        .role(Role::Label)
        // The platforms name a `Label` by its value alone.
        .aria_label(whom.clone())
        .aria_value(whom)
        .accessibility_id(format!("kyubi.panel.settings.{p}.target"))
        .pt(scaled(3.))
        .pb(scaled(6.))
        .text_size(scaled(12.5))
        .text_color(t.text_muted)
        .child(only.drawn)
        .into_any_element()
}

/// What the editor last said.
fn message(m: &Message, p: u64, t: &Tokens) -> AnyElement {
    div()
        .id(SharedString::from(format!("settings-message-{p}")))
        .role(if m.error { Role::Alert } else { Role::Status })
        .aria_label(m.text.clone())
        .accessibility_id(format!("kyubi.panel.settings.{p}.message"))
        .text_size(scaled(12.))
        .text_color(if m.error { t.danger } else { t.text_muted })
        .child(m.text.clone())
        .into_any_element()
}

/// The scope tabs. They go on in further lines where the panel is narrow or
/// the accounts are many, and scroll past [`TAB_LINES`] of them.
fn tabs(all: Vec<TabView>, p: u64, t: &Tokens) -> AnyElement {
    let count = all.len();
    let shown = all.iter().position(|tab| tab.selected);
    let tabs = all.into_iter().enumerate().map(|(at, tab)| {
        let (scope, account) = match tab.tab {
            Tab::Application => (Some(TargetArg::Application), None),
            Tab::Profile => (Some(TargetArg::Profile), None),
            Tab::Account(account) => (Some(TargetArg::Account), Some(account + 1)),
            Tab::Itself => (None, None),
        };
        let word = match account {
            Some(n) => format!("account.{n}"),
            None => tab.name.split(':').next().unwrap_or_default().to_owned(),
        };
        let id = format!("kyubi.panel.settings.{p}.target.{word}");
        let words = match tab.account {
            Some((avatar, name)) => div()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .min_w_0()
                .child(avatar)
                .child(div().min_w_0().truncate().child(name))
                .into_any_element(),
            None => crate::emoji::text(tab.label.drawn).into_any_element(),
        };
        div()
            .id(SharedString::from(format!("settings-target-{p}-{word}")))
            .role(Role::Tab)
            .aria_label(tab.label.label)
            .aria_selected(tab.selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(count)
            .when_some(scope, |d, scope| {
                d.selectable(id, Some(p), Box::new(SetTarget { scope, account }))
            })
            .cursor_pointer()
            .flex_none()
            .max_w_full()
            .h(scaled(TAB_LINE))
            .px(scaled(9.))
            .pt(scaled(3.))
            .pb(scaled(6.))
            .border_b_2()
            .map(|d| {
                if tab.selected {
                    d.border_color(t.link).text_color(t.text)
                } else {
                    d.border_color(gpui::transparent_black())
                        .text_color(t.text_muted)
                        .hover(|d| d.text_color(t.text))
                }
            })
            .child(words)
    });
    let list = div()
        .id(SharedString::from(format!("settings-targets-{p}")))
        .role(Role::TabList)
        .aria_label("Whom a change applies to")
        .flex()
        .flex_row()
        .flex_wrap()
        .text_size(scaled(12.5))
        .children(tabs);
    let frame = div()
        .min_w_0()
        .max_w_full()
        .max_h(scaled(TAB_LINE * TAB_LINES));
    scrolled(format!("settings-targets-{p}-scroll"), frame, list)
        .follow(shown)
        .into_any_element()
}

impl Drawing {
    /// An item's name and a digest of what sets its height.
    fn digest(&self, item: Item) -> (&'static str, u64) {
        let mut hasher = DefaultHasher::new();
        match item {
            Item::Heading(s) => (self.sections.get(s).map_or("", |s| s.name), 0),
            Item::Row(i) => {
                let Some(row) = self.view.rows.get(i) else {
                    return ("", 0);
                };
                row.notes(Reader::Eye, &self.names).hash(&mut hasher);
                self.failure(row).map(|m| &m.text).hash(&mut hasher);
                (row.reset_in.is_some(), self.open(i)).hash(&mut hasher);
                (row.key, hasher.finish())
            }
        }
    }

    /// Whether the value field is open on the row at `i`.
    fn open(&self, i: usize) -> bool {
        self.mode == Mode::Field && self.place == Some(i)
    }

    /// The failure `row` shows.
    fn failure(&self, row: &RowView) -> Option<&Message> {
        self.message.as_ref().filter(|m| m.key == Some(row.key))
    }

    /// Tells the drawn list which of its items changed since the last
    /// frame, and scrolls the selected row into view when it is asked to.
    fn update_list(&self, state: &EditorState, cx: &App) {
        let now: Vec<_> = self.items.iter().map(|i| self.digest(*i)).collect();
        let mut then = state.items.borrow_mut();
        if *then != now {
            let same = |(a, b): &(&(&str, u64), &(&str, u64))| a == b;
            let head = then.iter().zip(&now).take_while(same).count();
            let tail = then[head..]
                .iter()
                .rev()
                .zip(now[head..].iter().rev())
                .take_while(same)
                .count();
            // The open field keeps the keys while its row is scrolled away.
            let field = state.field_handle(cx);
            let handles = self.items[head..now.len() - tail].iter().map(|item| {
                let open = matches!(item, Item::Row(i) if self.open(*i));
                open.then(|| field.clone()).flatten()
            });
            state
                .list
                .splice_focusable(head..then.len() - tail, handles);
            *then = now;
        }
        let reveal = state.reveal.take();
        if reveal != Reveal::Not {
            self.reveal(state, reveal);
        }
    }

    /// Scrolls the selected row into view, with its section's heading when
    /// it is the section's first; [`Reveal::Section`] puts the heading at
    /// the top, or as near it as the end of the list allows.
    fn reveal(&self, state: &EditorState, reveal: Reveal) {
        let Some(at) = self
            .place
            .and_then(|p| self.items.iter().position(|i| *i == Item::Row(p)))
        else {
            return;
        };
        state.scrolled.set(false);
        let first = at > 0 && matches!(self.items.get(at - 1), Some(Item::Heading(_)));
        let view = state.list.viewport_bounds();
        let row = state
            .list
            .bounds_for_item(at)
            .filter(|_| reveal == Reveal::Row);
        // A row taller than the view that fills most of it stays where it is:
        // a press on something in it leaves that under the pointer.
        if row.is_some_and(|row| {
            row.size.height > view.size.height
                && row.intersect(&view).size.height * 2. > view.size.height
        }) {
            self.reveal_section(state);
            return;
        }
        if row.is_some_and(|row| row.size.height <= view.size.height) {
            state.list.scroll_to_reveal_item(at);
        } else {
            // A jump, a row not measured, so not near what is shown, or one
            // that cannot be shown whole: its place alone says where to go.
            state.list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: px(0.),
            });
        }
        if first && state.list.logical_scroll_top().item_ix == at {
            state.list.scroll_to(ListOffset {
                item_ix: at - 1,
                offset_in_item: px(0.),
            });
        }
        self.reveal_section(state);
    }

    /// Shows the selected row's section in the list of sections.
    fn reveal_section(&self, state: &EditorState) {
        if let Some(section) = self.section_selected() {
            state.sections.scroll_to_item(section);
        }
    }

    /// The place of the section the list of sections marks: the one in view
    /// once the user has scrolled, and else the selected row's (D661).
    fn section_here(&self, state: &EditorState) -> Option<usize> {
        let in_view = state
            .scrolled
            .get()
            .then(|| self.section_in_view(&state.list));
        let here = in_view.flatten().or_else(|| self.section_selected());
        let name = here.and_then(|s| self.sections.get(s)).map(|s| s.name);
        state.marked.set(name);
        here
    }

    /// The place of the selected row's section.
    fn section_selected(&self) -> Option<usize> {
        self.section_of(self.place?)
    }

    /// The place of the section the row at `row` is in.
    fn section_of(&self, row: usize) -> Option<usize> {
        self.sections.iter().rposition(|s| s.first <= row)
    }

    /// The place of the section in view: the one at a line across the list,
    /// or none in a list too short to scroll. The line is the top edge. Over
    /// the last screenful it moves down to the bottom edge, since the
    /// sections there never reach the top: each is passed on the way, and
    /// the last one is in view at the end.
    ///
    /// Pixel geometry, so outside the core (EX-1, docs/verification.md).
    fn section_in_view(&self, list: &ListState) -> Option<usize> {
        let view = list.viewport_bounds();
        let height = view.size.height;
        let whole = list.max_offset_for_scrollbar().y;
        if whole <= px(0.) || height <= px(0.) {
            return None;
        }
        let left = whole + list.scroll_px_offset_for_scrollbar().y;
        let sweep = whole.min(height);
        let down = ((sweep - left) / sweep).clamp(0., 1.);
        // A heading brought to the top may lie a rounding below it.
        let line = view.top() + height * down + px(1.);
        let top = list.logical_scroll_top().item_ix;
        let at = (top..self.items.len())
            .take_while(|i| list.bounds_for_item(*i).is_some_and(|b| b.top() <= line))
            .last()
            .unwrap_or(top);
        match *self.items.get(at)? {
            Item::Heading(s) => Some(s),
            Item::Row(i) => self.section_of(i),
        }
    }

    /// The list of sections, with the one at `here` marked, and a way to any
    /// other.
    fn section_list(&self, state: &EditorState, here: Option<usize>) -> Scrolled {
        let (p, t) = (self.panel, &self.t);
        let count = self.sections.len();
        let entries = self.sections.iter().enumerate().map(|(i, section)| {
            let selected = here == Some(i);
            div()
                .id(SharedString::from(format!(
                    "settings-section-{p}-{}",
                    section.name
                )))
                .role(Role::ListBoxOption)
                .aria_label(section.title)
                .aria_selected(selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .selectable(
                    format!("kyubi.panel.settings.{p}.section.{}", section.name),
                    Some(p),
                    Box::new(SelectSection {
                        section: section.name.to_owned(),
                    }),
                )
                .cursor_pointer()
                .flex_none()
                .px(scaled(9.))
                .py(scaled(3.))
                .rounded(RADIUS_CONTROL)
                .map(|d| {
                    if selected {
                        d.bg(t.selection).text_color(t.text)
                    } else {
                        d.text_color(t.text_muted)
                            .hover(|d| d.bg(t.hover).text_color(t.text))
                    }
                })
                .child(div().truncate().child(section.title))
        });
        let list = div()
            .id(SharedString::from(format!("settings-sections-{p}")))
            .role(Role::ListBox)
            .aria_label("Sections")
            .accessibility_id(format!("kyubi.panel.settings.{p}.sections"))
            .flex()
            .flex_col()
            .gap(scaled(1.))
            .p(scaled(8.))
            .text_size(scaled(12.5))
            .children(entries);
        let frame = div()
            .flex_none()
            .w(scaled(SECTIONS))
            .h_full()
            .border_r_1()
            .border_color(t.divider);
        scrolled(format!("settings-sections-{p}-scroll"), frame, list)
            .track(&state.sections)
            .follow(here)
    }

    /// The list's item at `ix`.
    fn item(&self, ix: usize, window: &Window) -> AnyElement {
        match self.items.get(ix) {
            Some(Item::Heading(s)) => self.heading(*s),
            Some(Item::Row(i)) => self.row(*i, window),
            None => div().into_any_element(),
        }
    }

    fn heading(&self, s: usize) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let Some(section) = self.sections.get(s) else {
            return div().into_any_element();
        };
        div()
            .id(SharedString::from(format!(
                "settings-heading-{p}-{}",
                section.name
            )))
            .role(Role::Heading)
            .aria_label(section.title)
            .accessibility_id(format!("kyubi.panel.settings.{p}.heading.{}", section.name))
            .px(scaled(16.))
            .pt(scaled(if s == 0 { 14. } else { 24. }))
            .pb(scaled(4.))
            .text_size(scaled(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.text)
            .child(section.title)
            .into_any_element()
    }

    fn row(&self, i: usize, window: &Window) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let Some(row) = self.view.rows.get(i) else {
            return div().into_any_element();
        };
        let selected = self.place == Some(i);
        let id = format!("kyubi.panel.settings.{p}.setting.{}", row.key);
        let notes = |reader| {
            let mut notes = row.notes(reader, &self.names);
            if row.reset_in.is_some() {
                let default = readable(&row.facts.shape, &row.default);
                notes.push(format!("Default: {default}"));
            }
            notes
        };
        let label = format!(
            "{}, {}, from {}",
            row.title,
            readable(&row.facts.shape, &row.value),
            row.origin
        );
        let description = [
            std::slice::from_ref(&row.facts.description),
            notes(Reader::Tree).as_slice(),
        ]
        .concat()
        .join(". ");
        let reset = row.reset_in.is_some().then(|| {
            div()
                .id(SharedString::from(format!("setting-reset-{p}-{}", row.key)))
                .role(Role::Button)
                .aria_label(format!("Reset {}", row.title))
                .pressable(
                    format!("{id}.reset"),
                    press(p, vec![self.select(row), Box::new(Reset)]),
                )
                .tooltip({
                    let tip = Rc::clone(&self.reset_tip);
                    move |window, cx| tip(window, cx)
                })
                .cursor_pointer()
                .flex_none()
                .p(scaled(3.))
                .rounded(scaled(3.))
                .hover(|d| d.bg(t.hover))
                .child(icon(Icon::Reset, 13.).text_color(t.text_muted))
        });
        let failure = self.failure(row).map(|m| message(m, p, t));
        div()
            .id(SharedString::from(format!("setting-{p}-{}", row.key)))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_description(description)
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(self.view.rows.len())
            // An open list of values takes the keys.
            .when(
                selected && !matches!(self.mode, Mode::Choices(_)),
                StatefulInteractiveElement::aria_active_descendant,
            )
            .selectable(id, Some(p), self.select(row))
            .border_l_2()
            .border_color(if row.reset_in.is_some() {
                t.link
            } else {
                gpui::transparent_black()
            })
            .pl(scaled(14.))
            .pr(scaled(16.))
            .py(scaled(9.))
            .map(|d| {
                if selected {
                    d.bg(t.selection)
                } else {
                    d.hover(|d| d.bg(t.hover))
                }
            })
            .child(
                div()
                    .max_w(scaled(LINE))
                    .flex()
                    .flex_col()
                    .gap(scaled(5.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(scaled(6.))
                            .min_h(scaled(20.))
                            .child(
                                div()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text)
                                    .child(row.title),
                            )
                            .children(reset),
                    )
                    .map(|d| self.control(d, i, row, window))
                    .children(failure)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_x(scaled(10.))
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(scaled(11.))
                                    .child(row.key),
                            )
                            .children(
                                notes(Reader::Eye)
                                    .into_iter()
                                    .map(|n| div().child(crate::emoji::text(n))),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The action that selects `row`.
    #[expect(clippy::unused_self, reason = "it reads as the row's own")]
    fn select(&self, row: &RowView) -> Box<dyn Action> {
        Box::new(Select {
            key: row.key.to_owned(),
        })
    }

    /// Adds the description and the widget of the row's type.
    fn control(&self, d: gpui::Div, i: usize, row: &RowView, window: &Window) -> gpui::Div {
        let t = &self.t;
        let description = div()
            .min_w_0()
            .text_size(scaled(13.))
            .text_color(t.text_muted)
            .child(row.facts.description.clone());
        match &row.facts.shape {
            Shape::Toggle => d.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(scaled(9.))
                    .child(self.checkbox(row))
                    .child(description.flex_1()),
            ),
            Shape::Choice(choices) => d
                .child(description)
                .child(self.drop_down(i, row, choices, window)),
            // Typed as words while its field is open, which `enter` opens.
            Shape::Set(choices) if !self.open(i) => {
                d.child(description).child(self.set(row, choices))
            }
            Shape::Table(choices) if !self.open(i) => {
                d.child(description).child(self.table(row, choices))
            }
            shape => d.child(description).child(self.field(i, row, shape)),
        }
    }

    /// The names of a table, each with a button for every value it can have.
    /// A press writes the name's value to the scope's own table, whose other
    /// entries stay; the button after it takes its entry out again.
    fn table(&self, row: &RowView, choices: &[Choice]) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let locked = row.locked().is_some();
        let merged: Map<String, Value> = serde_json::from_str(&row.value).unwrap_or_default();
        let own = row.own_entries();
        let (known, unset) = known_names(row.key);
        let others = merged
            .keys()
            .chain(own.keys().filter(|name| !merged.contains_key(*name)))
            .filter(|name| known.iter().all(|kind| kind.event_type != name.as_str()));
        let names = known
            .iter()
            .map(|kind| (kind.event_type, Some(kind.title)))
            .chain(others.map(|name| (name.as_str(), None)));
        let writes = |after: Map<String, Value>| -> Vec<Box<dyn Action>> {
            if after.is_empty() {
                vec![self.select(row), Box::new(Reset)]
            } else {
                vec![Box::new(Set {
                    key: row.key.to_owned(),
                    value: Value::Object(after).to_string(),
                })]
            }
        };
        let id = format!("kyubi.panel.settings.{p}.setting.{}", row.key);
        let lines = names.map(|(name, title)| {
            let set = own.get(name).or_else(|| merged.get(name));
            let now = set.and_then(Value::as_str).or(unset);
            let called = title.unwrap_or(name);
            let buttons = choices.iter().map(|choice| {
                let on = now == Some(choice.value.as_str());
                let mut after = own.clone();
                after.insert(name.to_owned(), Value::String(choice.value.clone()));
                div()
                    .id(SharedString::from(format!(
                        "setting-value-{p}-{}-{name}-{}",
                        row.key, choice.value
                    )))
                    .role(Role::RadioButton)
                    .aria_label(format!("{called}: {}", choice.label))
                    .aria_description(choice.description.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .pressable(
                        format!("{id}.value.{name}.{}", choice.value),
                        press(p, writes(after)),
                    )
                    .cursor_pointer()
                    .flex_none()
                    .h(scaled(23.))
                    .px(scaled(7.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .text_size(scaled(12.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .map(|d| match (on, locked) {
                        // What nobody set is marked, but not as set: by an
                        // outline, since the row at hand has the colour of
                        // the selection (B1183).
                        (true, false) if set.is_some() => d.bg(t.link).text_color(t.background),
                        (true, _) => d
                            .bg(t.selection)
                            .border_color(t.text_muted)
                            .text_color(t.text),
                        (false, true) => d.text_color(t.text_disabled),
                        (false, false) => d.text_color(t.text_muted).hover(|d| d.bg(t.hover)),
                    })
                    .child(choice.label.clone())
            });
            let clear = own.contains_key(name).then(|| {
                let mut after = own.clone();
                after.remove(name);
                div()
                    .id(SharedString::from(format!(
                        "setting-clear-{p}-{}-{name}",
                        row.key
                    )))
                    .role(Role::Button)
                    .aria_label(format!("Reset {called}"))
                    .pressable(format!("{id}.clear.{name}"), press(p, writes(after)))
                    .cursor_pointer()
                    .p(scaled(3.))
                    .rounded(scaled(3.))
                    .hover(|d| d.bg(t.hover))
                    .child(icon(Icon::Reset, 12.).text_color(t.text_muted))
            });
            div()
                .id(SharedString::from(format!(
                    "setting-name-{p}-{}-{name}",
                    row.key
                )))
                .role(Role::RadioGroup)
                .aria_label(called.to_owned())
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_x(scaled(8.))
                .py(scaled(1.))
                .child(
                    div()
                        .flex_1()
                        .min_w(scaled(180.))
                        .text_size(scaled(12.5))
                        .map(|d| match title {
                            Some(title) => d.child(title),
                            None => d.font_family(MONO).child(name.to_owned()),
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .gap(scaled(2.))
                        .children(buttons),
                )
                .child(
                    div()
                        .flex_none()
                        .w(scaled(18.))
                        .children(clear.filter(|_| !locked)),
                )
        });
        let other = div()
            .id(SharedString::from(format!("setting-other-{p}-{}", row.key)))
            .role(Role::Button)
            .aria_label("Set another type")
            .pressable(
                format!("{id}.value"),
                press(p, vec![self.select(row), Box::new(Edit)]),
            )
            .cursor_pointer()
            .flex_none()
            .h(scaled(27.))
            .px(scaled(9.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(t.border)
            .hover(|d| d.bg(t.hover))
            .text_size(scaled(12.5))
            .child(icon(Icon::Plus, 12.).text_color(t.text_muted))
            .child("Another type");
        div()
            .id(SharedString::from(format!("setting-value-{p}-{}", row.key)))
            .role(Role::Group)
            .aria_label(row.title)
            .flex()
            .flex_col()
            .children(lines)
            .child(div().flex().flex_row().pt(scaled(4.)).child(other))
            .into_any_element()
    }

    fn checkbox(&self, row: &RowView) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let on = row.current == Value::Bool(true);
        let locked = row.locked().is_some();
        div()
            .id(SharedString::from(format!("setting-value-{p}-{}", row.key)))
            .role(Role::CheckBox)
            .aria_label(row.title)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .pressable(
                format!("kyubi.panel.settings.{p}.setting.{}.value", row.key),
                press(
                    p,
                    vec![Box::new(Set {
                        key: row.key.to_owned(),
                        value: (!on).to_string(),
                    })],
                ),
            )
            .cursor_pointer()
            .flex_none()
            .mt(scaled(1.))
            .size(scaled(17.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(scaled(4.))
            .border_1()
            .map(|d| match (on, locked) {
                (true, false) => d.border_color(t.link).bg(t.link),
                (true, true) => d.border_color(t.text_disabled).bg(t.text_disabled),
                (false, _) => d.border_color(t.border).bg(t.background),
            })
            .children(on.then(|| icon(Icon::Check, 12.).text_color(t.background)))
            .into_any_element()
    }

    /// A button for each value a set can hold, pressed in where it does.
    fn set(&self, row: &RowView, choices: &[Choice]) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let locked = row.locked().is_some();
        let values = row.current.as_array().map_or(&[][..], Vec::as_slice);
        let buttons = choices.iter().map(|choice| {
            let on = holds(values, choice);
            // The set as it is after the press, in the choices' order.
            let after: Vec<&str> = choices
                .iter()
                .filter(|c| holds(values, c) != (c.value == choice.value))
                .map(|c| c.value.as_str())
                .collect();
            div()
                .id(SharedString::from(format!(
                    "setting-value-{p}-{}-{}",
                    row.key, choice.value
                )))
                .role(Role::CheckBox)
                .aria_label(choice.label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .pressable(
                    format!(
                        "kyubi.panel.settings.{p}.setting.{}.value.{}",
                        row.key, choice.value
                    ),
                    press(
                        p,
                        vec![Box::new(Set {
                            key: row.key.to_owned(),
                            value: after.join(", "),
                        })],
                    ),
                )
                .cursor_pointer()
                .flex_none()
                .h(scaled(27.))
                .px(scaled(9.))
                .flex()
                .items_center()
                .rounded(RADIUS_CONTROL)
                .border_1()
                .text_size(scaled(13.))
                .map(|d| match (on, locked) {
                    (true, false) => d.border_color(t.link).bg(t.link).text_color(t.background),
                    (true, true) => d
                        .border_color(t.text_disabled)
                        .bg(t.text_disabled)
                        .text_color(t.background),
                    (false, _) => d
                        .border_color(t.border)
                        .bg(t.background)
                        .text_color(if locked { t.text_disabled } else { t.text }),
                })
                .child(choice.label.clone())
        });
        div()
            .id(SharedString::from(format!("setting-value-{p}-{}", row.key)))
            .role(Role::Group)
            .aria_label(row.title)
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(5.))
            .children(buttons)
            .into_any_element()
    }

    /// The box that a drop-down list and a closed field share.
    fn value_box(&self, row: &RowView, text: String, role: Role) -> gpui::Stateful<gpui::Div> {
        let (p, t) = (self.panel, &self.t);
        let locked = row.locked().is_some();
        div()
            .id(SharedString::from(format!("setting-value-{p}-{}", row.key)))
            .role(role)
            .aria_label(row.title)
            .aria_value(text.clone())
            .cursor_pointer()
            .w(scaled(FIELD))
            .max_w_full()
            .h(scaled(27.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(t.border)
            .bg(t.background)
            .text_size(scaled(13.))
            .text_color(if locked { t.text_disabled } else { t.text })
            .hover(|d| d.border_color(t.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(text))
    }

    fn drop_down(
        &self,
        i: usize,
        row: &RowView,
        choices: &[Choice],
        window: &Window,
    ) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let current = row.current.as_str().unwrap_or_default();
        let shown = choices
            .iter()
            .find(|c| c.value == current)
            .map_or_else(|| current.to_owned(), |c| c.label.clone());
        let open = match self.mode {
            Mode::Choices(at) if self.place == Some(i) => Some(at),
            _ => None,
        };
        div()
            .relative()
            .child(
                self.value_box(row, shown, Role::ComboBox)
                    .aria_expanded(open.is_some())
                    .pressable(
                        format!("kyubi.panel.settings.{p}.setting.{}.value", row.key),
                        press(p, vec![self.select(row), Box::new(Edit)]),
                    )
                    .child(icon(Icon::ChevronDown, 12.).text_color(t.text_muted)),
            )
            .children(open.map(|at| self.choices(row, choices, at, window)))
            .into_any_element()
    }

    /// The open list of a setting's values, over everything else. A press
    /// outside it closes it and does nothing else.
    fn choices(&self, row: &RowView, choices: &[Choice], at: usize, window: &Window) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        let current = row.current.as_str().unwrap_or_default();
        let count = choices.len();
        let entries = choices.iter().enumerate().map(|(i, choice)| {
            let selected = i == at;
            div()
                .id(SharedString::from(format!(
                    "setting-choice-{p}-{}",
                    choice.value
                )))
                .role(Role::ListBoxOption)
                .aria_label(choice.label.clone())
                .aria_description(choice.description.clone())
                .aria_selected(selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("kyubi.panel.settings.{p}.choice.{}", choice.value),
                    press(
                        p,
                        vec![Box::new(Set {
                            key: row.key.to_owned(),
                            value: choice.value.clone(),
                        })],
                    ),
                )
                .cursor_pointer()
                .px(scaled(8.))
                .py(scaled(5.))
                .rounded(RADIUS_CONTROL)
                .flex()
                .flex_row()
                .items_start()
                .gap(scaled(7.))
                .map(|d| {
                    if selected {
                        d.bg(t.selection)
                    } else {
                        d.hover(|d| d.bg(t.hover))
                    }
                })
                .child(div().flex_none().w(scaled(13.)).pt(scaled(3.)).children(
                    (choice.value == current).then(|| icon(Icon::Check, 12.).text_color(t.link)),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(choice.label.clone())
                        .when(!choice.description.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(scaled(11.5))
                                    .text_color(t.text_muted)
                                    .child(choice.description.clone()),
                            )
                        }),
                )
        });
        // The focus is the editor's, and a list drawn over everything else
        // is no part of it in the tree, so the choice is spoken.
        let chosen = live_region::selection(
            "kyubi.panel.settings.choice",
            choices.get(at).map(|choice| choice.label.as_ref()),
            at,
            count,
        );
        let size = window.viewport_size();
        let backdrop = div().w(size.width).h(size.height).occlude().on_mouse_down(
            MouseButton::Left,
            |_, window, cx| {
                window.dispatch_action(Box::new(Cancel), cx);
            },
        );
        let list = div()
            .id(SharedString::from(format!("setting-choices-{p}")))
            .role(Role::ListBox)
            .aria_label(format!("Values of {}", row.title))
            .accessibility_id(format!("kyubi.panel.settings.{p}.choices"))
            .flex()
            .flex_col()
            .p(scaled(4.))
            .text_size(scaled(13.))
            .text_color(t.text)
            .children(entries);
        let frame = div()
            .occlude()
            .child(crate::paint::overlay_mark())
            .w(scaled(FIELD + 60.))
            .max_h(scaled(CHOICES))
            .rounded(RADIUS_OVERLAY)
            .border_1()
            .border_color(t.border)
            .bg(t.overlay)
            .shadow_lg()
            .children(chosen);
        let menu = scrolled(format!("setting-choices-{p}-scroll"), frame, list).follow(Some(at));
        div()
            .absolute()
            .top(scaled(30.))
            .left_0()
            .child(
                deferred(anchored().position(point(px(0.), px(0.))).child(backdrop))
                    .with_priority(1),
            )
            .child(
                deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu))
                    .with_priority(2),
            )
            .into_any_element()
    }

    /// A field of text: a box that shows the value, and the input itself
    /// while it is open.
    fn field(&self, i: usize, row: &RowView, shape: &Shape) -> AnyElement {
        let (p, t) = (self.panel, &self.t);
        if !self.open(i) {
            let text = shape.edit_text(&row.current);
            let mono = matches!(shape, Shape::Json);
            return self
                .value_box(row, text, Role::Button)
                .when(mono, |d| d.font_family(MONO))
                .pressable(
                    format!("kyubi.panel.settings.{p}.setting.{}.value", row.key),
                    press(p, vec![self.select(row), Box::new(Edit)]),
                )
                .into_any_element();
        }
        let help = match shape {
            Shape::Words | Shape::Set(_) => "Commas between the words; enter saves, escape cancels",
            Shape::Table(_) => {
                "Such as `com.example.type = hidden`, with commas between the types; \
                 enter saves, escape cancels"
            }
            _ => "Enter saves, escape cancels",
        };
        let button = |name: &'static str, label: &'static str, action: Box<dyn Action>| {
            div()
                .id(SharedString::from(format!("setting-{name}-{p}")))
                .role(Role::Button)
                .aria_label(label)
                .pressable(
                    format!("kyubi.panel.settings.{p}.{name}"),
                    press(p, vec![action]),
                )
                .cursor_pointer()
                .flex_none()
                .px(scaled(9.))
                .py(scaled(3.))
                .rounded(RADIUS_CONTROL)
                .border_1()
                .border_color(t.border)
                .hover(|d| d.bg(t.hover))
                .text_size(scaled(12.))
                .child(label)
        };
        div()
            .key_context("SettingsValue")
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(6.))
                    .child(
                        div()
                            .id(SharedString::from(format!("settings-value-{p}")))
                            .role(Role::Group)
                            .aria_label(format!("New value of {}", row.title))
                            // The input inside carries
                            // `kyubi.panel.settings.<p>.value`.
                            .w(scaled(FIELD))
                            .max_w_full()
                            .h(scaled(27.))
                            .px(scaled(8.))
                            .flex()
                            .items_center()
                            .rounded(RADIUS_CONTROL)
                            .border_1()
                            .border_color(t.accent)
                            .bg(t.background)
                            .text_size(scaled(13.))
                            .child(Input::new(&self.input)),
                    )
                    .child(button("apply", "Save", Box::new(Apply)))
                    .child(button("cancel", "Cancel", Box::new(Cancel))),
            )
            .child(
                div()
                    .text_size(scaled(11.5))
                    .text_color(t.text_muted)
                    .child(help),
            )
            .into_any_element()
    }
}
