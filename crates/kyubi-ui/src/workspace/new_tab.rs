// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The new-tab panel ([D104, D112](../../../../docs/architecture.md#decision-records)):
//! a filter over everything that opens in a tab, the rooms of every account
//! of the window and then the views no panel shows, opening what is chosen
//! in the panel's own place through the core's `open_in_place` (LT-57).
//! `workspace::NewTab` and the split keys (D105) make one. Its filter
//! answers the palette's keys (`Palette > Input`: `up` / `down`, `enter`,
//! `escape`), and the order for a query is the core's
//! `kyubi_core::keys::rank` over the case-folded names (KT-9 to KT-11), as
//! the palette's is. No room ID or alias is shown, labelled or snapshotted.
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

use super::{PanelKind, Workspace};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::actions;
use crate::palette::fold;
use crate::scroll::scrolled;
use crate::snapshot::{ModelSnap, NewTabEntrySnap};
use crate::theme::scaled;
use crate::views::ViewKind;

/// What the filter field says while it is empty.
const PLACEHOLDER: &str = "Open a room or a view";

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
    _subscription: Subscription,
}

impl NewTabs {
    /// Whether `context` is a new-tab panel's key.
    pub(super) fn is_new_tab(&self, context: u64) -> bool {
        self.keys.contains(&context)
    }

    /// The focus handle of panel `panel`'s filter, if it is a new-tab panel
    /// whose filter exists.
    pub(super) fn filter_handle(&self, panel: u64, cx: &gpui::App) -> Option<FocusHandle> {
        self.ui
            .get(&panel)
            .map(|ui| ui.input.read(cx).focus_handle(cx))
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
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    if let Some(ui) = this.new_tabs.ui.get(&panel) {
                        ui.selected.set(None);
                    }
                    cx.notify();
                },
            );
            self.new_tabs.ui.insert(
                panel,
                NewTabUi {
                    input,
                    selected: Cell::new(None),
                    _subscription: subscription,
                },
            );
        }
    }

    /// What a new-tab panel offers before any filter: every room of every
    /// live account, in the account's order, then each view no panel shows
    /// (D112: a view opened again would be a second one of it).
    fn offers(&self) -> Vec<Offer> {
        let rooms = self.live_accounts().into_iter().flat_map(|account| {
            self.accounts.get(account).map_or_default(|model| {
                model
                    .rooms
                    .iter()
                    .filter(|r| !r.space)
                    .map(|r| Offer::Room(account, r.room))
                    .collect::<Vec<_>>()
            })
        });
        let views = ViewKind::OFFERED
            .into_iter()
            .filter(|kind| self.layout.find(kind.key()).is_none())
            .map(Offer::View);
        rooms.chain(views).collect()
    }

    /// An offer's name: the room's name, which is no Matrix
    /// identifier, or the view's title.
    fn offer_name(&self, offer: Offer) -> String {
        match offer {
            Offer::Room(account, room) => {
                let name = self
                    .accounts
                    .get(account)
                    .map_or_default(|a| a.room_name(room));
                if name.is_empty() {
                    "Unnamed room".to_owned()
                } else {
                    name
                }
            }
            Offer::View(kind) => kind.title().to_owned(),
        }
    }

    /// What panel `panel` lists for its query, in the core's order.
    fn ranked(&self, panel: u64, cx: &gpui::App) -> Vec<Offer> {
        let offers = self.offers();
        let query = self
            .new_tabs
            .ui
            .get(&panel)
            .map_or_default(|ui| fold(&ui.input.read(cx).value()));
        // The account's label goes in too, so a filter can name the account.
        let folded: Vec<Vec<u32>> = offers
            .iter()
            .map(|offer| {
                let account = match offer {
                    Offer::Room(a, _) => self.accounts.get(*a).map(|m| m.label.clone()),
                    Offer::View(_) => None,
                };
                let name = self.offer_name(*offer);
                fold(&account.map_or_else(|| name.clone(), |a| format!("{name} {a}")))
            })
            .collect();
        kyubi_core::keys::rank(&query, &folded)
            .into_iter()
            .filter_map(|i| offers.get(i).copied())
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
            ui.selected.set(offers.get(next).copied());
        }
        cx.notify();
    }

    /// `palette::Close` in a new-tab panel's filter: clears the filter.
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
        let made = self.edited(window, cx, |l| l.open_in_place(panel, facts));
        if made.is_some() {
            if let Offer::Room(account, room) = offer {
                self.ask_timeline(account, room, cx);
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
            ui.selected.set(Some(offer));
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
        let offers = self.ranked(p, cx);
        let count = offers.len();
        // What is drawn as selected is what enter opens.
        if ui.selected.get().is_none() {
            ui.selected.set(offers.first().copied());
        }
        let selected = self.selected(p, &offers);
        let workspace = cx.entity().downgrade();
        let rows: Vec<AnyElement> = offers
            .iter()
            .enumerate()
            .map(|(row, &offer)| {
                let name = self.offer_name(offer);
                let is_selected = selected == Some(row);
                let (kind, label, item, marker) = match offer {
                    Offer::Room(account, room) => {
                        let model = self.accounts.get(account);
                        let tree = model.map_or_default(|m| m.name(Reader::Tree));
                        let marker = model.map(|m| {
                            let text = Self::marker_text(Reader::Eye, m);
                            self.marker(account, &text, false, m.drawn_id().as_slice())
                        });
                        (
                            "room",
                            format!("{name}, room, as {tree}"),
                            format!("room.{}.{}", account + 1, room.0),
                            marker,
                        )
                    }
                    Offer::View(kind) => (
                        "view",
                        format!("{name}, view"),
                        format!("view.{}", kind.name()),
                        None,
                    ),
                };
                div()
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
                    .gap_2()
                    .px_2()
                    .py(scaled(3.))
                    .rounded_sm()
                    .cursor_pointer()
                    .when(is_selected, |d| d.bg(t.selection))
                    .when(!is_selected, |d| d.hover(|d| d.bg(t.hover)))
                    .child(div().w(scaled(40.)).text_color(t.text_muted).child(kind))
                    // The name gives way in a narrow panel, so the marker
                    // stays inside its row (B71).
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(t.text)
                            .child(crate::emoji::text(name)),
                    )
                    .children(marker.map(gpui::Styled::flex_none))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            div()
                .id(SharedString::from(format!("new-tab-{p}-empty")))
                .role(Role::Paragraph)
                .aria_label("Nothing matches")
                .text_color(t.text_muted)
                .child("Nothing matches")
        });
        div()
            .id(SharedString::from(format!("new-tab-{p}")))
            .key_context("Palette mode=new_tab")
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
            .gap_2()
            .size_full()
            .min_h_0()
            .child(div().h(scaled(32.)).child(Input::new(&ui.input)))
            .child(
                scrolled(
                    format!("new-tab-{p}-scroll"),
                    div().flex_1().min_h_0(),
                    div()
                        .id(SharedString::from(format!("new-tab-{p}-entries")))
                        .role(Role::ListBox)
                        .aria_label("What opens here")
                        .accessibility_id(format!("kyubi.panel.new_tab.{p}.entries"))
                        .flex()
                        .flex_col()
                        .children(rows)
                        .children(empty),
                )
                .follow(selected),
            )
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
