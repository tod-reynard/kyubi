// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The order and the rows of the navigator's list
//! ([D175](../../../../docs/architecture.md#decision-records)): the
//! settings `interface.navigator.sort` and `interface.navigator.rows` of the browsed account,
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

use gpui::{
    BorrowAppContext as _, Context, Div, FontWeight, InteractiveElement as _, ParentElement as _,
    Stateful, Styled as _, TextOverflow, TextStyleRefinement, WhiteSpace, div,
};
use kyubi_core::ids::UserId;
use kyubi_core::room_order::{LatestNames, RoomOrder, WriteScope, next_order, write_scope};
use kyubi_core::space_order::{ChangePlace, OrderNotice, SpaceOrder, change_place, offers_usual};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::latest::{Latest, LatestKind};
use kyubi_matrix::account::room_settings::{RoomChange, SpaceSetting};
use kyubi_matrix::account::rows::{Person, RoomKey};
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::{Navigator, RoomRows, RoomSort};
use kyubi_settings::store::FileId;
use kyubi_settings::write::{Edit, Target};
use serde_json::Value;
use tokio::sync::oneshot;

use super::head_line::on_line_baseline;
use super::link_tips::body_of;
use super::navigator::Placed;
use super::rich_rows::spoiler_free;
use super::sender_line::{Keeps, Sender, SenderLine};
use super::status::StatusLine;
use super::{Workspace, id_draw};
use crate::accounts::UNNAMED_SENDER;
use crate::settings::SettingsGlobal;
use crate::theme::{fonts, scaled};

/// How much of a message the line under a room's name takes, in
/// characters: more than the widest navigator shows, and little enough
/// that a very long message costs nothing.
const LATEST_MAX: usize = 240;

/// How much of that line a sender's name takes at most: the message always
/// has the larger part, however narrow the list or long the name (D452).
const WHO_MAX: f32 = 0.4;

/// How much of a space's row, between its avatar and its marks, the space's
/// name takes at most beside a message written in the space (D454).
const SPACE_MAX: f32 = 0.6;

/// The least width of the message, in design pixels, beside a sender or a
/// space's name: in a list too narrow for both the sender's name goes first
/// (D452), and before a space's name the message (D454).
const WHAT_MIN: f32 = 56.;
/// The height of the line, in design pixels.
const LINE: f32 = 19.;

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
pub(super) const SORT: &str = "interface.navigator.sort";

/// Said when a change of the order or the rows is saved and does not show.
const OVERRULED: &str = "is saved, but a policy or a narrower setting still decides it";

/// What the list of the browsed account shows of a space's order.
struct ShownOrder {
    sort: RoomSort,
    own: bool,
    /// The selected entry and its row.
    place: Option<Placed>,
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

/// A room's latest message on one line (D175, D452).
#[derive(Clone, PartialEq, Eq)]
pub(super) struct LatestLine {
    /// Whom it names, if anybody.
    who: Option<Who>,
    /// What stands after the name: a colon before a message, nothing where
    /// the name begins the sentence.
    mark: &'static str,
    /// What it says.
    what: String,
}

/// Whom a latest message names.
#[derive(Clone, PartialEq, Eq)]
enum Who {
    /// By their display name.
    Name(String),
    /// By the local part of their user ID, for want of a name: text to draw
    /// only (D92).
    Id(String),
}

impl LatestLine {
    /// The line of `latest`.
    pub(super) fn of(latest: &Latest) -> Self {
        Self::with(latest, one_line)
    }

    /// The same with the message's own lines, and at most `longest`
    /// characters of it (D1404).
    pub(super) fn whole(latest: &Latest, longest: usize) -> Self {
        Self::with(latest, |text| body_of(text, longest))
    }

    /// What it says of the message, without whom it names.
    pub(super) fn into_text(self) -> String {
        self.what
    }

    /// What is said of `latest`, its text as `shown` gives it. A spoiler's
    /// text is not shown, since nothing here can mask it.
    fn with(latest: &Latest, shown: impl FnOnce(&str) -> String) -> Self {
        let what = match latest.kind {
            LatestKind::Text | LatestKind::Emote => "",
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
            LatestKind::Invitation => "Invitation",
            LatestKind::Joined => "joined",
            LatestKind::Knock => "asks to join",
        };
        let body = shown(&spoiler_free(latest.html.as_deref(), &latest.body));
        let what = match (what.is_empty(), body.is_empty()) {
            (true, _) => body,
            (false, true) => what.to_owned(),
            (false, false) => format!("{what}: {body}"),
        };
        let named = latest.by.as_ref().map(who);
        let (who, mark) = match latest.names {
            LatestNames::Nobody => (None, ""),
            LatestNames::Before => (named, ":"),
            LatestNames::Begins => (named, ""),
        };
        Self { who, mark, what }
    }

    /// The line as a label, the screen reader or a snapshot has it: in the
    /// order it is drawn in, and never with a user ID (D92).
    pub(super) fn said(&self) -> String {
        let Self { who, mark, what } = self;
        match who {
            None => what.clone(),
            Some(Who::Name(name)) => format!("{name}{mark} {what}"),
            Some(Who::Id(_)) => format!("{UNNAMED_SENDER}{mark} {what}"),
        }
    }

    /// The line as drawn: the name first, which takes at most two fifths of
    /// the line and is cut there, and then the message, cut where the line
    /// ends. Where the message would have less than its least width, it has
    /// the line alone. `name` names the two for the tests.
    pub(super) fn draw(self, name: &str) -> Div {
        let Self { who, mark, what } = self;
        // The space is the name's, so it goes where the name goes.
        let mark = format!("{mark} ");
        let sender = who.map(|who| {
            let probe = format!("{name}-who");
            // A name that is cut keeps its colon after the ellipsis.
            let style = TextStyleRefinement {
                font_weight: Some(FontWeight::MEDIUM),
                white_space: Some(WhiteSpace::Nowrap),
                text_overflow: Some(TextOverflow::Truncate(format!("…{mark}").into())),
                ..TextStyleRefinement::default()
            };
            match who {
                Who::Name(name) => {
                    let text = crate::emoji::text(format!("{name}{mark}"));
                    Sender::new(text, |text| text, style, probe)
                }
                Who::Id(id) => {
                    let whole = 0..id.len();
                    let drawn = id_draw::draw_ids(&format!("{id}{mark}"), &[whole]);
                    let baseline = format!("{probe}-id");
                    // The colon and the ellipsis too, or the cut is measured
                    // in another face than it is drawn in.
                    let style = TextStyleRefinement {
                        font_family: Some(fonts::code()),
                        ..style
                    };
                    let text = id_draw::styled(drawn, &[]);
                    Sender::new(text, |t| on_line_baseline(t, || baseline), style, probe)
                }
            }
        });
        let probe = format!("{name}-what");
        line_box().child(SenderLine {
            sender,
            text: Some(
                div()
                    .id("what")
                    .debug_selector(|| probe)
                    .child(crate::emoji::text(what)),
            ),
            most: WHO_MAX,
            least: scaled(WHAT_MIN),
            keeps: Keeps::Text,
        })
    }

    /// The line behind the name of the space it was written in, on one line
    /// (D454): `name` is drawn in `style`, and `text` is the box of what is
    /// said, which may be pressed. A line too narrow for both has the name.
    pub(super) fn behind(
        name: &str,
        style: TextStyleRefinement,
        probe: String,
        text: Stateful<Div>,
    ) -> Div {
        let style = TextStyleRefinement {
            white_space: Some(WhiteSpace::Nowrap),
            text_overflow: Some(TextOverflow::Truncate("…".into())),
            ..style
        };
        let text = text.pl(scaled(7.));
        line_box().child(SenderLine {
            sender: Some(Sender::new(
                crate::emoji::text(name.to_owned()),
                |text| text,
                style,
                probe,
            )),
            text: Some(text),
            most: SPACE_MAX,
            least: scaled(WHAT_MIN),
            keeps: Keeps::Name,
        })
    }
}

/// The box of a line that begins with a name.
fn line_box() -> Div {
    div()
        .min_w_0()
        .h(scaled(LINE))
        .line_height(scaled(LINE))
        .overflow_hidden()
}

/// `text` on one line, and no longer than the line under a name takes.
fn one_line(text: &str) -> String {
    let start: String = text.trim_start().chars().take(LATEST_MAX).collect();
    start.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How the line names `person`. A name that is all blanks counts as none.
fn who(person: &Person) -> Who {
    let name = person.display_name().map(one_line);
    match name.filter(|name| !name.is_empty()) {
        Some(name) => Who::Name(name),
        None => Who::Id(local_part(person.user_id()).to_owned()),
    }
}

/// The local part of a user ID, without its `@`; all of an ID the core
/// cannot read.
fn local_part(id: &str) -> &str {
    UserId::parse(id)
        .ok()
        .and_then(|user| id.get(1..user.colon()))
        .filter(|local| !local.is_empty())
        .unwrap_or(id)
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
    pub(super) fn nav_latest(&self, room: RoomKey) -> Option<LatestLine> {
        if self.nav_style().rows != RoomRows::Preview {
            return None;
        }
        let latest = self.nav_entry(room)?.latest.as_ref()?;
        Some(LatestLine::of(latest))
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
                self.write_nav_style((SORT, Value::from(sort_name(sort))), scope, &wanted, cx);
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
                            _ => "the account is not connected".to_owned(),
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
            place: self.nav_place(),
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
            self.keep_selected(Some(place));
        }
        self.data_revision += 1;
        cx.notify();
    }

    fn scroll_to_selected(&self) {
        self.navigator.scroll.show(self.nav.selection);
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
        let (in_account, in_profile) = self.nav_style_set_in("interface.navigator.rows", cx);
        let scope = write_scope(in_account, in_profile);
        self.write_nav_style(
            ("interface.navigator.rows", Value::from(rows_name(rows))),
            scope,
            &wanted,
            cx,
        );
    }

    /// `navigator::ToggleFollow`: the setting is the profile's (D453).
    pub(super) fn toggle_follow(&mut self, cx: &mut Context<'_, Self>) {
        let on = !self.nav_style().follow_open_room;
        let wanted = |style: &Navigator| style.follow_open_room == on;
        let set = ("interface.navigator.follow_open_room", Value::from(on));
        self.write_nav_style(set, WriteScope::Profile, &wanted, cx);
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

    /// Writes one of the navigator's settings to the file `scope` names (RO-8),
    /// reads them again and keeps the selected room selected. `wanted` says
    /// whether what was read is what was written: where something else
    /// still decides the setting, the status line says so.
    pub(super) fn write_nav_style(
        &mut self,
        (key, value): (&'static str, Value),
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
        let selected = self.nav_place();
        let written = cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.write(&Edit {
                target: match scope {
                    WriteScope::Account => Target::Account(acct.clone()),
                    WriteScope::Profile => Target::Profile(profile.clone()),
                },
                condition: None,
                key: key.to_owned(),
                op: EditOp::Set(value),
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
            Some(_) => {
                self.keep_selected(selected);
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
    use kyubi_core::room_order::LatestNames;
    use kyubi_matrix::account::latest::{Latest, LatestKind};
    use kyubi_matrix::account::rows::{Person, UserKey};

    use super::{LatestLine, Who, local_part};

    fn person(name: Option<&str>) -> Person {
        let id = "@hana:example.org".to_owned();
        Person {
            user: UserKey(1),
            name: name.map_or_else(|| id.clone(), ToOwned::to_owned),
            id: name.map(|_| id),
            face: kyubi_matrix::account::avatars::Face::default(),
        }
    }

    fn latest(kind: LatestKind, names: LatestNames, body: &str) -> Latest {
        Latest {
            kind,
            by: Some(person(Some("Hana"))),
            names,
            body: body.to_owned(),
            html: None,
        }
    }

    /// D175: the line cannot mask a spoiler, so it leaves its text out,
    /// from a formatted message and from an attachment's caption.
    #[test]
    fn a_spoilers_text_is_not_in_the_line() {
        let html = "It was <span data-mx-spoiler>the gardener</span> all along";
        for kind in [LatestKind::Text, LatestKind::Emote, LatestKind::Image] {
            let mut spoiler = latest(kind, LatestNames::Before, "It was the gardener all along");
            spoiler.html = Some(html.to_owned());
            let line = LatestLine::of(&spoiler).said();
            assert!(!line.contains("gardener"), "{line}");
            assert!(line.contains("spoiler"), "{line}");
        }
    }

    /// D1404: the tooltip has the message's own lines and more of it than
    /// the row, and a spoiler's text no more than the row does.
    #[test]
    fn the_whole_message_keeps_its_lines_and_its_spoilers() {
        let long = format!("one  two\n\nthree {}", "w".repeat(super::LATEST_MAX));
        let mut message = latest(LatestKind::Text, LatestNames::Before, &long);
        let line = LatestLine::whole(&message, 1_000);
        assert_eq!(line.said(), format!("Hana: {}", long.replace("\n\n", "\n")));
        assert_eq!(line.into_text(), long.replace("\n\n", "\n"));
        let cut = LatestLine::whole(&message, 12).into_text();
        assert_eq!(cut, "one  two\nthr\u{2026}");
        message.html = Some("one <span data-mx-spoiler>three</span>".to_owned());
        let said = LatestLine::whole(&message, 1_000).said();
        assert!(!said.contains("three"), "{said}");
    }

    /// D452: who and what, each once and in that order.
    #[test]
    fn the_line_says_who_and_what() {
        use LatestKind::{Emote, Image, Invitation, Joined, Knock, Poll, Sticker, Text};
        use LatestNames::{Before, Begins, Nobody};
        for (kind, names, body, said) in [
            (Text, Before, "see  you\nthere", "Hana: see you there"),
            (Text, Nobody, "see you there", "see you there"),
            (Emote, Begins, "waves", "Hana waves"),
            (Image, Before, "", "Hana: Image"),
            (Image, Before, "the garden", "Hana: Image: the garden"),
            (Sticker, Nobody, "", "Sticker"),
            (Poll, Before, "Tea?", "Hana: Poll: Tea?"),
            (Joined, Begins, "", "Hana joined"),
            (Knock, Begins, "", "Hana asks to join"),
            (Invitation, Nobody, "", "Invitation"),
        ] {
            assert_eq!(LatestLine::of(&latest(kind, names, body)).said(), said);
        }
    }

    /// D452, D92: without a display name the local part of the user ID is
    /// drawn, and no label has it.
    #[test]
    fn a_sender_without_a_name_is_drawn_by_the_local_part() {
        for name in [None, Some(" \n ")] {
            let mut message = latest(LatestKind::Text, LatestNames::Before, "hello");
            message.by = Some(person(name));
            let line = LatestLine::of(&message);
            assert!(line.who == Some(Who::Id("hana".to_owned())));
            assert_eq!(line.said(), "A sender without a display name: hello");
        }
        assert_eq!(local_part("@:example.org"), "@:example.org");
        assert_eq!(local_part("no user ID"), "no user ID");
    }
}
