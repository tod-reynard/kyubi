// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The people who have read up to a timeline row (D185,
//! [ui-and-keyboard.md, Read receipts](../../../../docs/ui-and-keyboard.md#read-receipts)):
//! their avatars in a column at the row's right edge, under its time. The
//! column is as wide on every row, so a receipt that moves changes no row's
//! height. Which rows' readers stand at a row, who is left out, the order
//! and how many are avatars are the core's (`kyubi_core::readers`).

use eyeball_im::Vector;
use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Role, SharedString, div};
use kyubi_core::layout::PanelId;
use kyubi_core::readers::{Receipt, readers_end, row_readers};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowKey, RowReader, TimelineRow};

use super::id_draw::Drawn;
use super::identity::Element;
use super::navigator_view::drawn_tip;
use super::people::{Naming, label_of, listed};
use super::{PanelKind, Workspace, labels, row_actions};
use crate::assets::MONO;
use crate::theme::scaled;

/// The column's width, in design pixels: three overlapping avatars, or two
/// and a count of two digits.
const COLUMN: f32 = 44.;

/// An avatar's diameter, in design pixels.
const FACE: f32 = 16.;

/// How far an avatar covers the one before it, in design pixels.
const OVERLAP: f32 = 5.;

/// How many readers the tooltip, the label and the status line name before
/// they count the rest.
const NAMED: usize = 20;

/// The readers drawn at one row, the newest first.
#[derive(Default)]
pub(super) struct Group<'a> {
    readers: Vec<&'a RowReader>,
    /// How many of them, from the first, are avatars.
    faces: usize,
}

/// The readers drawn at the row at place `at` of `rows`; `places` holds each
/// row's place among those the panel draws.
pub(super) fn at_row<'a>(
    rows: &'a Vector<TimelineRow>,
    places: &[Option<usize>],
    at: usize,
) -> Group<'a> {
    let end = readers_end(places, at);
    let readers: Vec<&RowReader> = (at..end)
        .filter_map(|i| rows.get(i))
        .flat_map(|row| &row.readers)
        .collect();
    let receipts: Vec<Receipt> = readers
        .iter()
        .map(|r| Receipt {
            user: r.person.user.0,
            at: r.at,
        })
        .collect();
    let sender = rows.get(at).and_then(|row| row.sender).map(|s| s.0);
    let drawn = row_readers(&receipts, sender);
    Group {
        readers: drawn
            .order
            .iter()
            .filter_map(|i| readers.get(*i).copied())
            .collect(),
        faces: drawn.faces,
    }
}

impl Group<'_> {
    /// How many people it holds.
    pub(super) fn len(&self) -> usize {
        self.readers.len()
    }

    /// How many are counted and not drawn as avatars.
    fn counted(&self) -> usize {
        self.readers.len().saturating_sub(self.faces)
    }

    /// "Read by Carol, Dave and 3 more", by display names alone: for the
    /// label and the status line. None for nobody.
    pub(super) fn said(&self) -> Option<String> {
        if self.readers.is_empty() {
            return None;
        }
        let mut names: Vec<String> = self
            .readers
            .iter()
            .take(NAMED)
            .map(|r| label_of(&r.person))
            .collect();
        let rest = self.readers.len().saturating_sub(NAMED);
        if rest > 0 {
            names.push(format!("{rest} more"));
        }
        Some(format!("Read by {}", listed(&names)))
    }

    /// The tooltip: a line for each reader, with their user ID and when
    /// they read it.
    fn tip(&self) -> Drawn {
        let mut text = Naming::default();
        text.say("Read by");
        for reader in self.readers.iter().take(NAMED) {
            text.say("\n");
            text.name_and_id(&reader.person);
            if let Some(time) = reader.at.and_then(labels::moment) {
                text.say(", ");
                text.say(&time);
            }
        }
        let rest = self.readers.len().saturating_sub(NAMED);
        if rest > 0 {
            text.say(&format!("\nand {rest} more"));
        }
        text.tip()
    }
}

/// The count of the readers without an avatar, as the column has room for
/// it.
fn count_text(count: usize) -> String {
    if count > 99 {
        "99+".to_owned()
    } else {
        format!("+{count}")
    }
}

/// A place as wide as a row's readers, with nothing drawn in it
/// (`row_notes::marks_apart`).
pub(super) fn apart() -> Div {
    div().flex_none().w(scaled(COLUMN))
}

impl Workspace {
    /// The column at the right edge of row `key` of panel `p`, with the
    /// avatars of `group`: the newest at the right edge, over the others.
    pub(super) fn readers_column(
        &self,
        view: &str,
        (p, key): (u64, u64),
        (account, room): (usize, RoomKey),
        group: &Group<'_>,
    ) -> Div {
        let column = div()
            .flex_none()
            .w(scaled(COLUMN))
            .flex()
            .flex_row()
            .justify_end()
            .items_start()
            .debug_selector(|| format!("row-{p}-{key}-readers-column"));
        let Some(said) = group.said() else {
            return column;
        };
        let counted = group.counted();
        let faces: Vec<AnyElement> = group
            .readers
            .iter()
            .take(group.faces)
            .enumerate()
            .rev()
            .map(|(i, reader)| {
                let person = &reader.person;
                self.person_avatar(
                    account,
                    room,
                    person.face,
                    &person.name,
                    FACE,
                    Some(Element::TimelineAvatars),
                )
                // The first drawn, the oldest, has none before it.
                .when(i + 1 < group.faces, |d| d.ml(scaled(-OVERLAP)))
                .debug_selector(move || format!("row-{p}-{key}-reader-{i}"))
                .into_any_element()
            })
            .collect();
        column.child(
            div()
                .id(SharedString::from(format!("readers-{p}-{key}")))
                .role(Role::Status)
                .aria_label(said)
                .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{key}.readers"))
                .tooltip(drawn_tip(group.tip()))
                .flex_none()
                .h(scaled(FACE))
                .flex()
                .flex_row()
                .items_center()
                .debug_selector(|| format!("row-{p}-{key}-readers"))
                .when(counted > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .mr(scaled(2.))
                            .font_family(MONO)
                            .text_size(scaled(8.5))
                            .line_height(scaled(FACE))
                            .text_color(self.tokens.text_muted)
                            .whitespace_nowrap()
                            .child(count_text(counted))
                            .debug_selector(|| format!("row-{p}-{key}-readers-count")),
                    )
                })
                .children(faces),
        )
    }

    /// Who has read up to row `key` of timeline panel `panel`, as the
    /// status line says it.
    pub(super) fn readers_said(&self, panel: PanelId, key: RowKey, cx: &App) -> Option<String> {
        let kind = self.panel_kind(panel);
        let modules = row_actions::modules_or_none(cx);
        let PanelKind::Timeline(account, room) = kind else {
            return None;
        };
        let model = self.accounts.get(account)?;
        let setting = self.features.unsupported_events(
            account,
            room,
            LookupFor::Room,
            &model.acct.to_string(),
            cx,
        );
        let rows = model.timelines.get(&room)?;
        let stood = self.stood(account, room, &modules, setting, cx);
        let (places, _) = super::timeline_view::drawn_positions(&stood);
        let at = rows.iter().position(|r| r.key == key)?;
        at_row(rows, &places, at).said()
    }
}

#[cfg(test)]
mod tests {
    use eyeball_im::Vector;
    use kyubi_matrix::account::rows::{RowReader, TimelineRow, UserKey};

    use super::super::people::tests::person;
    use super::super::view_tests::message_row;
    use super::{NAMED, at_row, count_text};

    fn read(user: u64, at: u64) -> RowReader {
        RowReader {
            person: person(user, Some(&format!("P{user}")), "@p:example.org"),
            at: Some(at),
        }
    }

    fn row(key: u64, readers: Vec<RowReader>) -> TimelineRow {
        let mut row = message_row(key, false);
        row.sender = Some(UserKey(100));
        row.readers = readers;
        row
    }

    /// The readers of a row nothing draws stand at the drawn row before it,
    /// the newest first, and the sender is not among them.
    #[test]
    fn a_drawn_row_takes_the_readers_of_the_undrawn_ones_after_it() {
        let rows: Vector<TimelineRow> = [
            row(1, vec![read(1, 10), read(100, 40)]),
            row(2, vec![read(2, 30), read(3, 20)]),
            row(3, vec![read(4, 50)]),
        ]
        .into_iter()
        .collect();
        let places = [Some(0), None, Some(1)];
        let said = |at| at_row(&rows, &places, at).said();
        assert_eq!(said(0).as_deref(), Some("Read by P2, P3 and P1"));
        assert_eq!(said(1), None);
        assert_eq!(said(2).as_deref(), Some("Read by P4"));
        assert_eq!(said(9), None);
    }

    #[test]
    fn many_readers_are_counted() {
        let many = (0..25).map(|n| read(n, n)).collect();
        let rows: Vector<TimelineRow> = [row(1, many)].into_iter().collect();
        let group = at_row(&rows, &[Some(0)], 0);
        assert_eq!(group.len(), 25);
        assert_eq!(group.counted(), 23);
        assert!(group.said().is_some_and(|s| s.ends_with(" and 5 more")));
        assert_eq!(group.tip().text.lines().count(), NAMED + 2);
        assert_eq!(count_text(23), "+23");
        assert_eq!(count_text(400), "99+");
    }
}
