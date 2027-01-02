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
//! as the selection is drawn and kept in memory only. Its formatting goes
//! beside it as HTML, unless a plain copy was asked for
//! (`timeline::CopyPlain`, D1330).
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
use gpui_base::{
    TextSelection, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun, input,
};
use kyubi_matrix::account::rows::RowKey;

use super::Workspace;
use super::rich_rows::CELL_BREAK;
use super::rich_rows::formatted::{MakePart, Part, html_of};
use super::status::StatusLine;
use crate::clipboard;

/// How strongly the selection's colour lies over the text.
const WASH: f32 = 0.3;

/// A block of a message's text: the panel, the row, and the block's place
/// among the row's.
type Place = (u64, RowKey, usize);

/// The blocks that hold a part of the selection, as they were last drawn.
#[derive(Clone, Default)]
pub(super) struct Picked(Rc<RefCell<HashSet<Place>>>, Gathered);

/// The parts of a copy that is being made, each with its message: gpui-base
/// asks each block for its words, in order, and takes text alone.
type Gathered = Rc<RefCell<Option<Vec<(RowKey, Part)>>>>;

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

/// The window's selected text and its HTML, which is none where nothing in
/// it is formatted or `plain` text is asked for.
pub(super) fn selected(
    picked: &Picked,
    plain: bool,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Selected {
    picked.1.replace(Some(Vec::new()));
    let text = selected_text(window, cx);
    let gathered = picked.1.take().unwrap_or_default();
    // A message's blocks stand together.
    let (mut message, mut last) = (0, None);
    let parts: Vec<(usize, Part)> = gathered
        .into_iter()
        .map(|(key, part)| {
            message += usize::from(last.replace(key).is_some_and(|before| before != key));
            (message, part)
        })
        .collect();
    Selected {
        text,
        html: html_of(&parts, plain),
    }
}

/// What a selection is copied as.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Selected {
    pub(super) text: String,
    pub(super) html: Option<String>,
}

impl From<String> for Selected {
    fn from(text: String) -> Self {
        Self { text, html: None }
    }
}

/// What a stretch of a block's text is copied as: its text, and how its part
/// of a formatted copy is made. Without that it is text with no formatting.
#[derive(Clone, Default)]
pub(super) struct Words {
    pub(super) text: String,
    pub(super) part: Option<MakePart>,
}

impl From<String> for Words {
    fn from(text: String) -> Self {
        Self { text, part: None }
    }
}

impl Words {
    fn part(&self) -> Option<Part> {
        match &self.part {
            Some(make) => make(),
            None => Some(Part::plain(&self.text)),
        }
    }
}

/// What a stretch of a block's text is copied as.
pub(super) type Said = Rc<dyn Fn(&Range<usize>) -> Words>;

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
    said: Rc<RefCell<Words>>,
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
    let gathered = Rc::clone(&picked.1);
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
                let said = Rc::new(RefCell::new(Words::default()));
                let copied = Rc::clone(&said);
                handle.copy_with(
                    move |_| {
                        let words = copied.borrow();
                        // gpui-base leaves a block with nothing but space out.
                        if let Some(parts) = gathered.borrow_mut().as_mut()
                            && !words.text.trim().is_empty()
                        {
                            parts.extend(words.part().map(|part| (key, part)));
                        }
                        words.text.clone()
                    },
                    cx,
                );
                let cleared = Rc::clone(&said);
                handle.clear_with(
                    move |_| {
                        *cleared.borrow_mut() = Words::default();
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
    ) -> Option<Selected> {
        self.picked
            .takes_in(p, key)
            .then(|| selected(&self.picked, self.plain_copy, window, cx))
            .filter(|selected| !selected.text.is_empty())
    }

    /// gpui-base's `Copy`, where no text field took it: copies the selected
    /// text, or the selected message where the keys act on messages. The
    /// window's own copy does not say whether the clipboard took it.
    pub(super) fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let selected = selected(&self.picked, self.plain_copy, window, cx);
        let panel = self.layout.focused_panel();
        match (selected.text.is_empty(), self.on_a_message()) {
            (false, _) => {
                let p = self.picked.panel().unwrap_or(panel.raw());
                self.copied_selection(p, &selected, cx);
            }
            (true, true) => self.copy_text(window, cx),
            (true, false) => cx.propagate(),
        }
    }

    /// `timeline::CopyPlain`: has what the keys are on copy as it does, and
    /// leaves the formatting out; `message` copies the selected message as
    /// `timeline::CopyText` does.
    pub(super) fn copy_plain(
        &mut self,
        message: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.plain_copy = true;
        if message {
            self.copy_text(window, cx);
        } else {
            window.dispatch_action(Box::new(input::Copy), cx);
        }
        // Runs once the action above has been handled.
        cx.defer_in(window, |this, _, _| this.plain_copy = false);
    }

    /// Puts what was `selected` in panel `p`, on the clipboard as the panel's
    /// account and says so.
    pub(super) fn copied_selection(
        &mut self,
        p: u64,
        selected: &Selected,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.panels().into_iter().find(|id| id.raw() == p);
        let from = panel
            .and_then(|id| self.panel_account(id))
            .and_then(|account| self.origin(account));
        self.status = Some(StatusLine::copied(
            "Selected text",
            clipboard::copy_formatted(&selected.text, selected.html.as_deref(), from.as_ref(), cx),
        ));
        cx.notify();
    }
}
