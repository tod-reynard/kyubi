// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The order and the rows of the navigator's list
//! ([D175](../../../../docs/architecture.md#decision-records)): the
//! settings `navigator.sort` and `navigator.rows` of the browsed account,
//! the actions that change them, and the line under a room's name.
//!
//! What each order means, which comes after which and which file a change
//! is written to are the core's (`kyubi_core::room_order`, RO-1 to RO-8).

use gpui::{BorrowAppContext as _, Context};
use kyubi_core::room_order::{RoomOrder, WriteScope, next_order, write_scope};
use kyubi_matrix::account::latest::{Latest, LatestKind};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::{Navigator, RoomRows, RoomSort};
use kyubi_settings::read::Section;
use kyubi_settings::store::FileId;
use kyubi_settings::write::{Edit, Target};
use serde_json::Value;

use super::Workspace;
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

/// What the sort button says: the order now, and the one it goes on to.
pub(super) fn sort_label(sort: RoomSort) -> &'static str {
    match sort {
        RoomSort::Recent => "Sorted by latest activity. Sort by name",
        RoomSort::Name => "Sorted by name. Sort as the space does",
        RoomSort::SpaceOrder => "Sorted as the space does. Sort by latest activity",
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
    /// How the browsed account's navigator lists its rooms.
    pub(super) fn nav_style(&self) -> Navigator {
        self.accounts
            .get(self.nav.account)
            .map_or_else(Navigator::default, |m| m.navigator.clone())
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

    /// `navigator::SetSort`.
    pub(super) fn set_nav_sort(&mut self, sort: RoomSort, cx: &mut Context<'_, Self>) {
        let wanted = |style: &Navigator| style.sort == sort;
        self.write_nav_style("navigator.sort", sort_name(sort), &wanted, cx);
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
        self.write_nav_style("navigator.rows", rows_name(rows), &wanted, cx);
    }

    /// Writes one of the two settings to the file the core names (RO-8),
    /// reads them again and keeps the selected room selected. `wanted` says
    /// whether what was read is what was written: where something else
    /// still decides the setting, the status line says so.
    fn write_nav_style(
        &mut self,
        key: &'static str,
        value: &'static str,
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
            let set_in = |file: &FileId| {
                settings
                    .0
                    .occurrences(key)
                    .iter()
                    .any(|(id, section)| id == file && *section == Section::top())
            };
            let scope = write_scope(
                set_in(&FileId::Account(acct.clone())),
                set_in(&FileId::Profile(profile.clone())),
            );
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
            self.status = Some(
                format!("{key} is saved, but a policy or a narrower setting still decides it")
                    .into(),
            );
        }
        let rows = self.nav_rows();
        let at = selected.and_then(|(room, parent)| {
            rows.iter()
                .position(|row| row.room == room && row.parent == parent)
                .or_else(|| rows.iter().position(|row| row.room == room))
        });
        self.select_nav_row(at.unwrap_or(0), cx);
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
