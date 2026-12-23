// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Selecting the text of messages with the mouse
//! ([D207](../../../../docs/architecture.md#decision-records)): a drag
//! selects, a double click selects a word, a triple click a line and a
//! `shift` click extends, all by gpui-base's window text selection, which
//! every block of a message's text takes part in through an [`overlay`].
//!
//! A selection stays in the list it began in, and may take in several of
//! its messages. It lasts while the rows its ends are in are drawn.
//!
//! What is copied is what is shown: a masked spoiler is copied as
//! "(spoiler)" and a pill without its padding ([`Said`]). It is worked out
//! as the selection is drawn and kept in memory only.
//!
//! `ctrl-c` (`cmd-c` on macOS) copies the selection from anywhere, and
//! `timeline::CopyText` copies it where it takes in the selected message.
//! The keyboard's way to a part of a message is `timeline::SelectText`
//! (`text_dialog.rs`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    Bounds, Context, Hsla, IntoElement, Pixels, SharedString, Styled as _, Subscription,
    TextLayout, Window, canvas, fill, point,
};
use gpui_base::{TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};
use kyubi_matrix::account::rows::RowKey;

use super::rich_rows::CELL_BREAK;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::clipboard;

/// How strongly the selection's colour lies over the text.
const WASH: f32 = 0.3;

/// A block of a message's text: the panel, the row, and the block's place
/// among the row's.
type Place = (u64, RowKey, usize);

/// The blocks that hold a part of the selection, as they were last drawn.
#[derive(Clone, Default)]
pub(super) struct Picked(Rc<RefCell<HashSet<Place>>>);

impl Picked {
    /// Whether the selection takes in some of message `key` in panel `p`.
    pub(super) fn takes_in(&self, p: u64, key: RowKey) -> bool {
        self.0.borrow().iter().any(|(q, k, _)| (*q, *k) == (p, key))
    }

    /// The places of the blocks in their rows.
    pub(super) fn places(&self) -> impl Iterator<Item = usize> {
        let places: Vec<usize> = self.0.borrow().iter().map(|(.., at)| *at).collect();
        places.into_iter()
    }

    /// The panel the selection is in: it stays in one list.
    fn panel(&self) -> Option<u64> {
        self.0.borrow().iter().next().map(|(p, ..)| *p)
    }
}

/// What ends the text of a table's cell that another cell of its row
/// follows. gpui-base puts a line break between two blocks;
/// [`selected_text`] makes this and the break [`CELL_BREAK`].
pub(super) const CELL_END: char = '\u{1f}';

/// The window's selected text, as it is copied.
pub(super) fn selected_text(window: &mut Window, cx: &mut gpui::App) -> String {
    let text = TextSelection::selected_text(window, cx);
    if text.contains(CELL_END) {
        text.replace(&format!("{CELL_END}\n"), CELL_BREAK)
            .replace(CELL_END, "")
    } else {
        text
    }
}

/// What a stretch of a block's text is copied as.
pub(super) type Said = Rc<dyn Fn(&Range<usize>) -> String>;

/// One block of text to make selectable.
pub(super) struct Selectable {
    pub(super) place: Place,
    /// The block's place among all the list draws, in reading order.
    pub(super) order: u64,
    pub(super) text: SharedString,
    pub(super) layout: TextLayout,
    pub(super) said: Said,
    pub(super) colour: Hsla,
}

/// What a block keeps while it is drawn.
struct Kept {
    handle: TextSelectionHandle,
    /// What its part of the selection is copied as, as last drawn.
    said: Rc<RefCell<String>>,
    _refresh: Subscription,
}

/// Makes a block of drawn text selectable, and draws its part of the
/// selection. It is a child of what holds the text, after the text, whose
/// layout is placed by then.
///
/// The colour lies over the text and evenly over all of it, a masked
/// spoiler too, whose glyphs have their mask's colour: selecting one shows
/// nothing of it.
pub(super) fn overlay(block: Selectable, picked: &Picked) -> impl IntoElement {
    let (p, key, at) = block.place;
    let (cleared_from, picked) = (picked.clone(), picked.clone());
    let Selectable {
        place,
        order,
        text,
        layout,
        said,
        colour,
    } = block;
    let placed = layout.clone();
    canvas(
        move |_, window, cx| {
            let id = SharedString::from(format!("select-{p}-{}-{at}", key.0));
            let kept = window.use_keyed_state(id, cx, |window, cx| {
                let handle = TextSelectionHandle::new("", cx);
                let said = Rc::new(RefCell::new(String::new()));
                let copied = Rc::clone(&said);
                handle.copy_with(move |_| copied.borrow().clone(), cx);
                let cleared = Rc::clone(&said);
                handle.clear_with(
                    move |_| {
                        cleared.borrow_mut().clear();
                        cleared_from.0.borrow_mut().remove(&place);
                    },
                    cx,
                );
                Kept {
                    _refresh: handle.refresh_window_on_change(window, cx),
                    handle,
                    said,
                }
            });
            let (handle, kept) = {
                let kept = kept.read(cx);
                (kept.handle.clone(), Rc::clone(&kept.said))
            };
            let bounds = placed.bounds();
            let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
            let registration = TextSelectionRegistration::new(hitbox, bounds)
                .with_document_order(order)
                .with_text_bounds(vec![bounds])
                .with_rendered_element(&handle, window, cx);
            handle.register(registration, window, cx);
            (handle, kept)
        },
        move |_, (handle, kept), window, cx| {
            let run = TextSelectionRun::new(text, layout.clone(), layout.bounds());
            let drawn = handle.update_runs(&[run], cx);
            let range = drawn.ranges().first().cloned().flatten();
            let range = range.filter(|r| !r.is_empty());
            *kept.borrow_mut() = range.as_ref().map_or_default(|r| said(r));
            match &range {
                Some(_) => picked.0.borrow_mut().insert(place),
                None => picked.0.borrow_mut().remove(&place),
            };
            if let Some(range) = range {
                for quad in pieces(&layout, &range) {
                    window.paint_quad(fill(quad, colour.opacity(WASH)));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Where the stretch `range` of a placed text is: what it takes of its
/// first line, the lines between, and what it takes of its last.
fn pieces(layout: &TextLayout, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let (Some(from), Some(to)) = (
        layout.position_for_index(range.start),
        layout.position_for_index(range.end),
    ) else {
        return Vec::new();
    };
    let (all, line) = (layout.bounds(), layout.line_height());
    if to.y <= from.y {
        return vec![Bounds::from_corners(from, point(to.x, from.y + line))];
    }
    [
        (from, point(all.right(), from.y + line)),
        (point(all.left(), from.y + line), point(all.right(), to.y)),
        (point(all.left(), to.y), point(to.x, to.y + line)),
    ]
    .into_iter()
    .filter(|(a, b)| b.x > a.x && b.y > a.y)
    .map(|(a, b)| Bounds::from_corners(a, b))
    .collect()
}

/// The place in reading order of block `at` of the row at place `ix` of its
/// list. A message has fewer blocks than the bits kept for them; one with
/// more shares its last place among the rest.
pub(super) fn order(ix: usize, at: usize) -> u64 {
    let place = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    (place(ix) << 20) | place(at).min((1 << 20) - 1)
}

/// Whether the window has text selected. A click that ends a drag over a
/// link or a spoiler is the selection's, and not theirs.
pub(super) fn selecting(window: &mut Window, cx: &mut gpui::App) -> bool {
    !TextSelection::selected_text(window, cx).is_empty()
}

impl Workspace {
    /// The selected text, where the selection takes in some of message
    /// `key` in panel `p`.
    pub(super) fn selected_in(
        &self,
        p: u64,
        key: RowKey,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> Option<String> {
        self.picked
            .takes_in(p, key)
            .then(|| selected_text(window, cx))
            .filter(|text| !text.is_empty())
    }

    /// gpui-base's `Copy`, where no text field took it: copies the selected
    /// text, or the selected message where the keys act on messages. The
    /// window's own copy does not say whether the clipboard took it.
    pub(super) fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let text = selected_text(window, cx);
        let panel = self.layout.focused_panel();
        let on_messages = self.selection_shown(panel.raw())
            && matches!(self.panel_kind(panel), PanelKind::Timeline(..));
        match (text.is_empty(), on_messages) {
            (false, _) => {
                let p = self.picked.panel().unwrap_or(panel.raw());
                self.copied_selection(p, &text, cx);
            }
            (true, true) => self.copy_text(window, cx),
            (true, false) => cx.propagate(),
        }
    }

    /// Puts `text`, selected in panel `p`, on the clipboard as the panel's
    /// account and says so.
    pub(super) fn copied_selection(&mut self, p: u64, text: &str, cx: &mut Context<'_, Self>) {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p);
        let from = panel
            .and_then(|id| self.panel_account(id))
            .and_then(|account| self.origin(account));
        self.status = Some(StatusLine::copied(
            "Selected text",
            clipboard::copy(text, from.as_ref(), cx),
        ));
        cx.notify();
    }
}
