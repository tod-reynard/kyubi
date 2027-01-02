// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The people who have read up to a timeline row (D185,
//! [ui-and-keyboard.md, Read receipts](../../../../docs/ui-and-keyboard.md#read-receipts)):
//! their avatars at the row's right edge, on the last line of what the
//! message shows (D1400). That line has as much room for them on every row,
//! so a receipt that moves changes no row's height (D1431). Which rows'
//! readers stand at a row, who is left out, the order and how many are
//! avatars are the core's (`kyubi_core::readers`).

use std::rc::Rc;

use eyeball_im::Vector;
use gpui::prelude::*;
use gpui::{Action, AnyElement, AnyView, App, Div, Role, SharedString, TextLayout, Window, div};
use gpui_component::tooltip::Tooltip;
use kyubi_core::layout::PanelId;
use kyubi_core::readers::{Receipt, readers_end, row_readers};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowKey, RowReader, TimelineRow};

use super::navigator_view::Tip;
use super::people::{label_of, listed};
use super::people_lines::{self, DRAWN, PersonLine};
use super::row_notes::{MARK_GAP, RoomAtEnd};
use super::timeline_view::{BODY_LINE, click_all, selects};
use super::{PanelKind, Workspace, labels, row_actions};
use crate::a11y::Pressable as _;
use crate::accounts;
use crate::theme::{TEXT, fonts, scaled};

/// The column's width, in design pixels: three overlapping avatars, or two
/// and a count of two digits.
const COLUMN: f32 = 44.;

/// The gap before that column, in design pixels.
const COLUMN_GAP: f32 = 8.;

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

/// `marks`, drawn nowhere (`row_notes::marks_apart`), at least as wide as a
/// row's readers, or beside them where the row has both (`and_readers`).
pub(super) fn beside(marks: Div, and_readers: bool) -> Div {
    let readers = div().flex_none().w(scaled(COLUMN));
    marks
        .min_w(scaled(COLUMN))
        .justify_end()
        .when(and_readers, |d| d.child(readers))
}

/// What a message shows, `below` its head, with its readers' `column` at the
/// right end of the last line (D1431). Where the message `ends` with a text,
/// that has the whole width and leaves the column room on its last line, or
/// under it where that is full: always, so that nothing moves when somebody
/// reads it. `ends` is the text's layout and the width of what it needs room
/// for besides the readers: the notes after it, and a state before them.
/// Anything else that ends it is as much narrower as the column is wide.
pub(super) fn at_end(
    mut below: Vec<AnyElement>,
    ends: Option<(TextLayout, f32)>,
    column: Div,
) -> Div {
    let all = div().flex().flex_col().gap(scaled(3.));
    if let Some((end, besides)) = ends {
        return all
            .relative()
            .child(div().flex().flex_col().children(below).child(RoomAtEnd {
                end,
                room: besides + COLUMN_GAP + COLUMN,
                line: TEXT * BODY_LINE,
            }))
            .child(column.absolute().right_0().bottom_0().mt_0());
    }
    let last = below.pop();
    all.children(below).child(
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(scaled(COLUMN_GAP))
            .child(div().flex_1().min_w_0().children(last))
            .child(column),
    )
}

impl Workspace {
    /// The column at the right edge of row `key` of panel `p`, with the avatars
    /// of `group`: the newest at the right edge, over the others. They stand
    /// in the middle of the row's last line, which is `line` design pixels
    /// high (D1400), so beside what ends the message. How far
    /// the message's `sending` is stands in the same place, since nobody has
    /// read what is not sent (D703); where an edit of a message that was read
    /// is being sent, before them. A panel without readers has no column,
    /// only the notes.
    pub(super) fn readers_column(
        &self,
        view: &str,
        (p, key): (u64, u64),
        (account, room): (usize, RoomKey),
        group: Option<&Group<'_>>,
        sending: Vec<AnyElement>,
        line: f32,
    ) -> Div {
        let column = div()
            .flex_none()
            .when(group.is_some(), |d| d.min_w(scaled(COLUMN)))
            .gap_x(scaled(MARK_GAP))
            .flex()
            .flex_row()
            .justify_end()
            .self_end()
            .items_center()
            .h(scaled(line))
            // It asks for no more height than an avatar has, so a row whose
            // text is smaller is as high as the text.
            .mt(scaled(FACE - line))
            .debug_selector(|| format!("row-{p}-{key}-readers-column"))
            .children(sending);
        let Some((group, said)) = group.and_then(|group| Some((group, group.said()?))) else {
            return column;
        };
        let counted = group.counted();
        // D704: the first readers under each other, and how many more.
        let named = group.readers.iter().take(DRAWN);
        let lines: Rc<[PersonLine]> = named
            .map(|reader| {
                let when = reader.at.and_then(labels::today_or_moment);
                self.person_line((account, room), &reader.person, when)
            })
            .collect();
        let more = group.len() - lines.len();
        let tokens = self.tokens.clone();
        let tip = move |window: &mut Window, cx: &mut App| -> AnyView {
            let (lines, tokens) = (Rc::clone(&lines), tokens.clone());
            let tip = Tooltip::element(move |_, _| {
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .p(scaled(4.))
                    .min_w(scaled(180.))
                    .max_w(scaled(people_lines::WIDEST))
                    .debug_selector(|| "readers-tip".to_owned())
                    .child(
                        div()
                            .text_size(scaled(11.))
                            .text_color(tokens.text_muted)
                            .child("Read by"),
                    )
                    .child(people_lines::list(&lines, more, &tokens))
            });
            let tip = tip.build(window, cx);
            cx.new(|_| Tip(tip)).into()
        };
        // A press lists them all, as `timeline::ShowReaders` does for the
        // selected message.
        let id = format!("kyubi.panel.{view}.{p}.row.{key}.readers");
        let actions = vec![
            selects(view, key),
            Box::new(accounts::ShowReaders) as Box<dyn Action>,
        ];
        let press = click_all(p, actions);
        let faces: Vec<AnyElement> = group
            .readers
            .iter()
            .take(group.faces)
            .enumerate()
            .rev()
            .map(|(i, reader)| {
                let person = &reader.person;
                self.sender_face(account, room, person.face, &person.name, FACE)
                    // The first drawn, the oldest, has none before it.
                    .when(i + 1 < group.faces, |d| d.ml(scaled(-OVERLAP)))
                    .debug_selector(move || format!("row-{p}-{key}-reader-{i}"))
                    .into_any_element()
            })
            .collect();
        column.child(
            div()
                .id(SharedString::from(format!("readers-{p}-{key}")))
                .aria_label(said)
                .tooltip(tip)
                .role(Role::Button)
                .cursor_pointer()
                .pressable(id, press)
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
                            .font_family(fonts::code())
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

    /// Who has read up to row `key` of panel `panel`, a timeline or a thread, as the
    /// status line says it.
    pub(super) fn readers_said(&self, panel: PanelId, key: RowKey, cx: &App) -> Option<String> {
        self.group_at(panel, key, cx)?.said()
    }

    /// Those who have read up to row `key` of panel `panel`, a timeline or a thread, the
    /// newest first.
    pub(super) fn readers_at(&self, panel: PanelId, key: RowKey, cx: &App) -> Vec<RowReader> {
        self.group_at(panel, key, cx)
            .map_or_else(Vec::new, |group| {
                group.readers.into_iter().cloned().collect()
            })
    }

    fn group_at(&self, panel: PanelId, key: RowKey, cx: &App) -> Option<Group<'_>> {
        let modules = row_actions::modules_or_none(cx);
        let (account, room) = match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => (account, room),
            PanelKind::Thread(account, room, thread) => {
                let rows = self.threads.rows(account, room, thread)?;
                let (places, _) = self.thread_positions(account, room, thread, &modules, cx);
                let at = rows.iter().position(|r| r.key == key)?;
                return Some(at_row(rows, &places, at));
            }
            _ => return None,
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
        Some(at_row(rows, &places, at))
    }
}

#[cfg(test)]
mod tests {
    use eyeball_im::Vector;
    use kyubi_matrix::account::rows::{RowReader, TimelineRow, UserKey};

    use super::super::people::tests::person;
    use super::super::view_tests::message_row;
    use super::{at_row, count_text};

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
        assert_eq!(count_text(23), "+23");
        assert_eq!(count_text(400), "99+");
    }
}
