// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The new-tab panel ([D104, D112](../../../../docs/architecture.md#decision-records)):
//! a filter over everything that opens in a tab, the rooms of every account
//! of the window and then the views no panel shows, opening what is chosen
//! in the panel's own place through the core's `open_in_place` (LT-57).
//! `workspace::NewTab` and the split keys (D105) make one. Its filter
//! answers the palette's keys (`Palette > Input`: `up` / `down`, `enter`,
//! `escape`), and what it lists for a query, and in which order, is the
//! quick switcher's (`switcher.rs`, D370). No room ID or alias is shown, labelled or snapshotted.
//!
//! Each new-tab panel is made with a context key of its own, so that an
//! open never finds one by its key (LT-19) and `find` tells which views are
//! shown. The keys stay known for the session, so a new-tab panel that undo
//! or `workspace::ReopenClosed` brings back is still one.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable as _, IntoElement, ParentElement, Role,
    SharedString, Styled, Subscription, Window, div, prelude::*,
};
use gpui_base::input::{Input, InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{ContextKey, NodeView, OpenKind, PanelFacts, PanelId, Region};
use kyubi_matrix::account::rows::RoomKey;

use super::page_turns::AskedBy;
use super::switcher::{Destination, Places, room_title};
use super::{CLEAR_FILTER, PanelKind, Workspace};
use crate::a11y::{self, Pressable as _};
use crate::actions;
use crate::assets::{Icon, icon};
use crate::live_region;
use crate::scroll::scrolled;
use crate::snapshot::{ModelSnap, NewTabEntrySnap};
use crate::theme::{RADIUS_CONTROL, scaled, spaced};
use crate::views::ViewKind;

/// What the filter field says while it is empty.
const PLACEHOLDER: &str = "Open a room or a view";

/// The widest its field and list are drawn, in design pixels: across a wide
/// window a room's name and its account would be too far apart to read as
/// one row.
const WIDTH: f32 = 720.;

/// One thing a new-tab panel offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Offer {
    /// The timeline of (account, room): the account's index in
    /// `Workspace::accounts` and the room's key.
    Room(usize, RoomKey),
    /// A view that opens in a tab.
    View(ViewKind),
}

/// The window's new-tab panels.
#[derive(Default)]
pub(super) struct NewTabs {
    /// The context keys new-tab panels were made with, this session.
    keys: HashSet<u64>,
    /// Each live new-tab panel's filter and selection, by `PanelId`.
    ui: HashMap<u64, NewTabUi>,
}

/// One new-tab panel's filter and selection.
struct NewTabUi {
    input: Entity<InputState>,
    /// The selected entry, by what it is, not by its row, so that a
    /// list that moves between a frame and a key or a press (a room's new
    /// message moves it) cannot open another entry. None until the list
    /// is first drawn, which selects its first entry, and after the
    /// filter changes. A `Cell`, since drawing sets it.
    selected: Cell<Option<Offer>>,
    /// Whether [`Self::selected`] is the first entry only because nobody
    /// chose one. Rooms that come after the views were drawn then take the
    /// selection: a window's first list has none.
    untouched: Cell<bool>,
    /// The list, which has the keys once `escape` left the filter in the
    /// `vim` preset (D567), so that its keys work here as in any list.
    list: FocusHandle,
    /// Whether the list has them, or gets them with the panel.
    in_list: bool,
    _subscription: Subscription,
}

impl NewTabUi {
    /// Selects `offer`, as the user chose it.
    fn choose(&self, offer: Option<Offer>) {
        self.selected.set(offer);
        self.untouched.set(false);
    }

    /// Selects the first of `offers`, the list about to be drawn, where the
    /// user has chosen none: what is drawn as selected is what enter opens.
    fn settle(&self, offers: &[(usize, Offer)]) {
        let first = offers.first().map(|(_, offer)| *offer);
        let rooms_came = self.untouched.get()
            && matches!(self.selected.get(), Some(Offer::View(_)))
            && matches!(first, Some(Offer::Room(..)));
        if self.selected.get().is_none() || rooms_came {
            self.selected.set(first);
            self.untouched.set(true);
        }
    }
}

impl NewTabs {
    /// Whether `context` is a new-tab panel's key.
    pub(super) fn is_new_tab(&self, context: u64) -> bool {
        self.keys.contains(&context)
    }

    /// What has the keys in panel `panel`, if it is a new-tab panel whose
    /// filter exists: the filter, or the list it was left for.
    pub(super) fn keys_handle(&self, panel: u64, cx: &gpui::App) -> Option<FocusHandle> {
        self.ui.get(&panel).map(|ui| {
            if ui.in_list {
                ui.list.clone()
            } else {
                ui.input.read(cx).focus_handle(cx)
            }
        })
    }

    /// Whether panel `panel`'s list has the keys.
    pub(super) fn list_has_keys(&self, panel: u64, window: &Window) -> bool {
        self.ui
            .get(&panel)
            .is_some_and(|ui| ui.list.is_focused(window))
    }

    /// Drops every filter kept by panel number, for a newly loaded
    /// workspace that reuses the numbers (`Workspace::forget_panels`). The
    /// context keys stay known.
    pub(super) fn forget_panels(&mut self) {
        self.ui.clear();
    }
}

impl Workspace {
    /// The facts of a new new-tab panel, with a context key of its own.
    pub(super) fn new_tab_facts(&mut self) -> PanelFacts {
        let key = self.next_context;
        self.next_context += 1;
        self.new_tabs.keys.insert(key);
        PanelFacts {
            context: ContextKey::new(key),
            ..ViewKind::NewTab.facts()
        }
    }

    /// `workspace::NewTab` (D104, D112): a new-tab panel after the focused
    /// group's active tab when that group is in the centre, in place of a
    /// start panel there (WF-10); from a dock, where an open from the
    /// focused panel lands (D17), so that what it opens stays out of the
    /// docks unless a link sends it there (LT-16).
    pub(super) fn open_new_tab(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let facts = self.new_tab_facts();
        let group = self.layout.focus();
        let from = self.layout.focused_panel();
        let centre = self.layout.region_of(group) == Some(Region::Centre);
        let after = match self.layout.node(group) {
            Some(NodeView::TabGroup { active, .. }) => active + 1,
            _ => 0,
        };
        if centre {
            self.edit(window, cx, |l| l.insert(facts, group, after));
        } else {
            self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        }
    }

    /// Makes the filter of every new-tab panel that has none, and drops
    /// those of panels that are gone. `sync_focus` runs it, so every edit
    /// that makes or brings back a new-tab panel gives its filter focus.
    pub(super) fn reconcile_new_tabs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panels: Vec<PanelId> = self
            .layout
            .panels()
            .into_iter()
            .filter(|p| self.panel_kind(*p) == PanelKind::View(ViewKind::NewTab))
            .collect();
        let live: Vec<u64> = panels.iter().map(PanelId::raw).collect();
        self.new_tabs.ui.retain(|raw, _| live.contains(raw));
        for panel in live {
            if self.new_tabs.ui.contains_key(&panel) {
                continue;
            }
            let id = format!("kyubi.panel.new_tab.{panel}.filter");
            let input = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(PLACEHOLDER);
                state.set_accessibility(
                    InputAccessibility::new(Some(Role::TextInput))
                        .with_label(Some("Filter what opens here".into()))
                        .with_placeholder(Some(PLACEHOLDER.into()))
                        .with_accessibility_id(Some(id.into())),
                );
                state
            });
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |this: &mut Self, _, event: &InputEvent, _, cx| {
                    let Some(ui) = this.new_tabs.ui.get_mut(&panel) else {
                        return;
                    };
                    match event {
                        InputEvent::Change => ui.selected.set(None),
                        InputEvent::Focus => ui.in_list = false,
                        _ => return,
                    }
                    cx.notify();
                },
            );
            self.new_tabs.ui.insert(
                panel,
                NewTabUi {
                    input,
                    selected: Cell::new(None),
                    untouched: Cell::new(true),
                    list: cx.focus_handle(),
                    in_list: false,
                    _subscription: subscription,
                },
            );
        }
    }

    /// An offer's name: the room's name, which is no Matrix
    /// identifier, or the view's title.
    fn offer_name(&self, offer: Offer) -> String {
        match offer {
            Offer::Room(account, room) => room_title(
                &self
                    .accounts
                    .get(account)
                    .map_or_default(|a| a.room_name(room)),
            ),
            Offer::View(kind) => kind.title().to_owned(),
        }
    }

    /// What panel `panel` lists for its query: the quick switcher's list
    /// for it, in its order, without the spaces and the open panels, which
    /// do not open in a tab's place (D112, D370). A view opened again would
    /// be a second one of it, so only those no panel shows are offered.
    fn ranked(&self, panel: u64, cx: &gpui::App) -> Vec<Offer> {
        let listed = self.listed(&self.places(), panel, cx);
        listed.into_iter().map(|(_, offer)| offer).collect()
    }

    /// [`Self::ranked`] out of `places`, each offer with its index there.
    fn listed(&self, places: &Places, panel: u64, cx: &gpui::App) -> Vec<(usize, Offer)> {
        let query = self
            .new_tabs
            .ui
            .get(&panel)
            .map_or_default(|ui| ui.input.read(cx).value().to_string());
        places
            .order(&query)
            .into_iter()
            .filter_map(|index| match places.get(index)? {
                Destination::Room(account, room) => Some((index, Offer::Room(account, room))),
                Destination::View(kind) => Some((index, Offer::View(kind))),
                Destination::Space(..) | Destination::Panel(_) => None,
            })
            .collect()
    }

    /// The selected entry's row in `offers`, `panel`'s list as ranked now:
    /// the first row before one is selected, and none when the selected
    /// entry is no longer listed.
    fn selected(&self, panel: u64, offers: &[Offer]) -> Option<usize> {
        match self.new_tabs.ui.get(&panel)?.selected.get() {
            Some(chosen) => offers.iter().position(|o| *o == chosen),
            None => (!offers.is_empty()).then_some(0),
        }
    }

    /// `palette::SelectNext` / `SelectPrev` in a new-tab panel's filter.
    pub(super) fn new_tab_step(&mut self, panel: u64, forward: bool, cx: &mut Context<'_, Self>) {
        let offers = self.ranked(panel, cx);
        let count = offers.len();
        if count == 0 {
            return;
        }
        // From the top when the selected entry is gone.
        let at = self.selected(panel, &offers).unwrap_or(0);
        let next = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        if let Some(ui) = self.new_tabs.ui.get(&panel) {
            ui.choose(offers.get(next).copied());
        }
        cx.notify();
    }

    /// `palette::Close` in a new-tab panel's filter: clears the filter, and
    /// in the `vim` preset leaves it for the list, as `escape` leaves every
    /// field there.
    pub(super) fn new_tab_clear(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.new_tabs.ui.get(&panel) {
            ui.input
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        if Self::has_modes(cx) {
            self.new_tab_keys(panel, true, window, cx);
        }
        cx.notify();
    }

    /// Gives the keys to panel `panel`'s list, or to its filter.
    pub(super) fn new_tab_keys(
        &mut self,
        panel: u64,
        in_list: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.new_tabs.ui.get_mut(&panel) {
            ui.in_list = in_list;
        }
        if let Some(handle) = self.new_tabs.keys_handle(panel, cx) {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// `palette::Confirm` in a new-tab panel's filter, or a press on an
    /// entry: opens the selected entry in the panel's place (LT-57), and
    /// asks that one account's actor, and no other, for a room (D11).
    pub(super) fn new_tab_choose(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let offers = self.ranked(panel.raw(), cx);
        let Some(offer) = self
            .selected(panel.raw(), &offers)
            .and_then(|i| offers.get(i).copied())
        else {
            let selected = self
                .new_tabs
                .ui
                .get(&panel.raw())
                .and_then(|ui| ui.selected.get());
            self.status = Some(if selected.is_some() {
                "Refused: that entry is no longer listed".into()
            } else {
                "Refused: nothing matches".into()
            });
            cx.notify();
            return;
        };
        let facts = match offer {
            Offer::Room(account, room) => {
                let Some(facts) = self.room_facts(account, room) else {
                    cx.notify();
                    return;
                };
                facts
            }
            Offer::View(kind) => kind.facts(),
        };
        let made = self.edited_in_place(panel, window, cx, |l| l.open_in_place(panel, facts));
        if made.is_some() {
            if let Offer::Room(account, room) = offer {
                self.ask_timeline_by(account, room, AskedBy::Press, cx);
            }
            // A settings editor's state exists from its opening, as
            // `open_settings` makes it.
            self.reconcile_composers(window, cx);
            self.sync_focus(window, cx);
        }
    }

    /// Selects `offer` in `panel`'s list and opens it: what a press or the
    /// accessibility Click on an entry does, as `enter` would. The entry
    /// is named by what it is, so a list that moved since it was drawn
    /// opens what was pressed or refuses.
    fn new_tab_pick(
        &mut self,
        panel: PanelId,
        offer: Offer,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.new_tabs.ui.get(&panel.raw()) {
            ui.choose(Some(offer));
        }
        self.new_tab_choose(panel, window, cx);
    }

    /// The new-tab panel's view model (D25): its filter, what it lists and
    /// which entry is selected. Rooms are named by account position and
    /// interned key, never by a Matrix identifier.
    pub(super) fn new_tab_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        let ui = self.new_tabs.ui.get(&panel.raw())?;
        let offers = self.ranked(panel.raw(), cx);
        let selected = self.selected(panel.raw(), &offers);
        Some(ModelSnap::NewTab {
            filter: ui.input.read(cx).value().to_string(),
            entries: offers
                .iter()
                .map(|offer| match *offer {
                    Offer::Room(account, room) => NewTabEntrySnap {
                        view: "timeline",
                        account: Some(account + 1),
                        room: Some(room.0),
                        name: self.offer_name(*offer),
                    },
                    Offer::View(kind) => NewTabEntrySnap {
                        view: kind.name(),
                        account: None,
                        room: None,
                        name: self.offer_name(*offer),
                    },
                })
                .collect(),
            selected,
        })
    }

    /// The new-tab panel's body: its filter and its list.
    pub(super) fn render_new_tab(&self, panel: PanelId, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let p = panel.raw();
        let Some(ui) = self.new_tabs.ui.get(&p) else {
            return div().into_any_element();
        };
        let places = self.places();
        let listed = self.listed(&places, p, cx);
        ui.settle(&listed);
        let offers: Vec<Offer> = listed.iter().map(|(_, offer)| *offer).collect();
        let count = offers.len();
        let selected = self.selected(p, &offers);
        let workspace = cx.entity().downgrade();
        let mut spoken = None;
        let rows: Vec<AnyElement> = listed
            .iter()
            .enumerate()
            .filter_map(|(row, &(index, offer))| {
                let (to, title) = (places.get(index)?, places.title(index)?);
                let is_selected = selected == Some(row);
                let label = self.place_label(to, title);
                let item = match offer {
                    Offer::Room(account, room) => format!("room.{}.{}", account + 1, room.0),
                    Offer::View(kind) => format!("view.{}", kind.name()),
                };
                if is_selected {
                    spoken = Some(label.clone());
                }
                let drawn = div()
                    .id(SharedString::from(format!("new-tab-{p}-{item}")))
                    .role(Role::ListBoxOption)
                    .aria_label(label)
                    .aria_selected(is_selected)
                    .aria_position_in_set(row + 1)
                    .aria_size_of_set(count)
                    .pressable(
                        format!("kyubi.panel.new_tab.{p}.item.{item}"),
                        cx.listener(move |this, _, window, cx| {
                            this.new_tab_pick(panel, offer, window, cx);
                        }),
                    )
                    // The accessibility Click chooses it as enter does,
                    // without hit-testing the last frame (as the palette's
                    // entries do).
                    .on_a11y_action(gpui::AccessibleAction::Click, {
                        let workspace = workspace.clone();
                        move |_, window, cx| {
                            let _gone = workspace.update(cx, |this, cx| {
                                this.new_tab_pick(panel, offer, window, cx);
                            });
                        }
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .max_w(scaled(WIDTH))
                    .h(scaled(28.))
                    .px(scaled(9.))
                    .rounded(RADIUS_CONTROL)
                    .cursor_pointer()
                    .when(is_selected, |d| d.bg(t.selection))
                    .when(!is_selected, |d| d.hover(|d| d.bg(t.hover)))
                    // The quick switcher's row: its name gives way in a
                    // narrow panel, so the marker stays inside it (B71).
                    .child(self.render_place(&places, to, title));
                Some(drawn.into_any_element())
            })
            .collect();
        // The keys stay in the field, so what they chose is spoken here.
        let chosen = live_region::selection(
            "kyubi.panel.new_tab.selection",
            spoken.as_deref(),
            selected.unwrap_or_default(),
            count,
        )
        .map(|region| region.typing_in(ui.input.read(cx).focus_handle(cx)));
        let empty = rows.is_empty().then(|| {
            div()
                .id(SharedString::from(format!("new-tab-{p}-empty")))
                .role(Role::Paragraph)
                .aria_label("Nothing matches")
                .w_full()
                .max_w(scaled(WIDTH))
                .px(scaled(9.))
                .py(spaced(6.))
                .text_color(t.text_muted)
                .child("Nothing matches")
        });
        let show_all = empty.is_some().then(|| {
            div().px(scaled(9.)).flex().child(self.text_button(
                p,
                format!("kyubi.panel.new_tab.{p}.show_all"),
                CLEAR_FILTER,
                false,
                Box::new(actions::palette::Close),
            ))
        });
        let field = div()
            .relative()
            .child(a11y::field_border(&ui.input, t))
            .flex_none()
            .h(scaled(34.))
            .px(scaled(9.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .rounded(RADIUS_CONTROL)
            .child(icon(Icon::Search, 14.).text_color(t.text_muted))
            .child(div().flex_1().min_w_0().child(Input::new(&ui.input)))
            .children(self.clear_button(
                p,
                format!("kyubi.panel.new_tab.{p}.filter.clear"),
                CLEAR_FILTER,
                &ui.input,
                Box::new(actions::palette::Close),
                cx,
            ));
        let list = scrolled(
            format!("new-tab-{p}-scroll"),
            div().flex_1().min_h_0(),
            div()
                .id(SharedString::from(format!("new-tab-{p}-entries")))
                .role(Role::ListBox)
                .aria_label("What opens here")
                .accessibility_id(format!("kyubi.panel.new_tab.{p}.entries"))
                .flex()
                .flex_col()
                // The rows stand under the field and the list's scroll bar
                // at the panel's edge.
                .items_center()
                .children(rows)
                .children(empty),
        )
        .past_inset()
        .follow(selected);
        div()
            .id(SharedString::from(format!("new-tab-{p}")))
            .key_context("Palette mode=new_tab")
            .track_focus(&ui.list)
            .on_action(
                cx.listener(move |this, _: &actions::palette::FocusFilter, w, cx| {
                    this.new_tab_keys(p, false, w, cx);
                }),
            )
            .on_action(
                cx.listener(move |this, _: &actions::palette::SelectNext, _, cx| {
                    this.new_tab_step(p, true, cx);
                }),
            )
            .on_action(
                cx.listener(move |this, _: &actions::palette::SelectPrev, _, cx| {
                    this.new_tab_step(p, false, cx);
                }),
            )
            .on_action(
                cx.listener(move |this, _: &actions::palette::Confirm, w, cx| {
                    this.new_tab_choose(panel, w, cx);
                }),
            )
            .on_action(
                cx.listener(move |this, _: &actions::palette::Close, w, cx| {
                    this.new_tab_clear(p, w, cx);
                }),
            )
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .size_full()
            .min_h_0()
            .child(
                div().flex_none().flex().flex_col().items_center().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(scaled(8.))
                        .w_full()
                        .max_w(scaled(WIDTH))
                        .child(field)
                        .children(show_all),
                ),
            )
            .child(list)
            .children(chosen)
            .into_any_element()
    }
}

#[cfg(test)]
impl NewTabs {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("NewTabs.ui", self.ui.keys().copied().collect())]
    }
}
