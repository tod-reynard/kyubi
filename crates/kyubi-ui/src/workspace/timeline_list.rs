// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A timeline panel's list ([verification.md §36](../../../docs/verification.md#36-timeline-list);
//! [gpui.md, The timeline](../../../docs/implementation/gpui.md#the-timeline)).
//! Each timeline panel draws its account's mirror of the timeline through a
//! GPUI `ListState` that holds one item for each row of the mirror, oldest
//! first, drawn or not: a row nothing draws is an item without height. Three
//! decisions are the core's (`kyubi_core::timeline_list`, D15): which call
//! on the list follows each diff (`list_call`, asked in
//! `AccountModel::apply_timeline`), where the selection rests and goes
//! (`selection_place`, `move_selection`, `selection_after`), and when the
//! panel asks its account's actor for older rows (`PageWatch`). This file
//! converts their inputs and carries out their answers. It compares no
//! places and decides on no page.
//!
//! When the core is asked:
//!
//! - after every batch of a timeline's diffs: each panel that shows it makes
//!   the batch's calls on its list; the timeline's watch hears `replaced`
//!   when the batch replaced the list; each panel's selection is asked
//!   again (`selection_after`), and, when the batch changed the rows, its
//!   first row on screen is forgotten and the watch is stepped once;
//! - after a gate or a setting changed what the rows show: each panel's
//!   selection is asked again and its list measured again, with no step;
//! - after a move of the selection (`j`, `k`, `g g`, `shift-g`) or a
//!   selection by key: following the tail is resumed for the newest row
//!   and paused for any other, which is revealed (TL-7), and the watch is
//!   stepped once. A batch leaves following to the list;
//! - after a scroll event: its `visible_range.start` becomes the panel's
//!   first row on screen, and the watch is stepped once.
//!
//! A timeline built again (for a new claim set, D55) gives its rows new
//! keys, and the actor sends with each batch the pairs of keys whose rows
//! stand for one event (`Keys::carry`). Before the core is asked about such
//! a batch, what the panels hold by a key (the selection, the reply target,
//! a waiting confirmation or send, the revealed spoilers and the source
//! panels' rows) moves to the new key, and the keys the list held before
//! are read through the same pairs, so the core compares the selection in
//! one set of keys. A batch that replaces the list (EF-10) drops its scroll
//! position; a list that did not follow its tail is put back at the row that
//! stood at the top of its view, by key, and as far into it. When the new
//! rows hold no row for that event the list is left at its end: where it
//! should stand then is not decided yet (TODO.md, "A timeline rebuilt for a
//! new claim set keeps its place").
//!
//! Never after an answer to a request for older rows, which would ask
//! again at once after a failure, and never on a frame. One watch serves
//! all the panels of a timeline, so one request is outstanding for it at a
//! time (TL-12), and a timeline built again gets a new one. The task that
//! waits for an answer holds its watch weakly, so the answer reaches the
//! watch that asked and no other.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use gpui::{Context, FollowMode, ListAlignment, ListOffset, ListState, Pixels, px};
use kyubi_core::timeline_list::{
    ListCall, ListRow, Move, PageOutcome, PageSeen, PageWatch, Selected, move_selection,
    selection_after, selection_place,
};
use kyubi_matrix::account::actor::{Command, PageAnswer, page_reply};
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::row_actions::{Dispatched, modules_or_none, row_kind};
use super::send_as::PendingSend;
use super::{PanelId, PanelKind, Workspace};
use crate::accounts::TimelineBatch;

/// How far above and below the viewport a timeline's list measures rows
/// (`ListState::new`'s overdraw).
const OVERDRAW: f32 = 400.;

/// A timeline panel's list.
pub(super) struct PanelList {
    /// The list GPUI draws.
    pub(super) list: ListState,
    /// The place of the first row on screen, as the list's latest scroll
    /// event gave it: none before the first, and none once the rows have
    /// changed since it.
    first_visible: Option<usize>,
}

/// The lists of the window's timeline panels and the paging watches of the
/// timelines they show.
#[derive(Default)]
pub(super) struct TimelineLists {
    /// Each timeline panel's list, by `PanelId`.
    panels: HashMap<u64, PanelList>,
    /// The paging watch of each timeline shown, by (account index, room).
    watches: HashMap<(usize, RoomKey), Rc<RefCell<PageWatch>>>,
}

impl TimelineLists {
    /// Forgets every panel's list, for a newly loaded workspace whose panel
    /// numbers mean other panels (`layouts.rs`). The paging watches are
    /// kept by timeline, not by panel, and stay.
    pub(super) fn forget_panels(&mut self) {
        self.panels.clear();
    }

    /// Forgets the paging watch of a timeline built again: the next step
    /// starts a new one, and an answer to the old one's request reaches
    /// nothing.
    pub(super) fn rebuilt(&mut self, account: usize, room: RoomKey) {
        self.watches.remove(&(account, room));
    }

    /// The list of `panel`, if it is a timeline panel that was drawn.
    pub(super) fn list(&self, panel: u64) -> Option<&ListState> {
        self.panels.get(&panel).map(|p| &p.list)
    }

    /// Where `panel`'s list stands, for a batch that replaces its rows: the
    /// key of the row at the top of its view, read from `before` (the keys
    /// the list held), and how far into that row. None when the list
    /// follows its tail or stands at its end, which the batch keeps.
    fn anchor(&self, panel: u64, before: &[u64]) -> Option<(u64, Pixels)> {
        let list = self.list(panel)?;
        if list.is_following_tail() {
            return None;
        }
        let top = list.logical_scroll_top();
        before
            .get(top.item_ix)
            .map(|key| (*key, top.offset_in_item))
    }

    /// Puts `panel`'s list back where `anchor` says it stood, at the row of
    /// `rows` with its key (as `carried` moved it), which pauses following
    /// the tail. A key no row holds leaves the list where it is.
    fn restore(
        &self,
        panel: u64,
        anchor: (u64, Pixels),
        rows: &[ListRow],
        carried: &HashMap<u64, u64>,
    ) {
        let (key, offset_in_item) = anchor;
        let key = carried.get(&key).copied().unwrap_or(key);
        let (Some(list), Some(item_ix)) =
            (self.list(panel), rows.iter().position(|r| r.key == key))
        else {
            return;
        };
        list.scroll_to(ListOffset {
            item_ix,
            offset_in_item,
        });
    }

    /// Whether `panel` draws its newest row, read from its list: it follows
    /// the tail, or it is scrolled to the end. A panel without a list draws
    /// nothing yet. GPUI takes up following again only in its next layout
    /// after the view reached the end; the end itself is known from the
    /// scroll event on, so a receipt does not wait for another frame.
    pub(super) fn at_tail(&self, panel: u64) -> bool {
        self.list(panel)
            .is_some_and(|list| list.is_following_tail() || list.is_scrolled_to_end() == Some(true))
    }
}

/// Carries out one call of the core's on a list (TL-1). Rows hold no focus
/// handle yet, so a replaced row is spliced with none.
fn carry_out(list: &ListState, call: ListCall) {
    match call {
        ListCall::Splice { start, end, count } => list.splice(start..end, count),
        ListCall::Replace { index } => list.splice(index..index + 1, 1),
        ListCall::Reset { count } => list.reset(count),
        ListCall::Nothing | ListCall::Unfit => {}
    }
}

impl Workspace {
    /// The timeline panels, by raw ID, that show (`account`, `room`).
    fn panels_of(&self, account: usize, room: RoomKey) -> Vec<u64> {
        self.layout
            .panels()
            .into_iter()
            .filter(|p| self.panel_kind(*p) == PanelKind::Timeline(account, room))
            .map(|p| p.raw())
            .collect()
    }

    /// The rows of (`account`, `room`) as the selection reads them: every
    /// row of the mirror, in its order, with its key and the kind the panel
    /// draws it by (KS-35; a module's row and the fallback's by the core's
    /// choice for the room, D55).
    pub(super) fn list_rows(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Vec<ListRow> {
        let Some(model) = self.accounts.get(account) else {
            return Vec::new();
        };
        let modules = modules_or_none(cx);
        let dispatched = Dispatched::Chosen {
            modules: &modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting: self
                .features
                .unsupported_events(account, room, &model.acct.to_string(), cx),
        };
        model.timelines.get(&room).map_or_else(Vec::new, |rows| {
            rows.iter()
                .map(|r| ListRow {
                    key: r.key.0,
                    kind: row_kind(r, dispatched),
                })
                .collect()
        })
    }

    /// Makes a list for every timeline panel that has none, at the length
    /// of its timeline's mirror, and drops the lists of closed panels and
    /// the watches of timelines no panel shows.
    pub(super) fn reconcile_lists(&mut self, cx: &mut Context<'_, Self>) {
        let shown: Vec<(u64, usize, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Timeline(account, room) => Some((p.raw(), account, room)),
                _ => None,
            })
            .collect();
        self.lists
            .panels
            .retain(|raw, _| shown.iter().any(|(p, ..)| p == raw));
        self.lists
            .watches
            .retain(|key, _| shown.iter().any(|(_, a, r)| (*a, *r) == *key));
        for (panel, account, room) in shown {
            if self.lists.panels.contains_key(&panel) {
                continue;
            }
            let len = self
                .accounts
                .get(account)
                .and_then(|m| m.timelines.get(&room))
                .map_or(0, eyeball_im::Vector::len);
            let list = ListState::new(len, ListAlignment::Bottom, px(OVERDRAW));
            list.set_follow_mode(FollowMode::Tail);
            let this = cx.entity().downgrade();
            list.set_scroll_handler(move |event, _window, cx| {
                // Inside the list's borrow: only the event is read, and the
                // workspace hears of it once the borrow has ended (the gpui
                // skill's gotcha 8).
                let start = event.visible_range.start;
                let this = this.clone();
                cx.defer(move |cx| {
                    let _heard = this.update(cx, |ws, cx| ws.timeline_scrolled(panel, start, cx));
                });
            });
            self.lists.panels.insert(
                panel,
                PanelList {
                    list,
                    first_visible: None,
                },
            );
        }
    }

    /// One batch of (`account`, `room`)'s diffs, applied to the mirror:
    /// each panel that shows the timeline makes its calls and asks where
    /// its selection stands. A diff that did not fit is reported, and the
    /// timeline is opened again, which has the actor send its rows again
    /// as a reset.
    pub(super) fn timeline_batch(
        &mut self,
        account: usize,
        room: RoomKey,
        batch: &TimelineBatch,
        cx: &mut Context<'_, Self>,
    ) {
        if batch.unfit {
            self.status = Some(
                "A change to the timeline did not fit its rows; the timeline is opened again"
                    .into(),
            );
            if let Some(model) = self.accounts.get(account) {
                let handle = std::sync::Arc::clone(&model.handle);
                self.features.open_timeline(account, &handle, room, cx);
            }
        }
        let changed = batch.calls.iter().any(|c| *c != ListCall::Nothing);
        let panels = self.panels_of(account, room);
        // A batch that replaces the list drops each list's scroll position:
        // where each stood is read first.
        let anchors: Vec<(u64, (u64, Pixels))> = if batch.replaced {
            panels
                .iter()
                .filter_map(|p| Some((*p, self.lists.anchor(*p, &batch.before)?)))
                .collect()
        } else {
            Vec::new()
        };
        for panel in &panels {
            if let Some(shown) = self.lists.panels.get_mut(panel) {
                for call in &batch.calls {
                    carry_out(&shown.list, *call);
                }
                if changed {
                    shown.first_visible = None;
                }
            }
        }
        if batch.replaced
            && let Some(watch) = self.lists.watches.get(&(account, room))
        {
            watch.borrow_mut().replaced();
        }
        self.carry_keys(account, room, &batch.carried);
        let before: Vec<u64> = batch
            .before
            .iter()
            .map(|k| batch.carried.get(k).copied().unwrap_or(*k))
            .collect();
        let rows = self.list_rows(account, room, cx);
        for (panel, anchor) in anchors {
            self.lists.restore(panel, anchor, &rows, &batch.carried);
        }
        for panel in panels {
            let selected = self
                .timeline_ui
                .get(&panel)
                .and_then(|u| u.selected)
                .map(|k| k.0);
            let to = selection_after(&before, &rows, selected);
            self.settle_selection(panel, &rows, to, false);
            if changed {
                self.step_paging(panel, account, room, to.map(|s| s.place), cx);
            }
        }
    }

    /// Moves what the panels that show (`account`, `room`) hold by a row's
    /// key to the key `carried` names for it (by the old key, the new), and
    /// the source panels' rows with them. A key `carried` does not name is
    /// kept, as a removed row's key is after any batch.
    fn carry_keys(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        if carried.is_empty() {
            return;
        }
        let moved = |key: &mut RowKey| {
            if let Some(to) = carried.get(&key.0) {
                *key = RowKey(*to);
            }
        };
        for panel in self.panels_of(account, room) {
            let Some(ui) = self.timeline_ui.get_mut(&panel) else {
                continue;
            };
            if let Some(key) = ui.selected.as_mut() {
                moved(key);
            }
            if let Some((key, ..)) = ui.reply_to.as_mut() {
                moved(key);
            }
            if let Some(pending) = ui.confirm.as_mut() {
                moved(&mut pending.row);
            }
            if let Some(
                PendingSend::Text {
                    reply: Some((key, ..)),
                    ..
                }
                | PendingSend::React { row: key, .. },
            ) = ui.send_confirm.as_mut()
            {
                moved(key);
            }
            ui.spoilers = ui
                .spoilers
                .drain()
                .map(|key| carried.get(&key.0).map_or(key, |to| RowKey(*to)))
                .collect();
        }
        self.source.carry(account, room, carried);
        self.reports.carry(account, room, carried);
    }

    /// A gate or a setting may have changed what the rows of `account`'s
    /// timelines show: each of its timeline panels asks where its selection
    /// stands and measures its rows again. No row changed, so nothing is
    /// paged.
    pub(super) fn rows_shown_changed(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let panels: Vec<(u64, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Timeline(a, room) if a == account => Some((p.raw(), room)),
                _ => None,
            })
            .collect();
        for (panel, room) in panels {
            let rows = self.list_rows(account, room, cx);
            let keys: Vec<u64> = rows.iter().map(|r| r.key).collect();
            let selected = self
                .timeline_ui
                .get(&panel)
                .and_then(|u| u.selected)
                .map(|k| k.0);
            let to = selection_after(&keys, &rows, selected);
            self.settle_selection(panel, &rows, to, false);
            if let Some(list) = self.lists.list(panel) {
                list.remeasure();
            }
        }
    }

    /// Stores the key of the row at the place the core answered as
    /// `panel`'s selection, none for none. A move follows the tail again
    /// when the row is the newest, and otherwise pauses following and
    /// reveals the row (TL-7). After a batch, following is left to the
    /// list: a pause there would not hold at the end, where GPUI takes up
    /// following again in its next layout, and the receipts, read before
    /// that layout, would see the panel off its tail for that frame.
    fn settle_selection(
        &mut self,
        panel: u64,
        rows: &[ListRow],
        to: Option<Selected>,
        moved: bool,
    ) {
        let key = to.and_then(|s| rows.get(s.place)).map(|r| RowKey(r.key));
        self.timeline_ui.entry(panel).or_default().selected = key;
        let (Some(at), Some(list)) = (to, self.lists.list(panel)) else {
            return;
        };
        if !moved {
            return;
        }
        if at.newest {
            list.set_follow_mode(FollowMode::Tail);
        } else {
            // A list still following would put its end back in the next
            // layout.
            list.pause_following_tail();
            list.scroll_to_reveal_item(at.place);
        }
    }

    /// Moves the focused timeline's selection by `step`, where the core
    /// says (TL-4 to TL-7).
    pub(super) fn move_row(&mut self, step: Move, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        let rows = self.list_rows(account, room, cx);
        let selected = self
            .timeline_ui
            .get(&panel.raw())
            .and_then(|u| u.selected)
            .map(|k| k.0);
        // The rows on screen are not passed yet, so from no selection `j`
        // and `k` still go to the newest row (TODO.md, "The owner's answers
        // to Q158 and Q170").
        let to = move_selection(&rows, selected, None, step);
        self.settle_selection(panel.raw(), &rows, to, true);
        self.step_paging(panel.raw(), account, room, to.map(|s| s.place), cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Selects `key` in timeline panel `panel`, where the core finds a row
    /// of it the selection may rest on (TL-4), reveals it and steps the
    /// watch. Says whether it found one; nothing changes when it did not.
    pub(super) fn select_key(
        &mut self,
        panel: PanelId,
        key: RowKey,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return false;
        };
        let rows = self.list_rows(account, room, cx);
        let Some(at) = selection_place(&rows, Some(key.0)) else {
            return false;
        };
        self.settle_selection(panel.raw(), &rows, Some(at), true);
        self.step_paging(panel.raw(), account, room, Some(at.place), cx);
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// A scroll event of `panel`'s list: `start` is its visible range's
    /// start, the first row on screen until the rows change.
    pub(super) fn timeline_scrolled(
        &mut self,
        panel: u64,
        start: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(shown) = self.lists.panels.get_mut(&panel) else {
            return;
        };
        shown.first_visible = Some(start);
        let Some(panel_id) = self.layout.panels().into_iter().find(|p| p.raw() == panel) else {
            return;
        };
        let PanelKind::Timeline(account, room) = self.panel_kind(panel_id) else {
            return;
        };
        let rows = self.list_rows(account, room, cx);
        let selected = self
            .timeline_ui
            .get(&panel)
            .and_then(|u| u.selected)
            .map(|k| k.0);
        let place = selection_place(&rows, selected).map(|s| s.place);
        self.step_paging(panel, account, room, place, cx);
        // The receipts read whether the list reached its end.
        cx.notify();
    }

    /// Steps the paging watch of (`account`, `room`) with what `panel`
    /// shows, and sends one request for older rows when it asks (TL-11).
    fn step_paging(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        selected: Option<usize>,
        cx: &mut Context<'_, Self>,
    ) {
        let first_visible = self.lists.panels.get(&panel).and_then(|p| p.first_visible);
        let watch = Rc::clone(
            self.lists
                .watches
                .entry((account, room))
                .or_insert_with(|| Rc::new(RefCell::new(PageWatch::idle()))),
        );
        let ask = watch.borrow_mut().step(PageSeen {
            first_visible,
            selected,
        });
        if ask {
            self.paginate(account, room, Rc::downgrade(&watch), cx);
        }
    }

    /// Sends the one request the watch asked for to the account's actor,
    /// and reports its outcome to that watch, a failure, a dropped answer
    /// and a command the actor could not take included (TL-12). Nothing is
    /// stepped on the answer.
    fn paginate(
        &mut self,
        account: usize,
        room: RoomKey,
        watch: Weak<RefCell<PageWatch>>,
        cx: &mut Context<'_, Self>,
    ) {
        let report = move |watch: &Weak<RefCell<PageWatch>>, outcome: PageOutcome| {
            if let Some(watch) = watch.upgrade() {
                // The watch is not stepped after a loaded page yet (TODO.md,
                // "The owner's answers to Q158 and Q170").
                let _again = watch.borrow_mut().answered(outcome);
            }
        };
        let (done, answer) = page_reply();
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Paginate { room, done }).is_ok());
        if !sent {
            report(&watch, PageOutcome::Failed);
            return;
        }
        cx.spawn(async move |this, cx| {
            let outcome = match answer.await {
                Ok(PageAnswer::Loaded { reached_start }) => PageOutcome::Loaded { reached_start },
                Ok(PageAnswer::Failed) | Err(_) => PageOutcome::Failed,
            };
            report(&watch, outcome);
            let _updated = this.update(cx, |this, cx| {
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
impl TimelineLists {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "TimelineLists.panels",
            self.panels.keys().copied().collect(),
        )]
    }
}
