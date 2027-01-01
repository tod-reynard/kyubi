// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ticking the messages of a timeline panel, to act on several
//! (D1010, D1011;
//! [ui-and-keyboard.md, Selecting several](../../../../docs/ui-and-keyboard.md#selecting-several)).
//!
//! What a click, a key and a new batch of rows tick is the core's
//! (`kyubi_core::ticks`), over the rows the selection may rest on (KS-35).
//! A deleted message is none of them, so it loses its tick. The box in a
//! row's margin and the bar are `tick.rs`'s; what the bar and a menu do to
//! the ticked messages is in `several_messages.rs`.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{Action, AnyElement, App, ClickEvent, Context, Window, container_query, div};
use gpui_base::TextSelection;
use kyubi_core::key_pool::selectable;
use kyubi_core::navigator::Step;
use kyubi_core::ticks::{Counts, MenuBy, Step as TickStep, Takes, Ticks};
use kyubi_core::timeline_list::{ListRow, Move, move_selection};
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};

use super::page_turns::AskedBy;
use super::several_messages::{MessageAct, Offer};
use super::tick::{RowTick, TickBar, TickPlace};
use super::timeline_list::screen_of;
use super::timeline_view::HEADER;
use super::{PanelId, PanelKind, Workspace, move_in};
use crate::actions::ActivatePanel;
use crate::theme::scaled;

/// The actions that tick messages.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        timeline,
        [
            /// Tick the selected message, or take its tick off. The acts on
            /// messages then take all the ticked ones.
            Mark,
            /// Tick the selected message and the next one, and go there.
            MarkNext,
            /// Tick the selected message and the previous one, and go there.
            MarkPrev,
            /// Tick every message loaded, or take the ticks off when all
            /// have one.
            MarkAll,
            /// Take every tick off the messages.
            ClearMarks,
        ]
    );

    /// Tick a message of the focused timeline by its interned key, or take
    /// the tick off: what a click on its box does, and one on its row with
    /// `ctrl` (`cmd` on macOS).
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = timeline)]
    pub struct MarkMessage {
        /// The row's interned key.
        pub row: u64,
    }

    /// Tick every message from the selected one of the focused timeline to
    /// the one of this interned key: what a click with `shift` does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = timeline)]
    pub struct MarkTo {
        /// The row's interned key.
        pub row: u64,
    }

    /// Has the actions dispatched right after it take this message of the
    /// focused panel alone, whatever is ticked: what a button drawn on a
    /// message dispatches first.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = timeline)]
    pub struct RowAlone {
        /// The row's interned key.
        pub row: u64,
    }
}

/// How wide the margin left of a message is, in design pixels.
pub(super) const MESSAGE_MARGIN: f32 = 18.;

/// What "More" takes on the bar, and what stands between two buttons.
const MORE: f32 = 26.;
const GAP: f32 = 5.;

/// About how wide a button with `label` is, in design pixels, rather more
/// than less: its text at 12.5, and what is around it.
fn about_width(label: &str) -> f32 {
    label.chars().fold(26., |width, _| width + 6.5)
}

/// The ticked messages of one timeline panel.
pub(super) struct MessageTicks {
    ticks: Ticks,
    /// The keys of the rows the last change of the ticks read, by which the
    /// row an open range starts at is found in a new batch.
    rows: Vec<u64>,
    /// What the bar says and offers, worked out once for each change; none
    /// while nothing is ticked.
    bar: Option<Bar>,
}

struct Bar {
    counts: Counts,
    offers: Vec<Offer>,
}

impl Default for MessageTicks {
    fn default() -> Self {
        Self {
            ticks: Ticks::new(),
            rows: Vec::new(),
            bar: None,
        }
    }
}

/// What an act of a timeline panel is about.
pub(super) enum Taken {
    /// The selected message alone, or none where none is.
    Selected,
    /// These, which are ticked, in the room's order.
    Ticked(Vec<TimelineRow>),
    /// Nothing: whatever was ticked is gone, and the user has not chosen
    /// again.
    Nothing,
}

/// Dispatches `all` in panel `panel`, one after the other, as acts on
/// message `row` alone, whatever is ticked: for what is drawn on a message.
pub(super) fn dispatch_alone(
    panel: u64,
    row: u64,
    all: Vec<Box<dyn Action>>,
    window: &mut Window,
    cx: &mut App,
) {
    // Actions are dispatched once the event is over, in their order, and so
    // is this.
    let act_alone = |alone, window: &mut Window, cx: &mut App| {
        window.defer(cx, move |window, cx| {
            if let Ok(workspace) = super::threads::workspace_of(window, cx) {
                workspace.update(cx, |this, _| this.act_alone(alone));
            }
        });
    };
    window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
    act_alone(Some((panel, row)), window, cx);
    for action in all {
        window.dispatch_action(action, cx);
    }
    act_alone(None, window, cx);
}

/// A click that does [`dispatch_alone`], and nothing of the row under it.
pub(super) fn click_alone(
    panel: u64,
    row: u64,
    all: Vec<Box<dyn Action>>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        cx.stop_propagation();
        let all = all.iter().map(|action| action.boxed_clone()).collect();
        dispatch_alone(panel, row, all, window, cx);
    }
}

/// A click on message `row` of timeline panel `panel`: `select`, or with
/// `ctrl` (`cmd` on macOS) its box, or with `shift` all up to it. A `shift`
/// click extends a selection of text (D207) while no message is ticked,
/// which `any` says.
pub(super) fn click_row(
    (panel, row): (u64, u64),
    any: bool,
    select: Box<dyn Action>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let held = event.modifiers();
        let act: Box<dyn Action> =
            if held.shift && (any || !TextSelection::has_selection(window, cx)) {
                TextSelection::clear(window, cx);
                Box::new(actions::MarkTo { row })
            } else if held.secondary(cx) {
                Box::new(actions::MarkMessage { row })
            } else {
                select.boxed_clone()
            };
        window.dispatch_action(Box::new(ActivatePanel { panel }), cx);
        window.dispatch_action(act, cx);
    }
}

/// The place of the row of this key among `rows`.
fn place(rows: &[u64], key: u64) -> Option<usize> {
    rows.iter().position(|row| *row == key)
}

/// The keys of the rows that can be ticked, in the room's order.
fn tickable(list: &[ListRow]) -> Vec<u64> {
    let rows = list.iter().filter(|row| selectable(row.kind));
    rows.map(|row| row.key).collect()
}

/// `ticks` after a batch gave rows new keys, by the old key the new.
fn carried(ticks: &Ticks, rows: &[u64], carried: &HashMap<u64, u64>) -> Ticks {
    let renamed = rows
        .iter()
        .map(|old| (old, carried.get(old).unwrap_or(old)));
    let new: Vec<u64> = renamed
        .filter(|(old, _)| ticks.is_ticked(**old))
        .map(|(_, new)| *new)
        .collect();
    let mut moved = Ticks::new();
    let _selected = moved.step(&new, None, TickStep::All);
    moved
}

impl Workspace {
    /// The rows of timeline panel `panel` that can be ticked, and the place
    /// of the selected one.
    fn message_places(&self, panel: u64, list: &[ListRow]) -> (Vec<u64>, Option<usize>) {
        let rows = tickable(list);
        let selected = self.timeline_ui.get(&panel).and_then(|ui| ui.selected);
        let at = selected.and_then(|key| place(&rows, key.0));
        (rows, at)
    }

    /// What `panel` shows, if it is a timeline.
    pub(super) fn timeline_of(&self, panel: u64) -> Option<(PanelId, usize, RoomKey)> {
        let panel = self.panel_numbered(panel)?;
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => Some((panel, account, room)),
            _ => None,
        }
    }

    /// Has the core tick the focused timeline's messages by the step that
    /// `step` makes of its rows and the selected place.
    fn tick_messages(
        &mut self,
        cx: &mut Context<'_, Self>,
        step: impl FnOnce(&[u64], Option<usize>) -> Option<TickStep>,
    ) {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return self.refuse("Refused: go to a room first", cx);
        };
        let list = self.list_rows(account, room, cx);
        let (rows, at) = self.message_places(panel, &list);
        let Some(step) = step(&rows, at) else {
            return self.refuse("Refused: select a message first", cx);
        };
        let ticks = &mut self.timeline_ui.entry(panel).or_default().ticks;
        let next = ticks.ticks.step(&rows, at, step);
        ticks.rows = rows;
        let next = next.and_then(|at| ticks.rows.get(at)).copied();
        // The next menu offers the acts on senders by it.
        if self.rights_of(account, room).is_none() {
            self.read_rights(account, room, cx);
        }
        // The ticked messages are what follows acts on, and no more an entry
        // of the pinned list that was selected before.
        if !matches!(step, TickStep::Clear) {
            self.leave_pinned(self.layout.focused_panel());
        }
        if let Some(key) = next
            && !matches!(step, TickStep::All | TickStep::Clear)
        {
            let focused = self.layout.focused_panel();
            let _listed = self.show_key(focused, RowKey(key), AskedBy::Press, cx);
        }
        self.status = None;
        self.count_messages(panel);
        self.data_revision += 1;
        cx.notify();
    }

    /// `timeline::Mark` and the other steps of the keys and the mouse.
    pub(super) fn mark_messages(&mut self, by: Marks, cx: &mut Context<'_, Self>) {
        match by {
            Marks::Selected => self.tick_messages(cx, |_, at| at.map(TickStep::Tick)),
            Marks::One(row) => {
                self.tick_messages(cx, |rows, _| place(rows, row).map(TickStep::Tick));
            }
            Marks::To(row) => {
                self.tick_messages(cx, |rows, _| place(rows, row).map(TickStep::Draw));
            }
            Marks::All => self.tick_messages(cx, |_, _| Some(TickStep::All)),
            Marks::None => self.tick_messages(cx, |_, _| Some(TickStep::Clear)),
            Marks::Next | Marks::Prev => {
                let next = matches!(by, Marks::Next);
                // Where no message is selected the step begins where `j` and
                // `k` do, on screen.
                let first = self.first_marked(next, cx);
                self.tick_messages(cx, |rows, at| {
                    let step = if next { Step::Next } else { Step::Prev };
                    let to = match at {
                        Some(_) => move_in(at, rows.len(), step),
                        None => first.and_then(|key| place(rows, key)),
                    };
                    to.map(TickStep::Draw)
                });
            }
        }
    }

    /// The key of the row that `j` or `k` would select in the focused
    /// timeline from none.
    fn first_marked(&self, next: bool, cx: &App) -> Option<u64> {
        let (panel, account, room) = self.focused_timeline()?;
        let list = self.list_rows(account, room, cx);
        let screen = screen_of(self.lists.on_screen(panel)?);
        let step = if next { Move::Next } else { Move::Prev };
        let to = move_selection(&list, None, screen, step)?;
        list.get(to.place).map(|row| row.key)
    }

    /// The selection of timeline panel `panel` went elsewhere by another way
    /// than a tick: an open range is over, and the user has chosen again.
    pub(super) fn message_chosen(&mut self, panel: u64, list: &[ListRow]) {
        let (rows, at) = self.message_places(panel, list);
        let Some(ui) = self.timeline_ui.get_mut(&panel) else {
            return;
        };
        let ticks = &mut ui.ticks.ticks;
        if (ticks.range_start().is_some() || ticks.is_lost())
            && let Some(at) = at
        {
            let _same = ticks.step(&rows, Some(at), TickStep::Move(at));
            ui.ticks.rows = rows;
        }
    }

    /// Panel `panel` shows the rows `list` now, some of which have new keys,
    /// by the old key: what is gone is ticked no more.
    pub(super) fn relist_messages(
        &mut self,
        panel: u64,
        list: &[ListRow],
        new_keys: &HashMap<u64, u64>,
    ) {
        let Some(ui) = self.timeline_ui.get_mut(&panel) else {
            return;
        };
        let held = &mut ui.ticks;
        if !held.ticks.any() {
            return;
        }
        let rows = tickable(list);
        let start = held.ticks.range_start();
        let start = start.and_then(|at| held.rows.get(at)).copied();
        if held.rows.iter().any(|key| new_keys.contains_key(key)) {
            held.ticks = carried(&held.ticks, &held.rows, new_keys);
        }
        let start = start.and_then(|key| place(&rows, *new_keys.get(&key).unwrap_or(&key)));
        held.ticks.relist(&rows, start);
        held.rows = rows;
        self.count_messages(panel);
    }

    /// Works out what the bar of timeline panel `panel` says and offers.
    pub(super) fn count_messages(&mut self, panel: u64) {
        let bar = self.timeline_of(panel).and_then(|(_, account, room)| {
            let held = &self.timeline_ui.get(&panel)?.ticks;
            held.ticks.any().then(|| Bar {
                counts: held.ticks.counts(&held.rows),
                offers: self.message_offers((account, room), &self.ticked_messages(panel)),
            })
        });
        if let Some(ui) = self.timeline_ui.get_mut(&panel) {
            ui.ticks.bar = bar;
        }
    }

    /// What the account may do in `room` became known: the bars that offer
    /// acts on senders.
    pub(super) fn count_messages_in(&mut self, account: usize, room: RoomKey) {
        for panel in self.panels_of(account, room) {
            self.count_messages(panel);
        }
    }

    /// Whether `act` would take any of the ticked messages of the focused
    /// timeline, for the palette.
    pub(super) fn offers_ticked(&self, act: MessageAct) -> bool {
        let focused = self.layout.focused_panel().raw();
        self.several_offered(focused)
            .is_some_and(|offers| offers.iter().any(|offer| offer.act == act))
    }

    /// The ticked messages of timeline panel `panel`, in the room's order.
    fn ticked_messages(&self, panel: u64) -> Vec<&TimelineRow> {
        let found = || {
            let (_, account, room) = self.timeline_of(panel)?;
            let ticks = &self.timeline_ui.get(&panel)?.ticks.ticks;
            let rows = self.accounts.get(account)?.timelines.get(&room)?;
            let ticked = rows.iter().filter(|row| ticks.is_ticked(row.key.0));
            Some(ticked.collect())
        };
        found().unwrap_or_default()
    }

    /// What an act of timeline panel `panel` takes (TC-11): the ticked
    /// messages, or the selected one, which a menu about one message always
    /// means.
    pub(super) fn messages_taken(&self, panel: u64) -> Taken {
        let Some(ui) = self.timeline_ui.get(&panel) else {
            return Taken::Selected;
        };
        if self.alone.is_some_and(|(at, _)| at == panel) || self.timeline_of(panel).is_none() {
            return Taken::Selected;
        }
        if ui.ticks.ticks.any() {
            return Taken::Ticked(self.ticked_messages(panel).into_iter().cloned().collect());
        }
        if ui.ticks.ticks.is_lost() {
            Taken::Nothing
        } else {
            Taken::Selected
        }
    }

    /// What the menu of a message of timeline panel `panel` offers for all
    /// the ticked ones; none where it is about one message.
    pub(super) fn several_offered(&self, panel: u64) -> Option<Vec<Offer>> {
        if self.alone.is_some_and(|(at, _)| at == panel) {
            return None;
        }
        let bar = self.timeline_ui.get(&panel)?.ticks.bar.as_ref()?;
        Some(bar.offers.clone())
    }

    /// Whether a menu that `by` opened on message `row` of timeline panel
    /// `panel` is about it alone, whatever is ticked (TC-7).
    pub(super) fn message_menu_is_alone(&self, panel: u64, row: u64, by: MenuBy) -> bool {
        self.timeline_ui.get(&panel).is_some_and(|ui| {
            let held = &ui.ticks;
            held.ticks.any()
                && place(&held.rows, row)
                    .is_none_or(|at| held.ticks.menu(&held.rows, at, by) == Takes::Selected)
        })
    }

    /// The first ticked message of timeline panel `panel` that is loaded:
    /// what a menu opens on where no message is selected.
    pub(super) fn first_ticked(&self, panel: u64) -> Option<u64> {
        let held = &self.timeline_ui.get(&panel)?.ticks;
        let ticked = |key: &&u64| held.ticks.is_ticked(**key);
        held.rows.iter().find(ticked).copied()
    }

    /// Whether message `row` of timeline panel `panel` is ticked.
    pub(super) fn message_is_ticked(&self, panel: u64, row: u64) -> bool {
        self.timeline_ui
            .get(&panel)
            .is_some_and(|ui| ui.ticks.ticks.is_ticked(row))
    }

    /// Whether any message of timeline panel `panel` is ticked.
    pub(super) fn messages_ticked(&self, panel: u64) -> bool {
        self.timeline_ui
            .get(&panel)
            .is_some_and(|ui| ui.ticks.ticks.any())
    }

    /// The box in the margin of message `row`, `label`, of timeline panel
    /// `panel`, beside the line whose middle is `line` below the row's top.
    pub(super) fn message_tick(
        &self,
        panel: u64,
        row: u64,
        group: gpui::SharedString,
        label: &str,
        line: f32,
    ) -> AnyElement {
        self.row_tick(RowTick {
            panel: Some(panel),
            id: format!("kyubi.panel.timeline.{panel}.row.{row}.tick"),
            group,
            label: label.to_owned().into(),
            on: self.message_is_ticked(panel, row),
            any: self.messages_ticked(panel),
            tick: Box::new(actions::MarkMessage { row }),
            draw: Box::new(actions::MarkTo { row }),
            place: TickPlace {
                width: MESSAGE_MARGIN,
                line: Some(line),
            },
        })
    }

    /// The bar of timeline panel `p`, in the place of its title bar, while
    /// messages are ticked.
    pub(super) fn render_messages_bar(&self, p: u64) -> Option<AnyElement> {
        let bar = self.timeline_ui.get(&p)?.ticks.bar.as_ref()?;
        let id = format!("kyubi.panel.timeline.{p}.ticked");
        let shown = bar.offers.iter().filter(|offer| offer.act.is_in_bar());
        let acts: Vec<(f32, AnyElement)> = shown
            .filter_map(|offer| {
                let label = offer.beside_count();
                let width = about_width(&label);
                let id = format!("{id}.{}", offer.act.id());
                let action = offer.act.action().ok()?;
                Some((width, self.text_button(p, id, label, false, action)))
            })
            .collect();
        let more = "More to do with the selected messages";
        let more = self.menu_button(p, format!("{id}.more"), more, None);
        // In a narrow panel the last ones give way: "More" has them all.
        let fitting = container_query(move |size, window, _| {
            let unit = window.rem_size() / 16.;
            let mut left = size.width / unit - MORE;
            let fit = acts.into_iter().map_while(move |(width, act)| {
                left -= width + GAP;
                (left >= 0.).then_some(act)
            });
            div()
                .size_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(GAP))
                .children(fit)
                .child(more)
        });
        let acts = div().flex_1().h(scaled(HEADER - 1.)).child(fitting);
        self.tick_title_bar(TickBar {
            panel: p,
            id,
            counts: bar.counts,
            all: "every message loaded",
            acts: vec![acts.into_any_element()],
            narrow: false,
            tick_all: &actions::MarkAll,
            clear: &actions::ClearMarks,
        })
    }
}

/// Which messages a step ticks.
#[derive(Clone, Copy, Debug)]
pub(super) enum Marks {
    /// The selected one.
    Selected,
    /// The one of this key.
    One(u64),
    /// Everything from the selected one to the one of this key.
    To(u64),
    Next,
    Prev,
    All,
    None,
}

/// Listens to the steps, and to the acts, on the workspace's root.
pub(super) fn on_marks<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    type Cx<'a, 'b> = &'a mut Context<'b, Workspace>;
    root.on_action(
        cx.listener(|this, _: &actions::Mark, _: &mut Window, cx: Cx<'_, '_>| {
            this.mark_messages(Marks::Selected, cx);
        }),
    )
    .on_action(cx.listener(|this, a: &actions::MarkMessage, _, cx| {
        this.mark_messages(Marks::One(a.row), cx);
    }))
    .on_action(cx.listener(|this, a: &actions::MarkTo, _, cx| {
        this.mark_messages(Marks::To(a.row), cx);
    }))
    .on_action(cx.listener(|this, a: &actions::RowAlone, window, cx| {
        let panel = this.layout.focused_panel().raw();
        this.act_alone(Some((panel, a.row)));
        // The actions of the same press wait already, so this comes after.
        cx.defer_in(window, |this, _, _| this.act_alone(None));
    }))
    .on_action(cx.listener(|this, _: &actions::MarkNext, _, cx| {
        this.mark_messages(Marks::Next, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::MarkPrev, _, cx| {
        this.mark_messages(Marks::Prev, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::MarkAll, _, cx| {
        this.mark_messages(Marks::All, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::ClearMarks, _, cx| {
        this.mark_messages(Marks::None, cx);
    }))
}
