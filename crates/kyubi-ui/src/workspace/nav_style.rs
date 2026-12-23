// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The order and the rows of the navigator's list
//! ([D175](../../../../docs/architecture.md#decision-records)): the
//! settings `navigator.sort` and `navigator.rows` of the browsed account,
//! the actions that change them, and the line under a room's name.
//!
//! What each order means, which comes after which and which file a change
//! is written to are the core's (`kyubi_core::room_order`, RO-1 to RO-8).
//!
//! A space may have an order of its own ([D450](../../../../docs/architecture.md#decision-records)),
//! which its account keeps sealed and reports by the space's key
//! (`Command::WatchSpaceSetting`). While a space's tab is shown a change of
//! the order is that space's, and otherwise it is the usual order, which
//! spaces without their own follow. What is shown while an account carries
//! changes out is the core's too (`kyubi_core::space_order`, SO-1 to SO-8).

use gpui::{BorrowAppContext as _, Context};
use kyubi_core::room_order::{RoomOrder, WriteScope, next_order, write_scope};
use kyubi_core::space_order::{ChangePlace, OrderNotice, SpaceOrder, change_place, offers_usual};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::latest::{Latest, LatestKind};
use kyubi_matrix::account::room_settings::{RoomChange, SpaceSetting};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::{Navigator, RoomRows, RoomSort};
use kyubi_settings::store::FileId;
use kyubi_settings::write::{Edit, Target};
use serde_json::Value;
use tokio::sync::oneshot;

use super::Workspace;
use super::navigator::Place;
use super::rich_rows::spoiler_free;
use super::status::StatusLine;
use crate::settings::SettingsGlobal;

/// How much of a message the line under a room's name takes, in
/// characters: more than the widest navigator shows, and little enough
/// that a very long message costs nothing.
const LATEST_MAX: usize = 240;

/// The core's name for an order.
pub(super) fn room_order(sort: RoomSort) -> RoomOrder {
    match sort {
        RoomSort::Recent => RoomOrder::Recent,
        RoomSort::Name => RoomOrder::Name,
        RoomSort::SpaceOrder => RoomOrder::Space,
    }
}

/// The setting's name for an order.
fn room_sort(order: RoomOrder) -> RoomSort {
    match order {
        RoomOrder::Recent => RoomSort::Recent,
        RoomOrder::Name => RoomSort::Name,
        RoomOrder::Space => RoomSort::SpaceOrder,
    }
}

/// An order as the settings file has it.
pub(super) fn sort_name(sort: RoomSort) -> &'static str {
    match sort {
        RoomSort::Recent => "recent",
        RoomSort::Name => "name",
        RoomSort::SpaceOrder => "space-order",
    }
}

/// The rows as the settings file has them.
pub(super) fn rows_name(rows: RoomRows) -> &'static str {
    match rows {
        RoomRows::Compact => "compact",
        RoomRows::Preview => "preview",
    }
}

/// The key of the setting for the order.
pub(super) const SORT: &str = "navigator.sort";

/// Said when a change of the order or the rows is saved and does not show.
const OVERRULED: &str = "is saved, but a policy or a narrower setting still decides it";

/// What the list of the browsed account shows of a space's order.
struct ShownOrder {
    sort: RoomSort,
    own: bool,
    /// The selected entry.
    place: Option<Place>,
}

/// What the sort button says: the order now, and the one it goes on to.
/// While a space is shown the press is for that space alone, and an order
/// it has of its own is called so (D450).
fn sort_label(sort: RoomSort, on_space: bool, own: bool) -> &'static str {
    match (sort, on_space, own) {
        (RoomSort::Recent, false, _) => "Sorted by latest activity. Sort by name",
        (RoomSort::Name, false, _) => "Sorted by name. Sort as the space does",
        (RoomSort::SpaceOrder, false, _) => "Sorted as the space does. Sort by latest activity",
        (RoomSort::Recent, true, false) => {
            "Sorted by latest activity, the usual order. Sort this space by name"
        }
        (RoomSort::Name, true, false) => {
            "Sorted by name, the usual order. Sort this space as it orders its rooms"
        }
        (RoomSort::SpaceOrder, true, false) => {
            "Sorted as the space does, the usual order. Sort this space by latest activity"
        }
        (RoomSort::Recent, true, true) => {
            "This space is sorted by latest activity. Sort it by name"
        }
        (RoomSort::Name, true, true) => {
            "This space is sorted by name. Sort it as it orders its rooms"
        }
        (RoomSort::SpaceOrder, true, true) => {
            "This space is sorted as it orders its rooms. Sort it by latest activity"
        }
    }
}

/// What the rows button says: what it changes the rows to.
pub(super) fn rows_label(rows: RoomRows) -> &'static str {
    match rows {
        RoomRows::Compact => "Show each room's latest message",
        RoomRows::Preview => "Show one line for each room",
    }
}

/// A latest message on one line. A spoiler's text is not shown, since the
/// line cannot mask it.
pub(super) fn latest_line(latest: &Latest) -> String {
    let what = match latest.kind {
        LatestKind::Text => "",
        LatestKind::Image => "Image",
        LatestKind::Video => "Video",
        LatestKind::Audio => "Audio",
        LatestKind::File => "File",
        LatestKind::Location => "Location",
        LatestKind::LiveLocation => "Live location",
        LatestKind::Sticker => "Sticker",
        LatestKind::Poll => "Poll",
        LatestKind::Call => "Call",
        LatestKind::Other => "Message",
        LatestKind::Invitation => return "Invitation".to_owned(),
        LatestKind::Joined => return "You joined".to_owned(),
        LatestKind::Knock => return "Someone asks to join".to_owned(),
    };
    let body = spoiler_free(latest.html.as_deref(), &latest.body);
    let start: String = body.trim_start().chars().take(LATEST_MAX).collect();
    let body = start.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = match (what.is_empty(), body.is_empty()) {
        (true, _) => body,
        (false, true) => what.to_owned(),
        (false, false) => format!("{what}: {body}"),
    };
    if latest.own {
        format!("You: {line}")
    } else {
        line
    }
}

impl Workspace {
    /// How the browsed account's navigator lists the rooms of the tab it
    /// shows: a space may have an order of its own (D450, SO-3).
    pub(super) fn nav_style(&self) -> Navigator {
        let Some(model) = self.accounts.get(self.nav.account) else {
            return Navigator::default();
        };
        let mut style = model.navigator.clone();
        if let Some(space) = self.space_order(self.nav.tab) {
            style.sort = room_sort(space.shown(room_order(style.sort)));
        }
        style
    }

    /// What is known of the own order of the browsed account's space whose
    /// tab is `tab`.
    fn space_order(&self, tab: Tab) -> Option<&SpaceOrder> {
        let Tab::Space(space) = tab else {
            return None;
        };
        self.accounts
            .get(self.nav.account)?
            .space_orders
            .get(&space)
    }

    /// Whether the way back to the usual order is offered on `tab` of the
    /// browsed account (SO-2).
    pub(super) fn usual_order_offered(&self, tab: Tab) -> bool {
        offers_usual(self.space_order(tab))
    }

    /// Whether the order on screen is the shown space's own: it has one, and
    /// nothing else decides over it.
    pub(super) fn nav_order_is_own(&self) -> bool {
        let shown = room_order(self.nav_style().sort);
        self.space_order(self.nav.tab)
            .is_some_and(|space| space.own() == Some(shown))
    }

    /// What the button that changes the order says.
    pub(super) fn sort_label(&self) -> &'static str {
        let on_space = matches!(self.nav.tab, Tab::Space(_));
        sort_label(self.nav_style().sort, on_space, self.nav_order_is_own())
    }

    /// The line under a room's name: its latest message, while the rows
    /// show it.
    pub(super) fn nav_latest(&self, room: RoomKey) -> Option<String> {
        if self.nav_style().rows != RoomRows::Preview {
            return None;
        }
        let latest = self.nav_entry(room)?.latest.as_ref()?;
        Some(latest_line(latest))
    }

    /// `navigator::NextSort`: lists the rooms in the order after this one
    /// (RO-7).
    pub(super) fn next_nav_sort(&mut self, cx: &mut Context<'_, Self>) {
        let next = room_sort(next_order(room_order(self.nav_style().sort)));
        self.set_nav_sort(next, cx);
    }

    /// `navigator::SetSort`: for the space shown, or else the usual order
    /// (SO-1).
    pub(super) fn set_nav_sort(&mut self, sort: RoomSort, cx: &mut Context<'_, Self>) {
        let on_space = matches!(self.nav.tab, Tab::Space(_));
        let (in_account, in_profile) = self.nav_style_set_in(SORT, cx);
        match change_place(on_space, in_account, in_profile) {
            ChangePlace::Space => self.change_space_order(Some(sort), cx),
            ChangePlace::File(scope) => {
                let wanted = |style: &Navigator| style.sort == sort;
                self.write_nav_style((SORT, sort_name(sort)), scope, &wanted, cx);
            }
        }
    }

    /// `navigator::UseUsualOrder`: takes the shown space's own order away.
    pub(super) fn use_usual_order(&mut self, cx: &mut Context<'_, Self>) {
        if self.usual_order_offered(self.nav.tab) {
            self.change_space_order(None, cx);
        } else {
            self.refuse_style("Refused: no space with an order of its own is shown", cx);
        }
    }

    /// Gives the shown space an order of its own, or takes it away, through
    /// its account, which keeps it sealed (D146). The list changes at once;
    /// the answer is the core's to weigh (SO-4, SO-5).
    fn change_space_order(&mut self, wanted: Option<RoomSort>, cx: &mut Context<'_, Self>) {
        let (index, tab) = (self.nav.account, self.nav.tab);
        let Tab::Space(space) = tab else {
            return;
        };
        if self.accounts.get(index).is_none_or(|m| m.removed) {
            self.refuse_style("Refused: there is no account to browse", cx);
            return;
        }
        self.status = None;
        let shown = self.shown_order(index);
        let ticket = self.step_order(index, space, |order| order.press(wanted.map(room_order)));
        self.order_changed(shown, cx);
        self.scroll_to_selected();
        let (done, answer) = oneshot::channel();
        if let Some(model) = self.accounts.get(index) {
            // An account that stopped drops `done`, which the answer says.
            let _stopped = model.handle.command(Command::ChangeRoomSettings {
                room: space,
                changes: vec![RoomChange {
                    key: SORT.to_owned(),
                    value: wanted.map(|sort| Value::from(sort_name(sort))),
                }],
                done,
            });
        }
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _gone = this.update(cx, |ws, cx| {
                let shown = ws.shown_order(index);
                let notice = ws.step_order(index, space, |order| {
                    order.answer(ticket, matches!(answer, Ok(Ok(()))))
                });
                ws.order_changed(shown, cx);
                match notice {
                    OrderNotice::Nothing => {}
                    OrderNotice::Refused => {
                        let why = match answer {
                            Ok(Err(why)) => why.to_string(),
                            _ => "the account has stopped".to_owned(),
                        };
                        let said = format!("The order of this space was not saved: {why}");
                        ws.refuse_style(StatusLine::failed(said), cx);
                    }
                    OrderNotice::Overruled => {
                        ws.refuse_style(format!("The order of this space {OVERRULED}"), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Takes what an account reports its spaces' own orders to be (SO-6). A
    /// space it does not name has none any more.
    pub(super) fn space_orders_reported(
        &mut self,
        index: usize,
        key: &str,
        values: &[(RoomKey, SpaceSetting)],
        cx: &mut Context<'_, Self>,
    ) {
        if key != SORT {
            return;
        }
        let Some(model) = self.accounts.get(index) else {
            return;
        };
        let order = |value: &Option<Value>| {
            let value = value.clone()?;
            serde_json::from_value(value).ok().map(room_order)
        };
        let mut reports: Vec<_> = model
            .space_orders
            .keys()
            .filter(|space| values.iter().all(|(named, _)| named != *space))
            .map(|space| (*space, None, None))
            .collect();
        for (space, found) in values {
            reports.push((*space, order(&found.own), order(&found.applies)));
        }
        let shown = self.shown_order(index);
        let mut overruled = false;
        for (space, own, applies) in reports {
            overruled |= self.step_order(index, space, |order| order.report(own, applies));
        }
        self.order_changed(shown, cx);
        if overruled {
            self.refuse_style(format!("The order of this space {OVERRULED}"), cx);
        }
    }

    /// Steps what is known of a space's own order.
    fn step_order<T>(
        &mut self,
        index: usize,
        space: RoomKey,
        step: impl FnOnce(&mut SpaceOrder) -> T,
    ) -> T {
        match self.accounts.get_mut(index) {
            Some(model) => step(
                model
                    .space_orders
                    .entry(space)
                    .or_insert_with(SpaceOrder::unknown),
            ),
            None => step(&mut SpaceOrder::unknown()),
        }
    }

    /// The order on screen, whether it is the space's own, and the selected
    /// entry, for [`Self::order_changed`]. `None` where a step of account
    /// `index`'s orders cannot change what is shown.
    fn shown_order(&self, index: usize) -> Option<ShownOrder> {
        let on_space = matches!(self.nav.tab, Tab::Space(_));
        (index == self.nav.account && on_space).then(|| ShownOrder {
            sort: self.nav_style().sort,
            own: self.nav_order_is_own(),
            place: self.nav_selected().map(|row| (row.room, row.parent)),
        })
    }

    /// Draws the list again if its order is not `before` any more, with the
    /// selection still on its entry.
    fn order_changed(&mut self, before: Option<ShownOrder>, cx: &mut Context<'_, Self>) {
        let Some(before) = before else {
            return;
        };
        let sort = self.nav_style().sort;
        if sort == before.sort && self.nav_order_is_own() == before.own {
            return;
        }
        if sort != before.sort
            && let Some(place) = before.place
        {
            self.keep_selected(place);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Where the list has the entry at a place, or else its room.
    fn nav_row_of(&self, (room, parent): Place) -> Option<usize> {
        let rows = self.nav_rows();
        rows.iter()
            .position(|row| row.room == room && row.parent == parent)
            .or_else(|| rows.iter().position(|row| row.room == room))
    }

    /// Keeps the entry at `place` selected where the list now has it. This is
    /// no choice of an entry: whether another one had moved under the
    /// selection stays as it was noted, so that an answer to an invitation
    /// is still refused once (`membership.rs`).
    fn keep_selected(&mut self, place: Place) {
        if let Some(at) = self.nav_row_of(place) {
            self.nav.selection = at;
        }
        self.note_strayed(Some(place));
    }

    fn scroll_to_selected(&self) {
        self.navigator
            .scroll
            .scroll_to_item(self.nav.selection, gpui::ScrollStrategy::Nearest);
    }

    /// `navigator::ToggleRows`.
    pub(super) fn toggle_nav_rows(&mut self, cx: &mut Context<'_, Self>) {
        let rows = match self.nav_style().rows {
            RoomRows::Compact => RoomRows::Preview,
            RoomRows::Preview => RoomRows::Compact,
        };
        self.set_nav_row_style(rows, cx);
    }

    /// `navigator::SetRows`.
    pub(super) fn set_nav_row_style(&mut self, rows: RoomRows, cx: &mut Context<'_, Self>) {
        let wanted = |style: &Navigator| style.rows == rows;
        let (in_account, in_profile) = self.nav_style_set_in("navigator.rows", cx);
        let scope = write_scope(in_account, in_profile);
        self.write_nav_style(("navigator.rows", rows_name(rows)), scope, &wanted, cx);
    }

    /// Whether the browsed account's file sets `key`, and whether its
    /// profile's does.
    fn nav_style_set_in(&self, key: &str, cx: &Context<'_, Self>) -> (bool, bool) {
        let (Some(model), Some(settings)) = (
            self.accounts.get(self.nav.account),
            cx.try_global::<SettingsGlobal>(),
        ) else {
            return (false, false);
        };
        let set_in = |file: &FileId| {
            let own = settings.0.own_section(file, key);
            settings
                .0
                .occurrences(key)
                .iter()
                .any(|(id, section)| id == file && *section == own)
        };
        (
            set_in(&FileId::Account(model.acct.to_string())),
            set_in(&FileId::Profile(model.profile.clone())),
        )
    }

    /// Writes one of the two settings to the file `scope` names (RO-8),
    /// reads them again and keeps the selected room selected. `wanted` says
    /// whether what was read is what was written: where something else
    /// still decides the setting, the status line says so.
    fn write_nav_style(
        &mut self,
        (key, value): (&'static str, &'static str),
        scope: WriteScope,
        wanted: &dyn Fn(&Navigator) -> bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((acct, profile)) = self
            .accounts
            .get(self.nav.account)
            .filter(|m| !m.removed)
            .map(|m| (m.acct.to_string(), m.profile.clone()))
        else {
            self.refuse_style("Refused: there is no account to browse", cx);
            return;
        };
        if !cx.has_global::<SettingsGlobal>() {
            self.refuse_style("Refused: there are no settings to write", cx);
            return;
        }
        let selected = self
            .nav_rows()
            .get(self.nav.selection)
            .map(|row| (row.room, row.parent));
        let written = cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.write(&Edit {
                target: match scope {
                    WriteScope::Account => Target::Account(acct.clone()),
                    WriteScope::Profile => Target::Profile(profile.clone()),
                },
                condition: None,
                key: key.to_owned(),
                op: EditOp::Set(Value::from(value)),
            })
        });
        if let Err(error) = written {
            self.refuse_style(
                StatusLine::failed(format!("{key} was not saved: {error}")),
                cx,
            );
            return;
        }
        self.status = None;
        self.refresh_markers(cx);
        if !wanted(&self.nav_style()) {
            self.status = Some(format!("{key} {OVERRULED}").into());
        }
        match selected {
            Some(place) => {
                self.keep_selected(place);
                self.scroll_to_selected();
                self.data_revision += 1;
                cx.notify();
            }
            None => self.select_nav_row(0, cx),
        }
    }

    fn refuse_style(&mut self, why: impl Into<StatusLine>, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::latest::{Latest, LatestKind};

    use super::latest_line;

    /// D175: the line cannot mask a spoiler, so it leaves its text out,
    /// from a formatted message and from an attachment's caption.
    #[test]
    fn a_spoilers_text_is_not_in_the_line() {
        let html = "It was <span data-mx-spoiler>the gardener</span> all along";
        for kind in [LatestKind::Text, LatestKind::Image] {
            let line = latest_line(&Latest {
                own: false,
                kind,
                body: "It was the gardener all along".to_owned(),
                html: Some(html.to_owned()),
            });
            assert!(!line.contains("gardener"), "{line}");
            assert!(line.contains("spoiler"), "{line}");
        }
    }
}
