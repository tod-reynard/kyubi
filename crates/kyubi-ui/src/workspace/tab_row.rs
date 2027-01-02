// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tabs of a group where there are more than fit (D962): one row that
//! scrolls, tabs that get narrower first, or more rows, as `interface.tabs.overflow`
//! says. Whichever it is, the tab whose panel is shown is brought into
//! view, and while others are out of it a button at the end says how many,
//! with what is unread in them, and opens the menu of all tabs
//! ([ui-and-keyboard.md, When tabs don't
//! fit](../../../../docs/ui-and-keyboard.md#when-tabs-dont-fit)).
//!
//! Pinned tabs (D963) come first, in a part of their own that the others
//! scroll beside: they stay in view until they alone take the bar's width.
//! With `wrap` there is one part, since its rows show most tabs anyway.
//!
//! Which tabs are out of view is the core's to say
//! ([`kyubi_core::tab_row::hidden_tabs`]); this file measures them. A frame
//! knows only where the one before it had them, so another is drawn when
//! this one has them elsewhere.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Bounds, Context, ElementId, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement,
    Styled, WeakEntity, Window, div,
};
use kyubi_core::layout::{NodeId, NodeView, PanelId};
use kyubi_core::tab_row::{Place, Span, hidden_tabs};
use kyubi_settings::groups::TabOverflow;

use super::badges::Badged as _;
use super::chrome::TAB_BAR;
use super::context_menu::actions::{Open, Subject};
use super::hints::whole;
use super::key_tip::Words;
use super::{Workspace, node_name};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::actions;
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, scaled, shape};

/// The rows tabs take with `wrap` before they scroll.
const ROWS: f32 = 3.;
/// How narrow a tab gets with `shrink`, but for the shown one: its avatar,
/// a few letters and its mark.
pub(super) const SHRUNK: f32 = 80.;
/// The width of the button at the end, whatever it says: were it another
/// with each count, a scroll would move the tabs under the pointer.
const MORE: f32 = 88.;
/// Its width where the whole row is narrower than [`NARROW`]: it says the
/// number alone, or what is unread in its place.
const MORE_SHORT: f32 = 44.;
const NARROW: f32 = 320.;
/// What the other tabs keep beside pinned ones, which scroll from then on.
const UNPINNED: f32 = 120.;

/// What the tabs were last scrolled for: with another of these, the shown
/// one is brought into view again.
#[derive(Clone, Copy, Default, PartialEq)]
struct Shown {
    panel: u64,
    at: usize,
    of: usize,
    pinned: usize,
    window: Pixels,
    /// The width of the shown tab: a name that comes late makes it wider.
    tab: Pixels,
    /// The size of what shows each part's tabs, and how far they scroll.
    views: [(gpui::Size<Pixels>, gpui::Point<Pixels>); 2],
}

/// What a [`TabRow`] keeps while it is drawn.
#[derive(Clone, Default)]
struct Kept {
    /// Of the pinned part, and of the other tabs.
    handles: [ScrollHandle; 2],
    shown: Shown,
    /// What the last frame kept for the button at the end, drawn or not.
    end: Pixels,
    /// Whether it had the button.
    button: bool,
}

/// The tabs of a group, and the button that lists them where some are out
/// of view.
#[derive(IntoElement)]
pub(super) struct TabRow {
    workspace: WeakEntity<Workspace>,
    group: NodeId,
    bar: Stateful<gpui::Div>,
    tabs: Vec<AnyElement>,
    panels: Vec<PanelId>,
    active: usize,
    /// How many of them are pinned, which are the first ones.
    pinned: usize,
    overflow: TabOverflow,
}

impl TabRow {
    /// `tabs`, one for each of `group`'s `panels`, in `bar`, which is their
    /// tab list. The tab at `active` is the one shown, and the first
    /// `pinned` are the pinned ones.
    pub(super) fn new(
        workspace: WeakEntity<Workspace>,
        group: NodeId,
        bar: Stateful<gpui::Div>,
        tabs: Vec<AnyElement>,
        (panels, active): (&[PanelId], usize),
        pinned: usize,
        overflow: TabOverflow,
    ) -> Self {
        Self {
            workspace,
            group,
            bar,
            tabs,
            panels: panels.to_vec(),
            active,
            pinned,
            overflow,
        }
    }
}

/// `bounds` in whole pixels, as the core takes them.
fn place(bounds: Bounds<Pixels>) -> Place {
    let edge = |at: Pixels| i32::try_from(whole(at)).unwrap_or_default();
    Place {
        across: Span {
            from: edge(bounds.left()),
            to: edge(bounds.right()),
        },
        down: Span {
            from: edge(bounds.top()),
            to: edge(bounds.bottom()),
        },
    }
}

/// Which tabs are in the pinned part and which in the other.
type Parts = [Range<usize>; 2];

/// The places of the tabs out of view in the last frame, and none where all
/// fit without the button, which took `button` of the other tabs' width.
fn hidden(
    handles: &[ScrollHandle; 2],
    parts: &Parts,
    at: usize,
    button: Pixels,
) -> Option<Vec<usize>> {
    let button = u32::try_from(whole(button)).unwrap_or_default();
    // What the button takes, the pinned part gets back last: counted there
    // too, both parts could each fit without it and not together.
    let of = |part: usize, button: u32| {
        let (handle, range) = (&handles[part], &parts[part]);
        let offset = handle.offset();
        let tabs: Vec<Place> = (0..range.len())
            .map_while(|i| handle.bounds_for_item(i))
            .map(|tab| place(tab + offset))
            .collect();
        let shown = range.contains(&at).then(|| at - range.start);
        let out = hidden_tabs(&tabs, place(handle.bounds()), button, shown)?;
        Some(out.into_iter().map(|i| i + range.start).collect::<Vec<_>>())
    };
    match (of(0, 0), of(1, button)) {
        (None, None) => None,
        (pinned, others) => {
            let mut out = pinned.unwrap_or_default();
            out.extend(others.unwrap_or_default());
            Some(out)
        }
    }
}

impl RenderOnce for TabRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = node_name(self.group);
        let id = ElementId::Name(format!("tabs-{name}-row").into());
        let state = window.use_keyed_state(id, cx, |_, _| Kept::default());
        let Kept {
            handles,
            shown: last,
            end: kept,
            button: had,
        } = state.read(cx).clone();
        let rows = self.overflow == TabOverflow::Wrap;
        let (at, of) = (self.active, self.panels.len());
        let apart = !rows && self.pinned < of;
        let pinned = if apart { self.pinned } else { 0 };
        let parts: Parts = [0..pinned, pinned..of];
        let panel = self.panels.get(at).map_or(0, PanelId::raw);
        let part = usize::from(at >= pinned);
        let measure = move |handles: &[ScrollHandle; 2], window: &Window| Shown {
            panel,
            at,
            of,
            pinned,
            window: window.viewport_size().width,
            tab: handles[part]
                .bounds_for_item(at - if part == 0 { 0 } else { pinned })
                .map_or(Pixels::ZERO, |b| b.size.width),
            views: handles
                .each_ref()
                .map(|handle| (handle.bounds().size, handle.max_offset())),
        };
        // How wide the row is does not depend on the button, so neither does
        // which of its widths it has.
        let rem = window.rem_size();
        let wide = kept
            + handles[usize::from(pinned == 0)..]
                .iter()
                .map(|h| h.bounds().size.width)
                .sum::<Pixels>();
        let short = wide < scaled(NARROW).to_pixels(rem);
        let more = scaled(if short { MORE_SHORT } else { MORE });
        let shown = measure(&handles, window);
        // More rows keep the button's room free, so that it never moves a
        // tab to another row, which could make it needless again.
        let taken = move |end: Pixels| if rows { Pixels::ZERO } else { end };
        let out = hidden(&handles, &parts, at, taken(kept));
        let button = out.is_some();
        let end = if button || rows {
            more.to_pixels(rem)
        } else {
            Pixels::ZERO
        };
        if shown != last || had != button || kept != end {
            if shown != last {
                handles[part].scroll_to_item(at - parts[part].start);
            }
            state.update(cx, |kept, _| {
                kept.shown = shown;
                kept.button = button;
                kept.end = end;
            });
        }
        // What was measured is the frame before: once this one is laid out,
        // another is drawn where that is no longer so.
        let (drawn, said) = (handles.clone(), out.clone());
        window.defer(cx, move |window, cx| {
            if measure(&drawn, window) != shown || hidden(&drawn, &parts, at, taken(end)) != said {
                cx.notify(state.entity_id());
            }
        });
        let others = self.tabs.split_off(pinned.min(self.tabs.len()));
        let [pinned_handle, handle] = handles;
        let first = apart && pinned > 0;
        let front = first.then(|| {
            div()
                .id(SharedString::from(format!("tabs-{name}-pinned")))
                .min_w_0()
                .flex_shrink_1()
                .h_full()
                .flex()
                .flex_row()
                .overflow_x_scroll()
                .track_scroll(&pinned_handle)
                .children(self.tabs)
        });
        let area = div()
            .id(SharedString::from(format!("tabs-{name}-strip")))
            .min_w_0()
            .flex()
            .flex_row()
            .map(|d| {
                if rows {
                    d.flex_wrap()
                        .max_h(scaled(ROWS * TAB_BAR))
                        .overflow_y_scroll()
                } else {
                    d.h_full().overflow_x_scroll()
                }
            })
            // The pinned tabs give way only once these are at their least.
            .when(first, |d| d.min_w(scaled(UNPINNED)).flex_shrink(1000.))
            .track_scroll(&handle)
            .children(others);
        let list = out.and_then(|out| {
            let out: Vec<PanelId> = out
                .iter()
                .filter_map(|i| self.panels.get(*i))
                .copied()
                .collect();
            let workspace = self.workspace.upgrade()?;
            Some(workspace.read(cx).more_tabs(self.group, panel, &out, short))
        });
        let room = (rows && list.is_none()).then(|| div().flex_none().w(more));
        // Tabs as of some systems fill their bar (D1223). The grip beside
        // them keeps its least width.
        let fills = shape::tabs_fill() && !rows;
        let wide = |d: gpui::Div| d.when(fills, |d| d.flex_grow(1000.));
        let bar = self.bar.min_w_0().when(!rows, Styled::h_full);
        let bar = bar.when(fills, |d| d.flex_grow(1.).flex().flex_row());
        let area = area.when(fills, |d| d.flex_grow(1.));
        wide(div())
            .min_w_0()
            .when(!rows, Styled::h_full)
            .flex()
            .flex_row()
            .child(
                bar.when(first, |d| d.flex().flex_row())
                    .children(front)
                    .child(area),
            )
            .children(list)
            .children(room)
    }
}

/// A tab as the menu of its group's tabs shows it.
pub(super) struct Listed {
    pub(super) avatar: gpui::Div,
    /// What a screen reader says of it.
    pub(super) label: SharedString,
    pub(super) mark: Option<gpui::Div>,
}

impl Workspace {
    /// `tab_group::ListTabs`: opens the menu of the tabs of
    /// [`Self::group_of_tabs`], at the button that says how many are out of
    /// view where it is drawn.
    pub(super) fn list_tabs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(NodeView::TabGroup { panels, active, .. }) =
            self.layout.node(self.group_of_tabs())
        else {
            return;
        };
        let Some(panel) = panels.get(active).map(PanelId::raw) else {
            return;
        };
        let open = Open {
            on: Some(Subject::Tabs { panel }),
            at: None,
        };
        self.open_menu(&open, window, cx);
    }

    /// Whether the group whose tabs the tab keys choose among has several.
    pub(super) fn has_tabs_to_list(&self) -> bool {
        match self.layout.node(self.group_of_tabs()) {
            Some(NodeView::TabGroup { panels, .. }) => panels.len() > 1,
            _ => false,
        }
    }

    /// The name of `panel` in the menu of its group's tabs: its tab's, and
    /// its account's where the tabs are of more than one.
    pub(super) fn listed_title(&self, panel: PanelId, mixed: bool) -> String {
        if mixed {
            self.title_for(Reader::Eye, panel)
        } else {
            self.tab_title(panel)
        }
    }

    /// `panel` in the menu of its group's tabs, but for its name.
    pub(super) fn listed_tab(&self, panel: PanelId, mixed: bool) -> Listed {
        let marks = self.panel_marks(panel);
        let named = format!("menu-tab-{}", panel.raw());
        let avatar = self.tab_avatars(panel, mixed, self.tokens.overlay);
        Listed {
            // As wide as an avatar, so the names stand in line.
            avatar: avatar.unwrap_or_else(|| {
                let sign = self.tab_icon(&named, panel);
                sign.w(scaled(16.)).flex().justify_center()
            }),
            label: Self::with_marks(self.marked_title(panel), marks).into(),
            mark: self.tab_mark_of(&named, marks, self.panel_room(panel)),
        }
    }

    /// The button at the end of `group`'s tabs while the tabs of `hidden`
    /// are out of view: how many, and what is unread in them. It opens the
    /// menu of all tabs. `shown` is the panel the group shows. The `short`
    /// one says what is unread, or else the number alone.
    fn more_tabs(&self, group: NodeId, shown: u64, hidden: &[PanelId], short: bool) -> AnyElement {
        let t = &self.tokens;
        let name = node_name(group);
        let marks = self.group_marks(hidden);
        let mark = self.tab_mark_of(&format!("tabs-more-{shown}"), marks, None);
        let says = match hidden.len() {
            0 if short => String::new(),
            0 => "All tabs".to_owned(),
            count if short => count.to_string(),
            count => format!("{count} more"),
        };
        let label = match hidden.len() {
            0 => "List all tabs".to_owned(),
            1 => "1 more tab. List all tabs".to_owned(),
            count => format!("{count} more tabs. List all tabs"),
        };
        let open = Open {
            on: Some(Subject::Tabs { panel: shown }),
            at: None,
        };
        div()
            .id(SharedString::from(format!("tabs-{name}-more")))
            .role(Role::Button)
            .aria_label(Self::with_marks(label, marks))
            .debug_selector(|| format!("tabs-more-{shown}"))
            .pressable(format!("kyubi.group.{name}.more"), move |_, window, cx| {
                window.dispatch_action(Box::new(open.clone()), cx);
            })
            .key_tipped(self.badge_tip(
                Words::say("List all tabs"),
                Some(shown),
                Box::new(actions::ListTabs),
            ))
            .cursor_pointer()
            .flex_none()
            .w(scaled(if short { MORE_SHORT } else { MORE }))
            .h(scaled(TAB_BAR))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(scaled(5.))
            .border_l(OUTLINE)
            .border_color(t.divider)
            .text_size(scaled(11.5))
            .text_color(t.text_muted)
            .hover(|d| d.bg(t.bar_hover()).text_color(t.text))
            .children((!short || mark.is_none()).then(|| div().min_w_0().truncate().child(says)))
            .children(mark)
            .child(
                icon(Icon::ChevronDown, 11.)
                    .text_color(t.text_muted)
                    .debug_selector(|| format!("tabs-more-of-{}", hidden.len())),
            )
            .into_any_element()
    }
}
