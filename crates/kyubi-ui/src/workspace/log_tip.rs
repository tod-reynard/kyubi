// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tooltips of the log viewer's table (D155): resting the mouse on a
//! cell shows its whole value, and in the details cell that of the field
//! under the pointer alone. A tooltip reads its record when it opens, so no
//! frame pays for one nobody opens. It draws values as the detail under the
//! table does, and like the table's cells it is text with no role: no value
//! reaches the accessibility tree or the snapshot.

use std::ops::Range;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, AvailableSpace, Hsla, IntoElement, SharedString,
    TextLayout, Window, canvas, div, point, prelude::*, size,
};
use gpui_component::tooltip::Tooltip;

use super::labels;
use super::log_view::log_ring;
use super::navigator_view::Tip;
use crate::assets::MONO;
use crate::logs::{FieldValue, Record, details_fields};
use crate::theme::scaled;

/// How many characters of a value a tooltip draws, about fourteen lines: a
/// value may hold 16 KiB (EX-2).
const MOST: usize = 1_200;

/// The most a tooltip is wide, at the default text size.
const WIDEST: f32 = 620.;

/// What a tooltip is of.
#[derive(Clone)]
pub(super) enum Of {
    Time,
    Level,
    /// The account as its cell names it.
    Account(SharedString),
    Event,
    Source,
    /// The field at this place among [`details_fields`].
    Field(usize),
}

/// What a tooltip says.
#[derive(Debug, PartialEq)]
struct Said {
    /// The field's name; the columns' names stand over the table.
    name: Option<String>,
    value: String,
    /// How many characters of the value it leaves out.
    left: usize,
}

/// When `record` was recorded: its day and its time to the millisecond.
pub(super) fn moment(record: &Record) -> Option<String> {
    let (day, time) = (
        labels::day(record.time_ms)?,
        labels::log_time(record.time_ms)?,
    );
    Some(format!("{day} {time}"))
}

/// What the tooltip of `of` says of `record`.
fn said(record: &Record, of: &Of) -> Option<Said> {
    let whole = |value: String| Said {
        name: None,
        value,
        left: 0,
    };
    Some(match of {
        Of::Time => whole(moment(record)?),
        Of::Level => whole(record.level.to_owned()),
        Of::Account(account) => whole(account.to_string()),
        Of::Event => whole(record.name.clone()),
        Of::Source => whole(record.target.clone()),
        Of::Field(at) => {
            let (name, value) = details_fields(record).nth(*at)?;
            let mut drawn = String::new();
            let left = match value {
                FieldValue::Str(value) => value.draw_cut(&mut drawn, MOST),
                other => {
                    drawn.push_str(&other.to_json().to_string());
                    0
                }
            };
            Said {
                name: Some(name.clone()),
                value: drawn,
                left,
            }
        }
    })
}

/// The tooltip of `of` in the row of the record numbered `seq`, its lesser
/// words in `muted`.
pub(super) fn log_tip(
    seq: u64,
    of: Of,
    muted: Hsla,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let read = log_ring(cx).and_then(|ring| ring.read(&[seq], |r| said(r, &of)).pop());
        let Said { name, value, left } = read.flatten().flatten().unwrap_or_else(|| Said {
            name: None,
            value: "The log no longer holds this record".to_owned(),
            left: 0,
        });
        let (name, value) = (name.map(SharedString::from), SharedString::from(value));
        let widest = scaled(WIDEST)
            .to_pixels(window.rem_size())
            .min(window.viewport_size().width * 0.8);
        let tooltip = Tooltip::element(move |_, _| {
            div()
                .flex()
                .flex_col()
                .gap(scaled(2.))
                .max_w(widest)
                .text_size(scaled(11.5))
                .debug_selector(|| "log-tip".to_owned())
                .children(
                    name.clone()
                        .map(|name| div().text_color(muted).child(crate::emoji::text(name))),
                )
                .child(
                    div()
                        .font_family(MONO)
                        .child(crate::emoji::text(value.clone())),
                )
                .when(left > 0, |d| {
                    d.child(
                        div()
                            .text_color(muted)
                            .child(crate::emoji::text(more(left))),
                    )
                })
        })
        .build(window, cx);
        cx.new(|_| Tip(tooltip)).into()
    }
}

/// What a tooltip says that leaves out `left` characters.
fn more(left: usize) -> String {
    let characters = if left == 1 { "character" } else { "characters" };
    format!("{left} more {characters}: select the record to read the whole value")
}

/// An invisible element that puts the tooltip of each of `fields`, in their
/// order, over its place in the details cell's text, whose `layout` is
/// placed by then. One tooltip of the whole text would stay as the pointer
/// moves on along the line. `name` tells it from those of other rows.
pub(super) fn field_tips(
    name: String,
    layout: TextLayout,
    fields: Vec<Range<usize>>,
    seq: u64,
    muted: Hsla,
) -> impl IntoElement {
    canvas(
        move |cell, window, cx| {
            let x = |index: usize| layout.position_for_index(index).map(|at| at.x);
            let mut spots: Vec<AnyElement> = Vec::new();
            for (n, field) in fields.iter().enumerate() {
                // The ellipsis stands before the rest.
                let Some(from) = x(field.start).filter(|from| *from < cell.right()) else {
                    break;
                };
                let to = fields
                    .get(n + 1)
                    .and_then(|next| x(next.start))
                    .or_else(|| x(field.end))
                    .unwrap_or(cell.right())
                    .min(cell.right());
                let place = size(to - from, cell.size.height);
                let id = format!("{name}-{n}");
                let mut spot = div()
                    .id(SharedString::from(id.clone()))
                    .debug_selector(|| id)
                    .w(place.width)
                    .h(place.height)
                    .tooltip(log_tip(seq, Of::Field(n), muted))
                    .into_any_element();
                let space = size(
                    AvailableSpace::Definite(place.width),
                    AvailableSpace::Definite(place.height),
                );
                spot.prepaint_as_root(point(from, cell.top()), space, window, cx);
                spots.push(spot);
            }
            spots
        },
        |_, spots, window, cx| {
            for mut spot in spots {
                spot.paint(window, cx);
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::{MOST, Of, Said, more, said};
    use crate::logs::{ACCOUNT_FIELD, FieldValue, MESSAGE_FIELD, Record};

    /// A field's tooltip says its name and its whole value, the
    /// fields counted as the details cell shows them, and how much a value
    /// past the limit leaves out.
    #[test]
    fn a_tooltip_says_one_field_whole_or_how_much_is_left() {
        let field = |name: &str, value| (name.to_owned(), value);
        let long = "\u{e9}".repeat(MOST + 5);
        let record = Record {
            seq: 1,
            time_ms: 0,
            level: "warn",
            target: "kyubi_ui".to_owned(),
            name: "test".to_owned(),
            spans: vec![field(ACCOUNT_FIELD, FieldValue::text("acct-0f"))],
            fields: vec![
                field("tries", FieldValue::Uint(2)),
                field("reason", FieldValue::text(long)),
                field(MESSAGE_FIELD, FieldValue::text("two\nlines")),
            ],
        };
        let of = |at| said(&record, &Of::Field(at));
        let whole = |name: &str, value: &str, left| Said {
            name: Some(name.to_owned()),
            value: value.to_owned(),
            left,
        };
        assert_eq!(of(0), Some(whole(MESSAGE_FIELD, "twoU+000Alines", 0)));
        assert_eq!(of(1), Some(whole("tries", "2", 0)));
        assert_eq!(of(2), Some(whole("reason", &"\u{e9}".repeat(MOST), 5)));
        assert_eq!(of(3), None, "the account has a cell of its own");
        assert!(more(5).starts_with("5 more characters"));
        let time = said(&record, &Of::Time).unwrap().value;
        assert!(time.contains("19") && time.ends_with(".000"), "{time}");
    }
}
